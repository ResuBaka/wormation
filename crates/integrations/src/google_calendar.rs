use std::{collections::BTreeSet, sync::Arc, time::Duration};

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Offset};
use reqwest::{Method, StatusCode, Url};
use serde::Deserialize;
use serde_json::{Value, json};
use wormation_credentials::{Resolved, oauth::AUTHORIZATION_CODE};
use wormation_expr::{Scope, render_string, value_size};
use wormation_nodes::{
    CredentialField, HttpOptions, MAIN, Node, NodeContext, NodeDescriptor, NodeError, NodeResult,
    PortItems, Registry,
};

use crate::fixed_http::Client;

#[cfg(test)]
mod tests;

const KIND: &str = "integration.googleCalendar";
const BASE: &str = "https://www.googleapis.com/calendar/v3/calendars";
const MAX_REPLY_BYTES: usize = 512 * 1024;
const MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const PAGE_SIZE: usize = 100;
const MAX_PAGES: usize = 10;
const EVENT_FIELDS: &str =
    "id,iCalUID,summary,status,description,location,start,end,htmlLink,recurringEventId,etag";

pub(super) fn register(registry: &mut Registry, network: &HttpOptions) {
    registry.register(Arc::new(GoogleCalendar {
        client: Client::new(network),
        base: Url::parse(BASE).expect("fixed Google Calendar endpoint"),
    }));
}

struct GoogleCalendar {
    client: Client,
    base: Url,
}

#[derive(Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Operation {
    #[default]
    List,
    Create,
    Update,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Config {
    operation: Operation,
    calendar_id: String,
    time_min: String,
    time_max: String,
    page_token: String,
    max_pages: Option<usize>,
    event_id: String,
    summary: Option<String>,
    description: Option<String>,
    location: Option<String>,
    start: String,
    end: String,
    time_zone: String,
}

fn valid_id(id: &str, max_bytes: usize) -> bool {
    !id.is_empty()
        && id.len() <= max_bytes
        && !matches!(id, "." | "..")
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"@._+-#".contains(&byte))
}

impl Config {
    fn parse(value: &Value) -> Result<Self, String> {
        let cfg = Self::deserialize(value).map_err(|_| "invalid Google Calendar configuration")?;
        if !valid_id(&cfg.calendar_id, 320) {
            return Err("enter a literal Google Calendar ID or primary".into());
        }
        match cfg.operation {
            Operation::List => {
                if cfg.time_min.is_empty() || cfg.time_max.is_empty() {
                    return Err("enter the beginning and end of the event window".into());
                }
                if !(1..=MAX_PAGES).contains(&cfg.max_pages.unwrap_or(5)) {
                    return Err(format!("maximum pages must be between 1 and {MAX_PAGES}"));
                }
            }
            Operation::Create => {
                if cfg
                    .summary
                    .as_deref()
                    .is_none_or(|summary| summary.trim().is_empty())
                    || cfg.start.is_empty()
                    || cfg.end.is_empty()
                {
                    return Err("enter the event title, start, and end".into());
                }
            }
            Operation::Update => {
                if cfg.event_id.is_empty() {
                    return Err("enter the provider event ID".into());
                }
            }
        }
        Ok(cfg)
    }

