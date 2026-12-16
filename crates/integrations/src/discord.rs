use crate::{
    TIMEOUT,
    fixed_http::{Client, fixed_url},
};
use async_trait::async_trait;
use chrono::{Duration, Utc};
use reqwest::{Method, Url};
use serde_json::{Value, json};
use std::sync::Arc;
use wormation_credentials::Resolved;
use wormation_db::{PgPool, Uuid, discord_waits};
use wormation_expr::{Scope, is_template, render};
use wormation_nodes::{
    CredentialField, HttpOptions, MAIN, Node, NodeContext, NodeDescriptor, NodeError, NodeResult,
    PortItems, Registry,
};
use wormation_triggers::discord_approval::{response_id, valid_id};

mod schema;
#[cfg(test)]
mod tests;
const BASE: &str = "https://discord.com";
const INVALID: &str = "malformed Discord response";
const UNKNOWN: &str = "Discord prompt delivery unresolved; check the channel before retrying";

pub(super) fn register(registry: &mut Registry, pool: PgPool, network: &HttpOptions) {
    registry
        .register_version(
            2,
            Arc::new(Discord {
                pool,
                client: Client::new(network),
                application: std::env::var("WORMATION_DISCORD_APPLICATION_ID")
                    .ok()
                    .filter(|v| valid_id(v)),
            }),
        )
        .expect("unique Discord version");
}
struct Discord {
    pool: PgPool,
    client: Client,
    application: Option<String>,
}

struct Request {
    op: String,
    method: Method,
    url: Url,
    body: Value,
    reason: String,
    ids: Value,
    limit: usize,
    wait: Option<(bool, i32)>,
}

