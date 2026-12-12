use std::sync::Arc;

use async_trait::async_trait;
use chrono::NaiveDate;
use reqwest::{RequestBuilder, StatusCode, Url};
use serde_json::{Value, json};
use wormation_credentials::Resolved;
use wormation_db::Uuid;
use wormation_expr::{Scope, render_string};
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

const KIND: &str = "integration.capacities";
const BASE: &str = "https://api.capacities.io";
const MARKDOWN: &str = "{{ $json.markdown }}";
const MAX_REPLY: usize = 512 * 1024;
const UNSUPPORTED: &str =
    "check that the Capacities structure supports Markdown and belongs to the selected space";

pub(super) fn register(registry: &mut Registry, network: &HttpOptions) {
    registry.register(Arc::new(Capacities(Client::new(network))));
}

struct Capacities(Client);

enum Operation<'a> {
    Append { date: &'a str },
    Create { structure: &'a str },
    SaveLink { url: &'a str },
}

struct Config<'a> {
    base: Url,
    space: Uuid,
    operation: Operation<'a>,
    markdown: &'a str,
    retry_key: &'a str,
}

impl<'a> Config<'a> {
    fn parse(config: &'a Value) -> Result<Self, String> {
        let operation = match config["operation"].as_str().unwrap_or("appendDailyNote") {
            "appendDailyNote" => Operation::Append {
                date: config["date"].as_str().unwrap_or_default(),
            },
            "createObject" => {
                let structure = config["structureId"].as_str().unwrap_or_default().trim();
                if Uuid::parse_str(structure).is_err() && structure != "RootPage" {
                    return Err("select a custom structure UUID or RootPage".into());
                }
                Operation::Create { structure }
            }
            "saveWebLink" => Operation::SaveLink {
                url: config["url"].as_str().unwrap_or("{{ $json.url }}"),
            },
            _ => return Err("select a Capacities operation".into()),
        };
        let default_markdown = if matches!(operation, Operation::SaveLink { .. }) {
            ""
        } else {
            MARKDOWN
        };
        Ok(Self {
            base: fixed_url(config["baseUrl"].as_str().unwrap_or(BASE))?,
            space: config["spaceId"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .parse()
                .map_err(|_| "enter the fixed Capacities space UUID")?,
            operation,
            markdown: config["markdown"].as_str().unwrap_or(default_markdown),
            retry_key: config["retryKey"].as_str().unwrap_or_default(),
        })
    }

    fn endpoint(&self, path: &str) -> Url {
        let mut endpoint = self.base.clone();
        endpoint
            .path_segments_mut()
            .expect("fixed HTTP URL supports paths")
            .pop_if_empty()
            .extend(path.split('/'));
        endpoint
    }
}

fn request_version(request: RequestBuilder) -> RequestBuilder {
    request
        .timeout(TIMEOUT)
        .header("X-Capacities-Api-Version", "1.0.0")
}

fn check_status(status: StatusCode, operation: &str) -> Result<(), String> {
    match status {
        status if status.is_success() => Ok(()),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(format!(
            "Capacities denied {operation} (HTTP {status}); check the token's space and read/write scopes"
        )),
        StatusCode::TOO_MANY_REQUESTS => Err(format!(
            "Capacities rate limit reached during {operation} (HTTP 429); wait before retrying"
        )),
        _ => Err(format!("Capacities {operation} returned HTTP {status}")),
    }
}

impl Capacities {
    async fn check_space(&self, config: &Config<'_>, credential: &Resolved) -> Result<(), String> {
        let request = request_version(self.0.http.get(config.endpoint("space")))
            .build()
            .map_err(|_| "invalid Capacities space request")?;
        let reply = self
            .0
            .send_json(request, Some(credential), MAX_REPLY)
            .await?;
        check_status(reply.status, "space lookup")?;
        let actual = reply.body["id"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok());
        if actual != Some(config.space) {
            return Err("the Capacities token does not have access to the selected space".into());
        }
        Ok(())
    }

    async fn write(
        &self,
        config: &Config<'_>,
        scope: &Scope<'_>,
        credential: &Resolved,
    ) -> Result<Value, String> {
        let markdown = render_string(config.markdown, scope).map_err(|error| error.to_string())?;
        if markdown.len() > 200_000 {
            return Err("Capacities Markdown must be at most 200,000 bytes".into());
        }
        if !matches!(config.operation, Operation::SaveLink { .. }) && markdown.trim().is_empty() {
            return Err("enter the Markdown to write to Capacities".into());
        }
        let (path, body) = match &config.operation {
            Operation::Append { date } => {
                let date = render_string(date, scope).map_err(|error| error.to_string())?;
                let mut body = json!({"markdown":markdown});
                if !date.trim().is_empty() {
                    let date = date
                        .trim()
                        .parse::<NaiveDate>()
                        .map_err(|_| "enter a daily note date in YYYY-MM-DD form")?;
                    body["date"] = json!(format!("{date}T00:00:00.000Z"));
                }
                ("blocks/daily-note/append", body)
            }
            Operation::Create { structure } => (
                "object/markdown",
                json!({"structureId":structure, "markdown":markdown}),
            ),
            Operation::SaveLink { url } => {
                let url = render_string(url, scope).map_err(|error| error.to_string())?;
                let parsed = Url::parse(url.trim()).map_err(|_| "enter an HTTP(S) web link")?;
                if !matches!(parsed.scheme(), "http" | "https")
                    || !parsed.has_host()
                    || !parsed.username().is_empty()
                    || parsed.password().is_some()
                    || url.len() > 8192
                {
                    return Err(
                        "enter an HTTP(S) web link without credentials (at most 8 KiB)".into(),
                    );
                }
                let mut body = json!({"url":parsed.as_str()});
                if !markdown.is_empty() {
                    body["markdown"] = json!(markdown);
                }
                ("object/url", body)
            }
        };
        let key = render_string(config.retry_key, scope).map_err(|error| error.to_string())?;
        if key.len() > 255 || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err("use at most 255 visible ASCII characters for the idempotency key".into());
        }
        let mut request = request_version(self.0.http.post(config.endpoint(path))).json(&body);
        if !key.is_empty() {
            request = request.header("Idempotency-Key", key);
        }
        let request = request
            .build()
            .map_err(|_| "invalid Capacities write request")?;
        if matches!(config.operation, Operation::Append { .. }) {
            let status = self.0.send_acknowledgement(request, credential).await?;
            check_status(status, "daily note append")?;
            return Ok(json!({"spaceId":config.space, "status":"accepted"}));
        }
        let reply = self
            .0
            .send_json(request, Some(credential), MAX_REPLY)
            .await?;
        if matches!(config.operation, Operation::Create { .. })
            && matches!(
                reply.status,
                StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND | StatusCode::UNPROCESSABLE_ENTITY
            )
        {
            return Err(format!(
                "Capacities rejected object creation (HTTP {}); {UNSUPPORTED}",
                reply.status
            ));
        }
        check_status(reply.status, "creation")?;
        let id = reply.body["id"].as_str().and_then(|id| Uuid::parse_str(id).ok())
            .ok_or("Capacities did not return an object ID; check the space before repeating the write")?;
        Ok(json!({"spaceId":config.space, "id":id}))
    }
}

#[async_trait]
impl Node for Capacities {
    fn descriptor(&self) -> NodeDescriptor {
        NodeDescriptor {
            kind: KIND.into(),
            display_name: "Capacities".into(),
            description: "Append daily notes, create objects from Markdown, and save web links."
                .into(),
            category: "Integrations".into(),
            icon: "notebook-pen".into(),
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
                {"name":"operation","label":"Operation","type":"select","default":"appendDailyNote","options":[
                    {"value":"appendDailyNote","label":"Append to Daily Note"},
                    {"value":"createObject","label":"Create Object from Markdown"},
                    {"value":"saveWebLink","label":"Save Web Link"}
                ]},
                {"name":"baseUrl","label":"API base URL","type":"string","default":BASE,"runtimeExpression":false},
                {"name":"credential","label":"HTTP Bearer credential","type":"credential","required":true},
                {"name":"spaceId","label":"Space ID","type":"string","required":true,"runtimeExpression":false},
                {"name":"structureId","label":"Structure ID","type":"string","required":true,"runtimeExpression":false,"showIf":{"field":"operation","values":["createObject"]}},
                {"name":"date","label":"Date (YYYY-MM-DD)","type":"string","expression":true,"showIf":{"field":"operation","values":["appendDailyNote"]}},
                {"name":"url","label":"Web link URL","type":"string","required":true,"expression":true,"default":"{{ $json.url }}","showIf":{"field":"operation","values":["saveWebLink"]}},
                {"name":"markdown","label":"Markdown","type":"text","expression":true},
                {"name":"retryKey","label":"Idempotency key (optional)","type":"string","expression":true}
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
        self.check_space(&config, &credential)
            .await
            .map_err(NodeError::Execution)?;
        let items = ctx.take_main();
        let scope = ctx.scope();
        let mut output = Vec::with_capacity(items.len());
        let mut errors = Vec::new();
        let mut sources = ctx.output_sources();
        for (index, item) in items.iter().enumerate() {
            match self
                .write(&config, &scope.item(item, &items, index), &credential)
                .await
            {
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