    fn event(&self, scope: &Scope<'_>) -> Result<Value, String> {
        let mut event = json!({});
        for (field, template, max) in [
            ("summary", &self.summary, 1024),
            ("description", &self.description, 8192),
            ("location", &self.location, 1024),
        ] {
            if let Some(template) = template {
                let text = render(template, scope)?;
                if text.len() > max
                    || (field == "summary"
                        && text.trim().is_empty()
                        && self.operation == Operation::Create)
                {
                    return Err(format!("invalid event {field} (maximum {max} bytes)"));
                }
                event[field] = Value::String(text);
            }
        }
        let start = render(&self.start, scope)?;
        let end = render(&self.end, scope)?;
        let zone = render(&self.time_zone, scope)?;
        if self.operation == Operation::Create
            || !start.is_empty()
            || !end.is_empty()
            || !zone.is_empty()
        {
            let (mut start, mut end) = event_times(&start, &end, &zone)?;
            if self.operation == Operation::Update {
                // Google merges nested patch fields. Clear the other time
                // representation so an event can change between the two.
                for boundary in [&mut start, &mut end] {
                    if boundary["date"].is_string() {
                        boundary["dateTime"] = Value::Null;
                        boundary["timeZone"] = Value::Null;
                    } else {
                        boundary["date"] = Value::Null;
                    }
                }
            }
            event["start"] = start;
            event["end"] = end;
        }
        if event.as_object().is_some_and(|fields| fields.is_empty()) {
            return Err("enter at least one field to update".into());
        }
        Ok(event)
    }
}

fn render(template: &str, scope: &Scope<'_>) -> Result<String, String> {
    render_string(template, scope).map_err(|error| error.to_string())
}

fn event_times(start: &str, end: &str, zone: &str) -> Result<(Value, Value), String> {
    let start_date = parse_date(start);
    let end_date = parse_date(end);
    match (start_date, end_date) {
        (Some(from), Some(to)) if from < to && zone.is_empty() => {
            return Ok((json!({"date":start}), json!({"date":end})));
        }
        (Some(_), _) | (_, Some(_)) => {
            return Err("all-day events require two YYYY-MM-DD dates, an exclusive end after the start, and no time zone".into());
        }
        _ => {}
    }
    let (from, to) = window(start, end)
        .map_err(|_| "timed events require RFC 3339 start and end timestamps with offsets, and end after start")?;
    let mut start = json!({"dateTime":start});
    let mut end = json!({"dateTime":end});
    if !zone.is_empty() {
        let timezone: chrono_tz::Tz = zone
            .parse()
            .map_err(|_| "enter a valid IANA event time zone")?;
        if [from, to]
            .iter()
            .any(|time| time.with_timezone(&timezone).offset().fix() != *time.offset())
        {
            return Err("event timestamp offsets must match the configured time zone".into());
        }
        start["timeZone"] = json!(zone);
        end["timeZone"] = json!(zone);
    }
    Ok((start, end))
}

fn parse_date(value: &str) -> Option<NaiveDate> {
    if value.len() != 10 {
        return None;
    }
    let date = NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()?;
    (date.format("%Y-%m-%d").to_string() == value).then_some(date)
}

fn window(
    start: &str,
    end: &str,
) -> Result<(DateTime<chrono::FixedOffset>, DateTime<chrono::FixedOffset>), &'static str> {
    let error =
        "event window requires two RFC 3339 timestamps with offsets and an end after the start";
    if start.len() > 64 || end.len() > 64 {
        return Err(error);
    }
    let from = DateTime::parse_from_rfc3339(start).map_err(|_| error)?;
    let to = DateTime::parse_from_rfc3339(end).map_err(|_| error)?;
    (from < to).then_some((from, to)).ok_or(error)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    #[serde(default)]
    items: Vec<Value>,
    next_page_token: Option<String>,
    time_zone: Option<String>,
}

impl GoogleCalendar {
    fn events(&self, calendar: &str) -> Url {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .expect("fixed HTTP endpoint")
            .push(calendar)
            .push("events");
        url
    }