fn build(cfg: &Value, scope: Option<&Scope<'_>>) -> Result<Request, String> {
    let setting = |key: &str, default: &str| {
        cfg.get(key).map_or_else(
            || Ok(default.to_owned()),
            |v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("invalid {key}"))
            },
        )
    };
    let text = |key: &str, max: usize, required: bool| -> Result<String, String> {
        let raw = setting(key, "")?;
        let s = if is_template(&raw) {
            let Some(scope) = scope else {
                return Ok("1".into());
            };
            match render(&raw, scope) {
                Ok(Value::String(s)) => s,
                _ => return Err(format!("expected text for {key}")),
            }
        } else {
            raw
        };
        if (required && s.trim().is_empty()) || s.encode_utf16().count() > max {
            return Err(format!("invalid {key} (maximum {max} characters)"));
        }
        Ok(s)
    };
    let number = |key: &str, default: i64, min: i64, max: i64| {
        cfg.get(key)
            .map_or(Some(default), Value::as_i64)
            .filter(|n| (min..=max).contains(n))
            .ok_or_else(|| format!("{key} must be {min}–{max}"))
    };
    let id = |key: &str, required: bool| -> Result<String, String> {
        let s = text(key, 20, required)?;
        if valid_id(&s) || (!required && s.is_empty()) {
            Ok(s)
        } else {
            Err(format!("invalid Discord {key}"))
        }
    };
    let mut url = fixed_url(&setting("baseUrl", BASE)?)?;
    if url.path() != "/" {
        return Err("enter the Discord origin without a path".into());
    }
    let resource = setting("resource", "message")?;
    let op = match resource.as_str() {
        "message" => setting("operation", "send")?,
        "channel" => setting("channelOperation", "get")?,
        "member" => setting("memberOperation", "list")?,
        _ => return Err("select a Discord resource".into()),
    };
    let mut ids = json!({});
    let mut target = |key: &str| -> Result<String, String> {
        let v = id(key, true)?;
        ids[key] = json!(v);
        Ok(v)
    };
    let mut body = json!({});
    let mut limit = 0;
    let mut wait = None;
    let mut audit = false;
    let (method, path) = match resource.as_str() {
        "channel" => {
            let create = op == "create";
            let path = if create || op == "list" {
                format!("guilds/{}/channels", target("serverId")?)
            } else {
                format!("channels/{}", target("channelId")?)
            };
            let method = match op.as_str() {
                "get" | "list" => Method::GET,
                "delete" => {
                    audit = true;
                    Method::DELETE
                }
                "create" | "update" => {
                    audit = true;
                    let name = text("name", 100, create)?;
                    if !name.trim().is_empty() {
                        body["name"] = json!(name)
                    }
                    let kind = if create {
                        match setting("channelType", "text")?.as_str() {
                            "text" => 0,
                            "voice" => 2,
                            "category" => 4,
                            _ => return Err("invalid channel type".into()),
                        }
                    } else {
                        0
                    };
                    if create {
                        body["type"] = json!(kind)
                    }
                    if kind != 4 {
                        let parent = id("parentId", false)?;
                        if !parent.is_empty() {
                            body["parent_id"] = json!(parent)
                        } else if !create && cfg["detach"] == true {
                            body["parent_id"] = Value::Null
                        }
                    }
                    if kind == 0 {
                        let topic = text("topic", 1024, false)?;
                        if !topic.is_empty() || (!create && cfg["clearTopic"] == true) {
                            body["topic"] = json!(topic)
                        }
                    }
                    if body == json!({}) {
                        return Err("provide a channel change".into());
                    }
                    if create { Method::POST } else { Method::PATCH }
                }
                _ => return Err("invalid channel operation".into()),
            };
            (method, path)
        }
        "message" => {
            let mut path = format!("channels/{}/messages", target("channelId")?);
            let method = match op.as_str() {
                "send" | "wait" => {
                    body = json!({"content":text("content",2000,true)?,"allowed_mentions":{"parse":[],"replied_user":false}});
                    if op == "wait" {
                        target("responderId")?;
                        let modal = match setting("mode", "choice")?.as_str() {
                            "choice" => false,
                            "text" => true,
                            _ => return Err("invalid response mode".into()),
                        };
                        wait = Some((modal, number("minutes", 1440, 1, 10080)? as i32 * 60));
                    } else {
                        let reply = id("replyId", false)?;
                        if !reply.is_empty() {
                            body["message_reference"] = json!({"message_id":reply})
                        }
                    }
                    Method::POST
                }
                "list" => Method::GET,
                "get" | "delete" | "react" => {
                    path.push_str(&format!("/{}", target("messageId")?));
                    match op.as_str() {
                        "get" => Method::GET,
                        "delete" => {
                            audit = true;
                            Method::DELETE
                        }
                        // Only a rendered item has an emoji to validate and encode.
                        "react"
                            if scope.is_none()
                                && cfg["emoji"].as_str().is_some_and(is_template) =>
                        {
                            Method::PUT
                        }
                        _ => {
                            let emoji = text("emoji", 80, true)?;
                            let custom = emoji.split_once(':').is_some_and(|(name, n)| {
                                valid_id(n)
                                    && (2..=32).contains(&name.len())
                                    && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                            });
                            if !custom
                                && (emoji.is_ascii()
                                    || emoji.chars().any(|c| {
                                        c.is_ascii()
                                            && !c.is_ascii_digit()
                                            && !matches!(c, '#' | '*')
                                    }))
                            {
                                return Err("enter Unicode emoji or name:id".into());
                            }
                            const SEGMENT: &percent_encoding::AsciiSet =
                                &percent_encoding::NON_ALPHANUMERIC.remove(b'_');
                            let encoded = percent_encoding::utf8_percent_encode(&emoji, SEGMENT);
                            path.push_str(&format!("/reactions/{encoded}/@me"));
                            Method::PUT
                        }
                    }
                }
                _ => return Err("invalid message operation".into()),
            };
            (method, path)
        }
        _ => {
            let server = target("serverId")?;
            if op == "list" {
                (Method::GET, format!("guilds/{server}/members"))
            } else {
                audit = true;
                let user = target("userId")?;
                let member = format!("guilds/{server}/members/{user}");
                match op.as_str() {
                    "ban" | "unban" => {
                        if op == "ban" {
                            body["delete_message_seconds"] =
                                json!(number("deleteSeconds", 0, 0, 604800)?)
                        }
                        (
                            if op == "ban" {
                                Method::PUT
                            } else {
                                Method::DELETE
                            },
                            format!("guilds/{server}/bans/{user}"),
                        )
                    }
                    "kick" => (Method::DELETE, member),
                    "addRole" | "removeRole" => (
                        if op == "addRole" {
                            Method::PUT
                        } else {
                            Method::DELETE
                        },
                        format!("{member}/roles/{}", target("roleId")?),
                    ),
                    "timeout" => {
                        body["communication_disabled_until"] = match setting("timeoutMode", "set")?
                            .as_str()
                        {
                            "clear" => Value::Null,
                            "set" => json!(
                                Utc::now() + Duration::seconds(number("seconds", 60, 1, 2419200)?)
                            ),
                            _ => return Err("invalid timeout mode".into()),
                        };
                        (Method::PATCH, member)
                    }
                    _ => return Err("invalid member operation".into()),
                }
            }
        }
    };
    url.set_path(&format!("/api/v10/{path}"));
    if op == "list" && resource != "channel" {
        limit = number("limit", 25, 1, 100)? as usize;
        let key = if resource == "member" {
            "after"
        } else {
            "before"
        };
        let cursor = id(key, false)?;
        url.query_pairs_mut()
            .append_pair("limit", &limit.to_string());
        if !cursor.is_empty() {
            url.query_pairs_mut().append_pair(key, &cursor);
        }
    }
    let reason = if audit {
        text("reason", 512, false)?
    } else {
        String::new()
    };
    Ok(Request {
        op,
        method,
        url,
        body,
        reason,
        ids,
        limit,
        wait,
    })
}

