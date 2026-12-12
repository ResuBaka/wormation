use std::{collections::BTreeSet, sync::Arc};

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use reqwest::{RequestBuilder, StatusCode, Url};
use serde::Deserialize;
use serde_json::{Value, json};
use wormation_credentials::Resolved;
use wormation_db::Uuid;
use wormation_expr::{Scope, render_string, value_size};
use wormation_nodes::{
    CredentialField, HttpOptions, MAIN, Node, NodeContext, NodeDescriptor, NodeError, NodeResult,
    PortItems, Registry,
};

use crate::{
    TIMEOUT,
    fixed_http::{Client, fixed_url},
};

#[cfg(test)]
mod tests;

const KIND: &str = "integration.todoist";
const BASE: &str = "https://api.todoist.com/api/v1";
const CONTENT: &str = "{{ $json.content }}";
const ID: &str = "{{ $json.id }}";
const MAX_REPLY: usize = 512 * 1024;
const MAX_OUTPUT: usize = 2 * 1024 * 1024;
const MAX_PAGES: usize = 10;
const MAX_PAGE_SIZE: usize = 50;

pub(super) fn register(registry: &mut Registry, network: &HttpOptions) {
    registry.register(Arc::new(Todoist(Client::new(network))));
}

struct Todoist(Client);

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Operation {
    #[default]
    Create,
    Get,
    List,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Fields {
    operation: Operation,
    base_url: Option<String>,
    content: Option<String>,
    project_id: String,
    task_id: Option<String>,
    due: String,
    command_id: String,
    cursor: String,
    page_size: Option<usize>,
    max_pages: Option<usize>,
}

struct Config {
    base: Url,
    fields: Fields,
}

impl Config {
    fn parse(config: &Value) -> Result<Self, String> {
        let fields = Fields::deserialize(config).map_err(|_| "invalid Todoist configuration")?;
        if matches!(fields.operation, Operation::List)
            && (!(1..=MAX_PAGE_SIZE).contains(&fields.page_size.unwrap_or(MAX_PAGE_SIZE))
                || !(1..=MAX_PAGES).contains(&fields.max_pages.unwrap_or(1)))
        {
            return Err("select 1–50 tasks per page and 1–10 pages".into());
        }
        let base = fixed_url(fields.base_url.as_deref().unwrap_or(BASE))?;
        Ok(Self { base, fields })
    }

    fn endpoint(&self, segments: &[&str]) -> Url {
        let mut endpoint = self.base.clone();
        endpoint
            .path_segments_mut()
            .expect("fixed HTTP URL supports paths")
            .pop_if_empty()
            .extend(segments);
        endpoint
    }
}

fn render(template: &str, scope: &Scope<'_>) -> Result<String, String> {
    render_string(template, scope).map_err(|error| error.to_string())
}

fn stable_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with("tmp-")
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn due_date(due: &str) -> Result<String, String> {
    if let Ok(date) = due.parse::<NaiveDate>()
        && due == date.to_string()
    {
        return Ok(date.to_string());
    }
    let instant = DateTime::parse_from_rfc3339(due)
        .map_err(|_| "use YYYY-MM-DD or an RFC 3339 due time with a UTC offset")?;
    Ok(instant
        .with_timezone(&Utc)
        .to_rfc3339_opts(SecondsFormat::AutoSi, true))
}

fn validate_task(task: &Value) -> Result<(), String> {
    if !task["id"].as_str().is_some_and(stable_id) || !task["content"].is_string() {
        return Err("Todoist returned an invalid task".into());
    }
    Ok(())
}

#[derive(Deserialize)]
struct Page {
    results: Vec<Value>,
    next_cursor: Option<String>,
}

impl Todoist {
    async fn request(
        &self,
        request: RequestBuilder,
        credential: &Resolved,
    ) -> Result<Value, String> {
        let request = request
            .timeout(TIMEOUT)
            .build()
            .map_err(|_| "invalid Todoist request")?;
        let reply = self
            .0
            .send_json(request, Some(credential), MAX_REPLY)
            .await?;
        match reply.status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(format!(
                "Todoist rejected the credential or its permissions (HTTP {})",
                reply.status.as_u16()
            )),
            StatusCode::NOT_FOUND => {
                Err("the Todoist task or project was not found (HTTP 404)".into())
            }
            StatusCode::TOO_MANY_REQUESTS => {
                Err("Todoist rate limit reached (HTTP 429); wait before retrying".into())
            }
            status if !status.is_success() => Err(format!("Todoist returned HTTP {status}")),
            _ => Ok(reply.body),
        }
    }

    async fn create(
        &self,
        config: &Config,
        scope: &Scope<'_>,
        credential: &Resolved,
    ) -> Result<Value, String> {
        let fields = &config.fields;
        let content = render(fields.content.as_deref().unwrap_or(CONTENT), scope)?;
        if content.trim().is_empty() || content.len() > 8192 {
            return Err("enter non-empty Todoist task content of at most 8 KiB".into());
        }
        let project = render(&fields.project_id, scope)?;
        let due = render(&fields.due, scope)?;
        let mut args = json!({"content":content});
        if !project.trim().is_empty() {
            if !stable_id(project.trim()) {
                return Err("enter a valid Todoist project ID".into());
            }
            args["project_id"] = json!(project.trim());
        }
        if !due.trim().is_empty() {
            args["due"] = json!({"date":due_date(due.trim())?});
        }
        let key = render(&fields.command_id, scope)?;
        let command = if key.trim().is_empty() {
            Uuid::new_v4()
        } else {
            Uuid::parse_str(key.trim()).map_err(|_| "the Todoist command ID must be a UUID")?
        };
        // Keep the temporary ID fixed as well, so a replay can look up the
        // original task ID in the provider's temp_id_mapping.
        let temporary = Uuid::from_u128(command.as_u128() ^ 1).to_string();
        let command = command.to_string();
        let commands =
            json!([{"type":"item_add", "uuid":command, "temp_id":temporary, "args":args}])
                .to_string();
        let reply = self
            .request(
                self.0
                    .http
                    .post(config.endpoint(&["sync"]))
                    .form(&[("commands", commands)]),
                credential,
            )
            .await?;
        let status = &reply["sync_status"][&command];
        if status.is_object() {
            return Err("Todoist rejected task creation; check the task content, due date, and project permissions".into());
        }
        if status != "ok" {
            return Err("Todoist did not acknowledge task creation; check the project before repeating the write".into());
        }
        let id = reply["temp_id_mapping"][&temporary]
            .as_str()
            .filter(|id| stable_id(id))
            .ok_or(
                "Todoist did not return the task ID; check the project before repeating the write",
            )?;
        Ok(json!({"id":id, "commandId":command}))
    }

    async fn get(
        &self,
        config: &Config,
        scope: &Scope<'_>,
        credential: &Resolved,
    ) -> Result<Value, String> {
        let id = render(config.fields.task_id.as_deref().unwrap_or(ID), scope)?;
        if !stable_id(id.trim()) {
            return Err("enter a valid Todoist task ID".into());
        }
        let task = self
            .request(
                self.0.http.get(config.endpoint(&["tasks", id.trim()])),
                credential,
            )
            .await?;
        validate_task(&task)?;
        Ok(task)
    }

    async fn list(
        &self,
        config: &Config,
        scope: &Scope<'_>,
        credential: &Resolved,
    ) -> Result<Value, String> {
        let fields = &config.fields;
        let project = render(&fields.project_id, scope)?;
        if !stable_id(project.trim()) {
            return Err("enter a valid project ID to list Todoist tasks".into());
        }
        let page_size = fields.page_size.unwrap_or(MAX_PAGE_SIZE);
        let mut base = config.endpoint(&["tasks"]);
        base.query_pairs_mut().extend_pairs([
            ("project_id", project.trim()),
            ("limit", &page_size.to_string()),
        ]);
        let mut cursor = render(&fields.cursor, scope)?;
        let mut seen = BTreeSet::new();
        let mut tasks = Vec::new();
        let mut remaining = MAX_OUTPUT;
        let valid_cursor = |cursor: &str| {
            cursor.len() <= 2048 && cursor.bytes().all(|byte| byte.is_ascii_graphic())
        };
        if !valid_cursor(&cursor) {
            return Err("invalid Todoist starting cursor".into());
        }
        for _ in 0..fields.max_pages.unwrap_or(1) {
            let mut url = base.clone();
            if !cursor.is_empty() {
                url.query_pairs_mut().append_pair("cursor", &cursor);
                seen.insert(cursor);
            }
            let reply = self.request(self.0.http.get(url), credential).await?;
            let page: Page =
                serde_json::from_value(reply).map_err(|_| "invalid Todoist task page")?;
            if page.results.len() > page_size {
                return Err("Todoist exceeded the requested page size".into());
            }
            for task in page.results {
                validate_task(&task)?;
                let bytes = value_size(&task).map_err(|_| "Todoist task is too large")?;
                remaining = remaining
                    .checked_sub(bytes)
                    .ok_or("Todoist tasks exceeded the output byte limit")?;
                tasks.push(task);
            }
            cursor = page.next_cursor.unwrap_or_default();
            if cursor.is_empty() {
                break;
            }
            if !valid_cursor(&cursor) || seen.contains(&cursor) {
                return Err("Todoist returned an invalid or repeated cursor".into());
            }
        }
        Ok(json!({"tasks":tasks, "nextCursor":(!cursor.is_empty()).then_some(cursor)}))
    }
}