    async fn request(
        &self,
        request: reqwest::RequestBuilder,
        credential: &Resolved,
    ) -> Result<Value, String> {
        let request = request
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| "could not build Google Calendar request")?;
        let reply = self
            .client
            .send_json(request, Some(credential), MAX_REPLY_BYTES)
            .await?;
        match reply.status {
            StatusCode::UNAUTHORIZED => Err("Google Calendar rejected the OAuth grant (HTTP 401); authorize the credential again".into()),
            status @ (StatusCode::FORBIDDEN | StatusCode::NOT_FOUND) =>
                Err(format!("Google Calendar returned HTTP {status}; check the calendar, event ID, and permissions")),
            status if !status.is_success() => Err(format!("Google Calendar returned HTTP {status}")),
            _ => Ok(reply.body),
        }
    }

    async fn list(
        &self,
        cfg: &Config,
        scope: &Scope<'_>,
        credential: &Resolved,
    ) -> Result<Value, String> {
        let min = render(&cfg.time_min, scope)?;
        let max = render(&cfg.time_max, scope)?;
        window(&min, &max)?;
        let mut url = self.events(&cfg.calendar_id);
        url.query_pairs_mut().extend_pairs([
            ("timeMin", min.as_str()),
            ("timeMax", max.as_str()),
            ("singleEvents", "true"),
            ("orderBy", "startTime"),
            ("maxResults", &PAGE_SIZE.to_string()),
            (
                "fields",
                &format!("nextPageToken,timeZone,items({EVENT_FIELDS})"),
            ),
        ]);
        let mut token = render(&cfg.page_token, scope)?;
        let mut seen = BTreeSet::new();
        let mut events = Vec::new();
        let mut time_zone = None;
        let mut remaining = MAX_OUTPUT_BYTES;
        for _ in 0..cfg.max_pages.unwrap_or(5) {
            let mut url = url.clone();
            if !token.is_empty() {
                if token.len() > 2048 || !seen.insert(token.clone()) {
                    return Err("Google Calendar returned an invalid or repeated page token".into());
                }
                url.query_pairs_mut().append_pair("pageToken", &token);
            }
            let body = self.request(self.client.http.get(url), credential).await?;
            let page: Page =
                serde_json::from_value(body).map_err(|_| "invalid Google Calendar event page")?;
            if page.items.len() > PAGE_SIZE {
                return Err("Google Calendar exceeded the requested page size".into());
            }
            for event in page.items {
                check_event(&event)?;
                remaining = remaining
                    .checked_sub(output_size(&event)?)
                    .ok_or("Google Calendar events exceeded the output byte limit")?;
                events.push(event);
            }
            time_zone = time_zone.or(page.time_zone);
            token = page.next_page_token.unwrap_or_default();
            if token.len() > 2048 || seen.contains(&token) {
                return Err("Google Calendar returned an invalid or repeated page token".into());
            }
            if token.is_empty() {
                break;
            }
        }
        Ok(
            json!({"events":events,"nextPageToken":(!token.is_empty()).then_some(token),"timeZone":time_zone}),
        )
    }

    async fn write(
        &self,
        cfg: &Config,
        scope: &Scope<'_>,
        credential: &Resolved,
    ) -> Result<Value, String> {
        let mut url = self.events(&cfg.calendar_id);
        let method = if cfg.operation == Operation::Update {
            let event_id = render(&cfg.event_id, scope)?;
            if !valid_id(&event_id, 1024) {
                return Err("enter a valid provider event ID".into());
            }
            url.path_segments_mut()
                .expect("fixed HTTP endpoint")
                .push(&event_id);
            Method::PATCH
        } else {
            Method::POST
        };
        url.query_pairs_mut().append_pair("fields", EVENT_FIELDS);
        let event = cfg.event(scope)?;
        let result = self
            .request(
                self.client.http.request(method, url).json(&event),
                credential,
            )
            .await?;
        check_event(&result)?;
        Ok(result)
    }
}

fn check_event(event: &Value) -> Result<(), String> {
    if event["id"].as_str().is_none_or(str::is_empty) {
        return Err("Google Calendar returned an event without a provider ID".into());
    }
    Ok(())
}

fn output_size(value: &Value) -> Result<usize, String> {
    value_size(value)
        .map(|size| size.saturating_add(1))
        .map_err(|_| "Google Calendar response exceeds the output byte limit".into())
}