fn snowflake(value: &Value) -> Result<&str, String> {
    value
        .as_str()
        .filter(|s| valid_id(s))
        .ok_or_else(|| INVALID.into())
}

impl Discord {
    async fn dispatch(&self, r: &Request, auth: &Resolved) -> Result<Value, String> {
        let mut builder = self
            .client
            .http
            .request(r.method.clone(), r.url.clone())
            .timeout(TIMEOUT);
        if r.body != json!({}) {
            builder = builder.json(&r.body)
        }
        if !r.reason.is_empty() {
            builder = builder.header(
                "X-Audit-Log-Reason",
                percent_encoding::utf8_percent_encode(
                    &r.reason,
                    percent_encoding::NON_ALPHANUMERIC,
                )
                .to_string(),
            )
        }
        let reply = self
            .client
            .send_json_with_errors(
                builder.build().map_err(|_| "invalid Discord request")?,
                auth,
                2 * 1024 * 1024,
            )
            .await?;
        let status = reply.status.as_u16();
        let result = reply.body;
        if !reply.status.is_success() {
            let mut message = match status {
                403 => "missing permission",
                404 => "object not found",
                429 => "rate limited",
                _ => "request rejected",
            }
            .to_owned();
            if let Some(code) = result["code"].as_u64() {
                message.push_str(&format!(" (code {code})"))
            }
            if status == 429
                && let Some(s) = result["retry_after"]
                    .as_f64()
                    .filter(|s| s.is_finite() && *s >= 0.)
            {
                message.push_str(&format!("; retry after {s} seconds"))
            }
            return Err(format!("HTTP {status}: {message}"));
        }
        let member = r.ids.get("userId").is_some();
        let message = r.url.path().contains("/messages");
        if matches!(
            r.op.as_str(),
            "react" | "kick" | "ban" | "unban" | "addRole" | "removeRole"
        ) || (message && r.op == "delete")
        {
            if status != 204 {
                return Err(INVALID.into());
            }
            let mut receipt = r.ids.clone();
            receipt["ok"] = json!(true);
            receipt["operation"] = json!(r.op);
            return Ok(receipt);
        }
        if r.op == "list" {
            let rows = result.as_array().ok_or(INVALID)?;
            let members = r.url.path().ends_with("/members");
            if r.limit > 0 && rows.len() > r.limit {
                return Err(INVALID.into());
            }
            let mut next = None;
            for row in rows {
                let id = snowflake(if members {
                    &row["user"]["id"]
                } else {
                    &row["id"]
                })?;
                if members || next.is_none_or(|v: &str| (v.len(), v) > (id.len(), id)) {
                    next = Some(id)
                }
            }
            if rows.len() != r.limit {
                next = None
            }
            return Ok(if members {
                json!({"members":rows,"nextAfter":next})
            } else if message {
                json!({"messages":rows,"nextBefore":next})
            } else {
                json!({"channels":rows})
            });
        }
        let actual = snowflake(if member {
            &result["user"]["id"]
        } else {
            &result["id"]
        })?;
        let expected = if member {
            "userId"
        } else if message {
            "messageId"
        } else {
            "channelId"
        };
        if r.ids[expected].as_str().is_some_and(|s| s != actual) {
            return Err(INVALID.into());
        }
        Ok(result)
    }

