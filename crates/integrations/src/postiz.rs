use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, Utc};
use reqwest::{StatusCode, Url};
use serde_json::{Map, Value, json};
use wormation_expr::render_string;
use wormation_nodes::{
    CredentialField, HttpOptions, MAIN, Node, NodeContext, NodeDescriptor, NodeError, NodeResult,
    Registry,
};

use crate::{
    TIMEOUT,
    fixed_http::{Client, fixed_url},
};

const KIND: &str = "integration.postiz";
const BASE: &str = "https://api.postiz.com/public/v1";
const TEXT: &str = "{{ $json.text }}";
const SCHEDULED_AT: &str = "{{ $json.scheduledAt }}";
const MAX_REPLY: usize = 256 * 1024;
const AMBIGUOUS: &str =
    "Postiz did not confirm scheduling; check the Postiz calendar before retrying";

pub(super) fn register(registry: &mut Registry, network: &HttpOptions) {
    registry.register(Arc::new(Postiz(Client::new(network))));
}

struct Postiz(Client);

struct Config<'a> {
    base: Url,
    account: &'a str,
    text: &'a str,
    instant: &'a str,
    settings: Map<String, Value>,
}

impl<'a> Config<'a> {
    fn parse(value: &'a Value) -> Result<Self, String> {
        if !matches!(
            value.get("operation").and_then(Value::as_str),
            None | Some("schedule")
        ) {
            return Err("select Schedule Post".into());
        }
        let account = value["accountId"].as_str().unwrap_or_default().trim();
        if account.is_empty()
            || account.len() > 128
            || !account
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        {
            return Err("enter the fixed Postiz integration ID".into());
        }
        let settings = match &value["settings"] {
            Value::Null => Map::new(),
            Value::String(text) if text.len() <= 8192 => serde_json::from_str(text)
                .map_err(|_| "settings must be a JSON object".to_owned())?,
            Value::Object(object)
                if wormation_expr::value_size(&value["settings"])
                    .is_ok_and(|bytes| bytes <= 8192) =>
            {
                object.clone()
            }
            _ => return Err("provide a settings object of at most 8 KiB".into()),
        };
        Ok(Self {
            base: fixed_url(value["baseUrl"].as_str().unwrap_or(BASE))?,
            account,
            text: value["text"].as_str().unwrap_or(TEXT),
            instant: value["scheduledAt"].as_str().unwrap_or(SCHEDULED_AT),
            settings,
        })
    }

    fn endpoint(&self, resource: &str) -> Url {
        let mut endpoint = self.base.clone();
        endpoint
            .path_segments_mut()
            .expect("fixed HTTP URL supports paths")
            .pop_if_empty()
            .push(resource);
        endpoint
    }
}

#[async_trait]
impl Node for Postiz {
    fn descriptor(&self) -> NodeDescriptor {
        NodeDescriptor {
            kind: KIND.into(),
            display_name: "Postiz".into(),
            description: "Schedule a text post on one connected Postiz account.".into(),
            category: "Integrations".into(),
            icon: "calendar-plus".into(),
            inputs: vec![MAIN.into()],
            outputs: vec![MAIN.into()],
            dynamic_outputs: false,
            trigger: false,
            config_schema: json!({"fields":[
                {"name":"operation","label":"Operation","type":"select","options":[{"value":"schedule","label":"Schedule Post"}],"default":"schedule"},
                {"name":"baseUrl","label":"Public API base URL","type":"string","default":BASE,"runtimeExpression":false},
                {"name":"credential","label":"HTTP Header credential","type":"credential","required":true},
                {"name":"accountId","label":"Integration ID","type":"string","required":true,"runtimeExpression":false},
                {"name":"text","label":"Post text","type":"text","expression":true,"default":TEXT},
                {"name":"scheduledAt","label":"Scheduled at","type":"string","expression":true,"default":SCHEDULED_AT},
                {"name":"settings","label":"Provider settings (JSON)","type":"code","default":"{}","runtimeExpression":false}
            ]}),
            credentials: &[CredentialField {
                field: "credential",
                types: &["httpHeader"],
                required: true,
            }],
        }
    }

    fn check_config(&self, config: &Value) -> Result<(), String> {
        Config::parse(config).map(drop)
    }