#[async_trait]
impl Node for GoogleCalendar {
    fn descriptor(&self) -> NodeDescriptor {
        NodeDescriptor {
            kind: KIND.into(),
            display_name: "Google Calendar".into(),
            category: "Integrations".into(),
            description: "List, create, or update events on one Google Calendar.".into(),
            icon: "calendar-days".into(),
            inputs: vec![MAIN.into()],
            outputs: vec![MAIN.into()],
            dynamic_outputs: false,
            trigger: false,
            config_schema: json!({"fields":[
                {"name":"credential","label":"Google OAuth credential","type":"credential","required":true},
                {"name":"calendarId","label":"Calendar ID (or primary)","type":"string","runtimeExpression":false,"required":true},
                {"name":"operation","label":"Operation","type":"select","default":"list","runtimeExpression":false,
                 "options":[{"value":"list","label":"List events"},{"value":"create","label":"Create event"},{"value":"update","label":"Update event"}]},
                {"name":"timeMin","label":"Window start (RFC 3339)","type":"string","expression":true,"showIf":{"operation":["list"]}},
                {"name":"timeMax","label":"Window end (RFC 3339)","type":"string","expression":true,"showIf":{"operation":["list"]}},
                {"name":"maxPages","label":"Maximum pages (1–10)","type":"number","default":5,"runtimeExpression":false,"showIf":{"operation":["list"]}},
                {"name":"pageToken","label":"Page token (optional)","type":"string","expression":true,"showIf":{"operation":["list"]}},
                {"name":"eventId","label":"Provider event ID","type":"string","expression":true,"showIf":{"operation":["update"]}},
                {"name":"summary","label":"Title","type":"string","expression":true,"showIf":{"operation":["create","update"]}},
                {"name":"description","label":"Description","type":"text","expression":true,"showIf":{"operation":["create","update"]}},
                {"name":"location","label":"Location","type":"string","expression":true,"showIf":{"operation":["create","update"]}},
                {"name":"start","label":"Start (date or RFC 3339)","type":"string","expression":true,"showIf":{"operation":["create","update"]}},
                {"name":"end","label":"End (date or RFC 3339)","type":"string","expression":true,"showIf":{"operation":["create","update"]}},
                {"name":"timeZone","label":"IANA time zone (optional)","type":"string","widget":"timezone","clearable":true,"expression":true,"showIf":{"operation":["create","update"]}}
            ]}),
            credentials: &[CredentialField {
                field: "credential",
                types: &[AUTHORIZATION_CODE],
                required: true,
            }],
        }
    }

    fn check_config(&self, value: &Value) -> Result<(), String> {
        Config::parse(value).map(|_| ())
    }

    fn allows_automatic_retry(&self) -> bool {
        // A provider can commit a write before the response reaches the worker.
        false
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let cfg = Config::parse(ctx.config).map_err(NodeError::Config)?;
        let credential = super::credential(&ctx, AUTHORIZATION_CODE).await?;
        let items = ctx.take_main();
        let base = ctx.scope();
        let mut output = Vec::new();
        let mut errors = Vec::new();
        let mut remaining = MAX_OUTPUT_BYTES;
        let mut sources = ctx.output_sources();
        for (index, item) in items.iter().enumerate() {
            let scope = base.item(item, &items, index);
            let result = match cfg.operation {
                Operation::List => self.list(&cfg, &scope, &credential).await,
                _ => self.write(&cfg, &scope, &credential).await,
            };
            match result {
                Ok(result) => {
                    remaining = output_size(&result)
                        .ok()
                        .and_then(|bytes| remaining.checked_sub(bytes))
                        .ok_or_else(|| {
                            NodeError::Execution(
                                "Google Calendar results exceeded the output byte limit".into(),
                            )
                        })?;
                    output.push(result);
                    sources.record(MAIN, (0, index), None);
                }
                Err(error) => {
                    ctx.item_error(&mut errors, index, item, credential.secrets.redact(&error))?
                }
            }
        }
        ctx.record_sources(sources);
        Ok(NodeResult::with_errors(
            PortItems::from([(MAIN.into(), output)]),
            errors,
        ))
    }
}
