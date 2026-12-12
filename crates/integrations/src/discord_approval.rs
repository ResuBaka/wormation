use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};
use wormation_db::{PgPool, approvals};
use wormation_expr::render_string;
use wormation_nodes::{
    CredentialField, HttpOptions, MAIN, Node, NodeContext, NodeDescriptor, NodeError, NodeResult,
    Registry,
};
use wormation_triggers::discord_approval::{button_id, valid_id};

use crate::{
    TIMEOUT,
    fixed_http::{Client, fixed_url},
};

const BASE: &str = "https://discord.com";
const MESSAGE: &str = "Please review this workflow request.";

pub(super) fn register(registry: &mut Registry, pool: PgPool, network: &HttpOptions) {
    registry.register(Arc::new(DiscordApproval {
        pool,
        client: Client::new(network),
    }));
}

struct DiscordApproval {
    pool: PgPool,
    client: Client,
}

#[async_trait]
impl Node for DiscordApproval {
    fn descriptor(&self) -> NodeDescriptor {
        NodeDescriptor {
            kind: "integration.discordApproval".into(),
            display_name: "Discord Approval Request".into(),
            description: "Send Approve and Reject buttons for an Approval in this run.".into(),
            category: "Integrations".into(),
            icon: "message-square-check".into(),
            inputs: vec![MAIN.into()],
            outputs: vec![MAIN.into()],
            dynamic_outputs: false,
            trigger: false,
            config_schema: json!({"fields":[
                {"name":"baseUrl","label":"Discord API origin","type":"string","default":BASE,"runtimeExpression":false},
                {"name":"credential","label":"Discord bot credential","type":"credential","required":true},
                {"name":"channelId","label":"Channel ID","type":"string","required":true,"runtimeExpression":false},
                {"name":"approvalNodeId","label":"Approval node ID","type":"string","required":true,"runtimeExpression":false},
                {"name":"message","label":"Message","type":"text","default":MESSAGE,"expression":true}
            ]}),
            credentials: &[CredentialField {
                field: "credential",
                types: &["httpHeader"],
                required: true,
            }],
        }
    }

    fn check_config(&self, config: &Value) -> Result<(), String> {
        fixed_url(config["baseUrl"].as_str().unwrap_or(BASE))?;
        if !valid_id(config["channelId"].as_str().unwrap_or_default()) {
            return Err("enter the Discord channel ID".into());
        }
        let target = config["approvalNodeId"].as_str().unwrap_or_default();
        if target.trim().is_empty() || target.len() > 512 || target.contains("{{") {
            return Err("enter the fixed ID of the downstream Approval node".into());
        }
        Ok(())
    }

    fn allows_automatic_retry(&self) -> bool {
        false
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        self.check_config(ctx.config).map_err(NodeError::Config)?;
        let mut endpoint =
            fixed_url(ctx.config["baseUrl"].as_str().unwrap_or(BASE)).map_err(NodeError::Config)?;
        let channel = ctx.config["channelId"].as_str().unwrap_or_default();
        endpoint
            .path_segments_mut()
            .expect("fixed HTTP URL supports paths")
            .pop_if_empty()
            .extend(["api", "v10", "channels", channel, "messages"]);
        let tenant = ctx
            .run
            .tenant_id
            .ok_or_else(|| NodeError::Execution("Discord approval requires a tenant run".into()))?;
        let run =
            ctx.run.run_id.parse().map_err(|_| {
                NodeError::Execution("Discord approval requires a stored run".into())
            })?;
        let items = ctx.take_main();
        let Some(first) = items.first() else {
            return Ok(NodeResult::main(items));
        };
        let message = render_string(
            ctx.config["message"].as_str().unwrap_or(MESSAGE),
            &ctx.scope().item(first, &items, 0),
        )?;
        if message.trim().is_empty() || message.encode_utf16().count() > 2000 {
            return Err(NodeError::Execution(
                "enter a Discord message of 1–2000 characters".into(),
            ));
        }
        let credential = crate::credential(&ctx, "httpHeader").await?;
        if !credential
            .public
            .get("header")
            .is_some_and(|header| header.eq_ignore_ascii_case("authorization"))
            || !credential
                .secrets
                .get("value")
                .and_then(|value| value.strip_prefix("Bot "))
                .is_some_and(|token| !token.is_empty())
        {
            return Err(NodeError::Config(
                "use an Authorization credential with a Discord Bot token".into(),
            ));
        }
        let target = ctx.config["approvalNodeId"].as_str().unwrap_or_default();
        let button = approvals::discord_button(&self.pool, tenant, run, target)
            .await
            .map_err(|_| {
                NodeError::Execution("could not reserve the Discord approval buttons".into())
            })?
            .ok_or_else(|| NodeError::Config("select an Approval node in this run".into()))?;
        let request = self
            .client
            .http
            .post(endpoint)
            .timeout(TIMEOUT)
            .json(&json!({
                "content":message,
                "allowed_mentions":{"parse":[]},
                "components":[{"type":1,"components":[
                    {"type":2,"style":3,"label":"Approve","custom_id":button_id(tenant, button, true)},
                    {"type":2,"style":4,"label":"Reject","custom_id":button_id(tenant, button, false)}
                ]}]
            }))
            .build()
            .map_err(|_| NodeError::Config("invalid Discord approval request".into()))?;
        let reply = self
            .client
            .send_json(request, Some(&credential), 64 * 1024)
            .await
            .map_err(NodeError::Execution)?;
        if !reply.status.is_success() {
            return Err(NodeError::Execution(format!(
                "Discord returned HTTP {} while sending approval buttons",
                reply.status
            )));
        }
        let mut sources = ctx.output_sources();
        for index in 0..items.len() {
            sources.record(MAIN, (0, index), None);
        }
        ctx.record_sources(sources);
        Ok(NodeResult::main(items))
    }
}