    fn allows_automatic_retry(&self) -> bool {
        false
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let mut config = Config::parse(ctx.config).map_err(NodeError::Config)?;
        let items = ctx.take_main();
        let [item] = items.as_slice() else {
            return Err(NodeError::Execution(
                "Postiz scheduling requires one input item".into(),
            ));
        };
        let scope = ctx.scope();
        let scope = scope.item(item, &items, 0);
        let text = render_string(config.text, &scope)?;
        if text.trim().is_empty() || text.len() > 16 * 1024 {
            return Err(NodeError::Execution(
                "enter non-empty post text of at most 16 KiB".into(),
            ));
        }
        let scheduled = DateTime::parse_from_rfc3339(&render_string(config.instant, &scope)?)
            .map_err(|_| NodeError::Execution("enter an ISO 8601 time with a UTC offset".into()))?
            .with_timezone(&Utc);
        if scheduled <= Utc::now() {
            return Err(NodeError::Execution(
                "scheduled time must be in the future".into(),
            ));
        }
        let credential = crate::credential(&ctx, "httpHeader").await?;
        if !credential
            .public
            .get("header")
            .is_some_and(|header| header.eq_ignore_ascii_case("authorization"))
        {
            return Err(NodeError::Config(
                "set the Postiz credential header to Authorization".into(),
            ));
        }
        let request = self
            .0
            .http
            .get(config.endpoint("integrations"))
            .timeout(TIMEOUT)
            .build()
            .map_err(|_| NodeError::Config("invalid Postiz integrations URL".into()))?;
        let result = self
            .0
            .send_json(request, Some(&credential), MAX_REPLY)
            .await
            .map_err(NodeError::Execution)?;
        if !result.status.is_success() {
            return Err(NodeError::Execution(format!(
                "Postiz account lookup returned HTTP {}",
                result.status
            )));
        }
        let accounts = result.body.as_array().ok_or_else(|| {
            NodeError::Execution("Postiz returned an invalid account list".into())
        })?;
        let provider = accounts
            .iter()
            .find(|account| account["id"].as_str() == Some(config.account))
            .filter(|account| account["disabled"].as_bool() != Some(true))
            .and_then(|account| account["identifier"].as_str())
            .filter(|provider| !provider.is_empty() && provider.len() <= 128)
            .ok_or_else(|| {
                NodeError::Execution(
                    "the selected Postiz account is disconnected, disabled, or unavailable".into(),
                )
            })?;
        config.settings.insert("__type".into(), json!(provider));
        let date = scheduled.to_rfc3339_opts(SecondsFormat::Millis, true);
        let request = self.0.http.post(config.endpoint("posts")).timeout(TIMEOUT)
            .json(&json!({
                "type":"schedule", "date":date, "shortLink":false, "tags":[],
                "posts":[{"integration":{"id":config.account}, "value":[{"content":text,"image":[]}], "settings":config.settings}]
            }))
            .build().map_err(|_| NodeError::Config("invalid Postiz scheduling request".into()))?;
        let result = self
            .0
            .send_json(request, Some(&credential), MAX_REPLY)
            .await
            .map_err(|_| NodeError::Execution(AMBIGUOUS.into()))?;
        if result.status.is_server_error() || result.status == StatusCode::REQUEST_TIMEOUT {
            return Err(NodeError::Execution(AMBIGUOUS.into()));
        }
        if !result.status.is_success() {
            return Err(NodeError::Execution(format!(
                "Postiz scheduling returned HTTP {}",
                result.status
            )));
        }
        let Some([post]) = result.body.as_array().map(Vec::as_slice) else {
            return Err(NodeError::Execution(AMBIGUOUS.into()));
        };
        let id = post["postId"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 128)
            .filter(|_| post["integration"].as_str() == Some(config.account))
            .ok_or_else(|| NodeError::Execution(AMBIGUOUS.into()))?;
        let mut sources = ctx.output_sources();
        sources.record(MAIN, (0, 0), None);
        ctx.record_sources(sources);
        Ok(NodeResult::main(vec![json!({
            "postId":id, "integrationId":config.account, "status":"scheduled", "scheduledAt":date
        })]))
    }
}
