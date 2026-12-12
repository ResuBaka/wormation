use std::sync::Arc;

use async_trait::async_trait;
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use wormation_credentials::Resolved;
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

const KIND: &str = "integration.homeAssistant";
const ENTITY: &str = "{{ $json.entityId }}";
const MAX_REPLY: usize = 256 * 1024;
const INVALID_ENTITY: &str = "enter a Home Assistant entity ID in domain.object_id form";

pub(super) fn register(registry: &mut Registry, network: &HttpOptions) {
    registry.register(Arc::new(HomeAssistant(Client::new(network))));
}

struct HomeAssistant(Client);

struct Config<'a> {
    origin: Url,
    entity: &'a str,
}

impl<'a> Config<'a> {
    fn parse(config: &'a Value) -> Result<Self, String> {
        if !matches!(
            config.get("operation").and_then(Value::as_str),
            None | Some("getState")
        ) {
            return Err("select Get Entity State".into());
        }
        let origin = fixed_url(config["baseUrl"].as_str().unwrap_or_default())?;
        if origin.path() != "/" {
            return Err("enter the Home Assistant origin without a path".into());
        }
        let entity = config["entityId"].as_str().unwrap_or(ENTITY);
        if !entity.contains("{{") && !valid_entity(entity.trim()) {
            return Err(INVALID_ENTITY.into());
        }
        Ok(Self { origin, entity })
    }
}

fn valid_entity(id: &str) -> bool {
    fn segment(text: &str) -> bool {
        !text.is_empty()
            && text
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    }
    id.len() <= 255
        && id
            .split_once('.')
            .is_some_and(|(domain, object)| segment(domain) && segment(object))
}

#[derive(Deserialize, Serialize)]
struct EntityState {
    entity_id: String,
    state: String,
    attributes: Map<String, Value>,
    last_changed: String,
    last_updated: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_reported: Option<String>,
}

impl HomeAssistant {
    async fn get_state(
        &self,
        config: &Config<'_>,
        scope: &Scope<'_>,
        credential: &Resolved,
    ) -> Result<Value, String> {
        let entity = render_string(config.entity, scope).map_err(|error| error.to_string())?;
        let entity = entity.trim();
        if !valid_entity(entity) {
            return Err(INVALID_ENTITY.into());
        }
        let mut endpoint = config.origin.clone();
        endpoint
            .path_segments_mut()
            .expect("fixed HTTP URL supports paths")
            .pop_if_empty()
            .extend(["api", "states", entity]);
        let request = self
            .0
            .http
            .get(endpoint)
            .timeout(TIMEOUT)
            .build()
            .map_err(|_| "invalid Home Assistant request")?;
        let reply = self
            .0
            .send_json(request, Some(credential), MAX_REPLY)
            .await?;
        match reply.status {
            StatusCode::NOT_FOUND => {
                return Err(format!("Home Assistant entity {entity} was not found"));
            }
            status if status.is_redirection() => {
                return Err("Home Assistant redirected the request; use its final origin".into());
            }
            status if !status.is_success() => {
                return Err(format!("Home Assistant returned HTTP {status}"));
            }
            _ => {}
        }
        let invalid = "Home Assistant returned an invalid state object";
        let state: EntityState = serde_json::from_value(reply.body).map_err(|_| invalid)?;
        if state.entity_id != entity {
            return Err(invalid.into());
        }
        Ok(json!(state))
    }
}

#[async_trait]
impl Node for HomeAssistant {
    fn descriptor(&self) -> NodeDescriptor {
        NodeDescriptor {
            kind: KIND.into(),
            display_name: "Home Assistant".into(),
            description: "Read a Home Assistant entity's state, attributes, and timestamps.".into(),
            category: "Integrations".into(),
            icon: "house-plug".into(),
            inputs: vec![MAIN.into()],
            outputs: vec![MAIN.into()],
            dynamic_outputs: false,
            trigger: false,
            config_schema: json!({"fields":[
                {"name":"operation","label":"Operation","type":"select","options":[{"value":"getState","label":"Get Entity State"}],"default":"getState"},
                {"name":"baseUrl","label":"Home Assistant origin","type":"string","required":true,"runtimeExpression":false},
                {"name":"credential","label":"HTTP Bearer credential","type":"credential","required":true},
                {"name":"entityId","label":"Entity ID","type":"string","required":true,"expression":true,"default":ENTITY}
            ]}),
            credentials: &[CredentialField {
                field: "credential",
                types: &["httpBearer"],
                required: true,
            }],
        }
    }

    fn check_config(&self, config: &Value) -> Result<(), String> {
        Config::parse(config).map(drop)
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let config = Config::parse(ctx.config).map_err(NodeError::Config)?;
        let credential = crate::credential(&ctx, "httpBearer").await?;
        let items = ctx.take_main();
        let scope = ctx.scope();
        let mut out = Vec::with_capacity(items.len());
        let mut errors = Vec::new();
        let mut sources = ctx.output_sources();
        for (index, item) in items.iter().enumerate() {
            match self
                .get_state(&config, &scope.item(item, &items, index), &credential)
                .await
            {
                Ok(state) => {
                    sources.record(MAIN, (0, index), None);
                    out.push(state);
                }
                Err(error) => {
                    ctx.item_error(&mut errors, index, item, credential.secrets.redact(&error))?;
                }
            }
        }
        ctx.record_sources(sources);
        Ok(NodeResult::with_errors(
            PortItems::from([(MAIN.into(), out)]),
            errors,
        ))
    }
}