#[async_trait]
impl Node for Todoist {
    fn descriptor(&self) -> NodeDescriptor {
        NodeDescriptor {
            kind: KIND.into(),
            display_name: "Todoist".into(),
            description: "Create tasks, get a task, or list active tasks in a project.".into(),
            category: "Integrations".into(),
            icon: "list-todo".into(),
            inputs: vec![MAIN.into()],
            outputs: vec![MAIN.into()],
            dynamic_outputs: false,
            trigger: false,
            credentials: &[CredentialField {
                field: "credential",
                types: &["httpBearer"],
                required: true,
            }],
            config_schema: json!({"fields":[
                {"name":"operation","label":"Operation","type":"select","default":"create","runtimeExpression":false,"options":[
                    {"value":"create","label":"Create Task"},
                    {"value":"get","label":"Get Task"},
                    {"value":"list","label":"List Project Tasks"}
                ]},
                {"name":"baseUrl","label":"API base URL","type":"string","default":BASE,"runtimeExpression":false},
                {"name":"credential","label":"HTTP Bearer credential","type":"credential","required":true},
                {"name":"content","label":"Content","type":"text","default":CONTENT,"required":true,"expression":true,"showIf":{"field":"operation","values":["create"]}},
                {"name":"projectId","label":"Project ID","type":"string","expression":true,"showIf":{"field":"operation","values":["create","list"]}},
                {"name":"taskId","label":"Task ID","type":"string","default":ID,"required":true,"expression":true,"showIf":{"field":"operation","values":["get"]}},
                {"name":"due","label":"Due date or time","type":"string","expression":true,"showIf":{"field":"operation","values":["create"]}},
                {"name":"commandId","label":"Command UUID (optional)","type":"string","expression":true,"showIf":{"field":"operation","values":["create"]}},
                {"name":"pageSize","label":"Page size","type":"number","default":MAX_PAGE_SIZE,"min":1,"max":MAX_PAGE_SIZE,"showIf":{"field":"operation","values":["list"]}},
                {"name":"maxPages","label":"Maximum pages","type":"number","default":1,"min":1,"max":MAX_PAGES,"showIf":{"field":"operation","values":["list"]}},
                {"name":"cursor","label":"Starting cursor","type":"string","expression":true,"showIf":{"field":"operation","values":["list"]}}
            ]}),
        }
    }

    fn check_config(&self, config: &Value) -> Result<(), String> {
        Config::parse(config).map(drop)
    }

    fn allows_automatic_retry(&self) -> bool {
        false
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let config = Config::parse(ctx.config).map_err(NodeError::Config)?;
        let credential = crate::credential(&ctx, "httpBearer").await?;
        let items = ctx.take_main();
        let scope = ctx.scope();
        let mut output = Vec::with_capacity(items.len());
        let mut errors = Vec::new();
        let mut sources = ctx.output_sources();
        for (index, item) in items.iter().enumerate() {
            let scope = scope.item(item, &items, index);
            let result = match config.fields.operation {
                Operation::Create => self.create(&config, &scope, &credential).await,
                Operation::Get => self.get(&config, &scope, &credential).await,
                Operation::List => self.list(&config, &scope, &credential).await,
            };
            match result {
                Ok(result) => {
                    sources.record(MAIN, (0, index), None);
                    output.push(result);
                }
                Err(error) => {
                    ctx.item_error(&mut errors, index, item, credential.secrets.redact(&error))?;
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