    async fn prompt(
        &self,
        ctx: &NodeContext<'_>,
        mut r: Request,
        modal: bool,
        seconds: i32,
    ) -> Result<NodeResult, String> {
        let tenant = ctx.run.tenant_id.ok_or("requires a tenant")?;
        let run = ctx
            .run
            .run_id
            .parse::<Uuid>()
            .map_err(|_| "requires a stored run")?;
        let application = self
            .application
            .as_deref()
            .ok_or("configure the Discord application on server and worker")?;
        let (w, created) = discord_waits::reserve(
            &self.pool,
            tenant,
            run,
            ctx.node_id,
            discord_waits::Prompt {
                application,
                channel: snowflake(&r.ids["channelId"])?,
                responder: snowflake(&r.ids["responderId"])?,
                modal,
                seconds,
            },
        )
        .await
        .map_err(|_| "cannot reserve Discord response")?;
        if created {
            let auth = bot(ctx).await.map_err(|e| e.to_string())?;
            let button = |action: &str, label: &str| json!({"type":2,"style":1,"label":label,"custom_id":response_id(tenant,w.reference,action)});
            let buttons = if modal {
                vec![button("open", "Respond")]
            } else {
                vec![button("yes", "Yes"), button("no", "No")]
            };
            r.body["components"] = json!([{"type":1,"components":buttons}]);
            r.body["nonce"] = json!(&w.reference.simple().to_string()[..24]);
            r.body["enforce_nonce"] = json!(true);
            let result = self
                .dispatch(&r, &auth)
                .await
                .map_err(|e| format!("{e}; {UNKNOWN}"))?;
            discord_waits::sent(&self.pool, tenant, w.reference, snowflake(&result["id"])?)
                .await
                .map_err(|_| UNKNOWN)?;
        } else if w.message.is_none() {
            return Err(UNKNOWN.into());
        } else if w.answered_at.is_some() || w.expired {
            return Ok(NodeResult::main(vec![
                json!({"status":if w.response.is_some(){"answered"}else{"timedOut"},"channelId":w.channel,"messageId":w.message,"responderId":w.answered_at.map(|_|w.responder),"response":w.response,"respondedAt":w.answered_at}),
            ]));
        }
        Ok(NodeResult::Suspend { until: w.deadline })
    }
}

async fn bot(ctx: &NodeContext<'_>) -> Result<Resolved, NodeError> {
    let auth = crate::credential(ctx, "httpHeader").await?;
    if !auth
        .public
        .get("header")
        .is_some_and(|h| h.eq_ignore_ascii_case("authorization"))
        || !auth
            .secrets
            .get("value")
            .and_then(|v| v.strip_prefix("Bot "))
            .is_some_and(|v| !v.trim().is_empty())
    {
        return Err(NodeError::Config("select a Discord Bot credential".into()));
    }
    Ok(auth)
}

#[async_trait]
impl Node for Discord {
    fn descriptor(&self) -> NodeDescriptor {
        NodeDescriptor {
            kind: "integration.discord".into(),
            display_name: "Discord".into(),
            description: "Manage channels, messages and members, or wait for a signed response."
                .into(),
            category: "Integrations".into(),
            icon: "brand:discord".into(),
            inputs: vec![MAIN.into()],
            outputs: vec![MAIN.into()],
            dynamic_outputs: false,
            trigger: false,
            config_schema: schema::fields(),
            credentials: &[CredentialField {
                field: "credential",
                types: &["httpHeader"],
                required: true,
            }],
        }
    }
    fn check_config(&self, cfg: &Value) -> Result<(), String> {
        build(cfg, None).map(|_| ())
    }
    fn allows_automatic_retry(&self) -> bool {
        false
    }
    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let template = build(ctx.config, None).map_err(NodeError::Config)?;
        let items = ctx.take_main();
        let scope = ctx.scope();
        if let Some((modal, seconds)) = template.wait {
            let [item] = items.as_slice() else {
                return Err(NodeError::Execution(
                    "Discord wait requires exactly one input".into(),
                ));
            };
            let r = build(ctx.config, Some(&scope.item(item, &items, 0)))
                .map_err(NodeError::Execution)?;
            return self
                .prompt(&ctx, r, modal, seconds)
                .await
                .map_err(|e| NodeError::Execution(format!("Discord wait: {e}")));
        }
        let auth = bot(&ctx).await?;
        let mut output = Vec::new();
        let mut errors = Vec::new();
        let mut sources = ctx.output_sources();
        for (index, item) in items.iter().enumerate() {
            let result = match build(ctx.config, Some(&scope.item(item, &items, index))) {
                Ok(r) => self.dispatch(&r, &auth).await,
                Err(e) => Err(e),
            };
            match result {
                Ok(row) => {
                    sources.record(MAIN, (0, index), None);
                    output.push(row)
                }
                Err(e) => ctx.item_error(
                    &mut errors,
                    index,
                    item,
                    format!("Discord {}: {e}", template.op),
                )?,
            }
        }
        ctx.record_sources(sources);
        Ok(NodeResult::with_errors(
            PortItems::from([(MAIN.into(), output)]),
            errors,
        ))
    }
}
