use std::sync::Arc;

use async_trait::async_trait;
use reqwest::{StatusCode, Url};
use scraper::Html;
use serde::Deserialize;
use serde_json::{Value, json};
use wormation_credentials::Resolved;
use wormation_expr::{Scope, render_string};
use wormation_nodes::{
    CredentialField, HttpOptions, MAIN, Node, NodeContext, NodeDescriptor, NodeError, NodeResult,
    PortItems, Registry,
};

use crate::fixed_http::{Client, fixed_url};

#[cfg(test)]
mod tests;

const KIND: &str = "integration.wordpress";
const POSTS_PATH: &str = "/wp-json/wp/v2/posts";
const MAX_REPLY_BYTES: usize = 2 * 1024 * 1024;
const AUTH_TYPES: &[&str] = &["httpBasic", "httpBearer"];
const CREDENTIALS: &[CredentialField] = &[CredentialField {
    field: "credential",
    types: AUTH_TYPES,
    required: false,
}];

pub(super) fn register(registry: &mut Registry, network: &HttpOptions) {
    registry.register(Arc::new(WordPress(Client::new(network))));
}

struct WordPress(Client);

enum Operation<'a> {
    Find {
        search: &'a str,
        page: &'a str,
        page_size: u64,
    },
    Get {
        id: &'a str,
    },
}

struct Config<'a> {
    url: Url,
    op: Operation<'a>,
}

impl<'a> Config<'a> {
    fn new(config: &'a Value) -> Result<Self, String> {
        let origin = fixed_url(config["siteOrigin"].as_str().unwrap_or_default())?;
        if origin.path() != "/" {
            return Err("enter the WordPress site origin without a path".into());
        }
        let op = match config["operation"].as_str().unwrap_or("find") {
            "find" => Operation::Find {
                search: config["search"].as_str().unwrap_or_default(),
                page: config["page"].as_str().unwrap_or("1"),
                page_size: config.get("pageSize").map_or(Ok(10), |value| {
                    value
                        .as_u64()
                        .filter(|value| (1..=25).contains(value))
                        .ok_or("page size must be an integer from 1 to 25")
                })?,
            },
            "get" => Operation::Get {
                id: config["postId"]
                    .as_str()
                    .filter(|id| !id.trim().is_empty())
                    .ok_or("enter a post ID")?,
            },
            _ => return Err("select a WordPress operation".into()),
        };
        Ok(Self { url: origin, op })
    }
}

#[derive(Deserialize)]
struct Post {
    id: u64,
    link: String,
    title: Rendered,
    content: Rendered,
}

#[derive(Deserialize)]
struct Rendered {
    rendered: String,
}

fn plain_text(source: &str) -> String {
    // A space between text nodes keeps words separated when block tags disappear.
    let fragment = Html::parse_fragment(source);
    fragment
        .root_element()
        .descendants()
        .filter_map(|node| {
            let text = node.value().as_text()?;
            let hidden = node.ancestors().any(|ancestor| {
                ancestor.value().as_element().is_some_and(|element| {
                    matches!(
                        element.name(),
                        "script"
                            | "style"
                            | "template"
                            | "iframe"
                            | "noscript"
                            | "object"
                            | "embed"
                    )
                })
            });
            (!hidden).then_some(text.text.as_ref())
        })
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

impl Post {
    fn into_item(self) -> Result<Value, String> {
        let link = Url::parse(&self.link).map_err(|_| "invalid WordPress post link")?;
        if self.id == 0
            || !matches!(link.scheme(), "http" | "https")
            || !link.username().is_empty()
            || link.password().is_some()
        {
            return Err("invalid WordPress post ID or link".into());
        }
        Ok(json!({
            "id": self.id,
            "link": self.link,
            "title": plain_text(&self.title.rendered),
            "content": plain_text(&self.content.rendered)
        }))
    }
}

fn render_positive(source: &str, scope: &Scope<'_>, field: &str) -> Result<u64, String> {
    render_string(source, scope)
        .map_err(|error| error.to_string())?
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|number| *number > 0)
        .ok_or_else(|| format!("{field} must be a positive whole number"))
}

impl WordPress {
    async fn lookup(
        &self,
        config: &Config<'_>,
        scope: &Scope<'_>,
        credential: Option<&Resolved>,
    ) -> Result<Value, String> {
        let mut url = config.url.clone();
        url.set_path(POSTS_PATH);
        url.query_pairs_mut()
            .append_pair("_fields", "id,link,title,content");
        let page = match config.op {
            Operation::Get { id } => {
                let id = render_positive(id, scope, "post ID")?;
                url.set_path(&format!("{POSTS_PATH}/{id}"));
                None
            }
            Operation::Find {
                search,
                page,
                page_size,
            } => {
                let page = render_positive(page, scope, "page")?;
                let search = render_string(search, scope).map_err(|error| error.to_string())?;
                if search.len() > 1024 {
                    return Err("WordPress search must be at most 1024 bytes".into());
                }
                let mut query = url.query_pairs_mut();
                query
                    .append_pair("page", &page.to_string())
                    .append_pair("per_page", &page_size.to_string());
                if !search.trim().is_empty() {
                    query.append_pair("search", search.trim());
                }
                Some((page, page_size))
            }
        };
        let request = self
            .0
            .http
            .get(url)
            .timeout(super::TIMEOUT)
            .build()
            .map_err(|_| "could not build WordPress request")?;
        let reply = self
            .0
            .send_json(request, credential, MAX_REPLY_BYTES)
            .await
            .map_err(|error| format!("WordPress: {error}"))?;
        match reply.status {
            StatusCode::NOT_FOUND if page.is_none() => {
                return Err("WordPress post not found (HTTP 404)".into());
            }
            status if !status.is_success() => {
                return Err(format!("WordPress returned HTTP {status}"));
            }
            _ => {}
        }
        let Some((page, page_size)) = page else {
            return serde_json::from_value::<Post>(reply.body)
                .map_err(|_| "invalid WordPress post response".to_owned())?
                .into_item();
        };
        let posts: Vec<Post> = serde_json::from_value(reply.body)
            .map_err(|_| "invalid WordPress post list response")?;
        if posts.len() as u64 > page_size {
            return Err("WordPress returned more posts than the requested page size".into());
        }
        let posts: Vec<Value> = posts
            .into_iter()
            .map(Post::into_item)
            .collect::<Result<_, _>>()?;
        let next_page = reply
            .headers
            .get("x-wp-totalpages")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|last| page < *last)
            .map(|_| page + 1);
        Ok(json!({"posts": posts, "nextPage": next_page}))
    }
}

#[async_trait]
impl Node for WordPress {
    fn descriptor(&self) -> NodeDescriptor {
        NodeDescriptor {
            kind: KIND.into(),
            display_name: "WordPress".into(),
            category: "Integrations".into(),
            description: "Search and retrieve posts from a fixed WordPress site as plain text."
                .into(),
            icon: "newspaper".into(),
            inputs: vec![MAIN.into()],
            outputs: vec![MAIN.into()],
            dynamic_outputs: false,
            trigger: false,
            config_schema: json!({"fields":[
                {"name":"operation","label":"Operation","type":"select","default":"find","runtimeExpression":false,
                 "options":[{"value":"find","label":"Find posts"},{"value":"get","label":"Get post"}]},
                {"name":"siteOrigin","label":"Site origin","type":"string","required":true,"runtimeExpression":false,
                 "placeholder":"https://blog.example.com"},
                {"name":"credential","label":"HTTP credential","type":"credential"},
                {"name":"search","label":"Search","type":"string","expression":true,
                 "showIf":{"field":"operation","values":["find"]}},
                {"name":"page","label":"Page","type":"string","expression":true,"default":"1",
                 "showIf":{"field":"operation","values":["find"]}},
                {"name":"pageSize","label":"Page size (1–25)","type":"number","default":10,"runtimeExpression":false,
                 "showIf":{"field":"operation","values":["find"]}},
                {"name":"postId","label":"Post ID","type":"string","expression":true,"required":true,
                 "showIf":{"field":"operation","values":["get"]}}
            ]}),
            credentials: CREDENTIALS,
        }
    }

    fn check_config(&self, config: &Value) -> Result<(), String> {
        Config::new(config).map(|_| ())
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let config = Config::new(ctx.config).map_err(NodeError::Config)?;
        let credential = if let Some(id) = ctx.config["credential"]
            .as_str()
            .filter(|id| !id.is_empty())
        {
            let id = id
                .parse()
                .map_err(|_| NodeError::Config("select a valid HTTP credential".into()))?;
            let credential = ctx
                .credentials
                .resolve(id)
                .await
                .map_err(|error| NodeError::Execution(error.to_string()))?;
            if !AUTH_TYPES.contains(&credential.kind.as_str()) {
                return Err(NodeError::Config(
                    "select an HTTP Basic or HTTP Bearer credential".into(),
                ));
            }
            Some(credential)
        } else {
            None
        };
        let items = ctx.take_main();
        let scope = ctx.scope();
        let mut out = Vec::with_capacity(items.len());
        let mut errors = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let scope = scope.item(item, &items, index);
            match self.lookup(&config, &scope, credential.as_ref()).await {
                Ok(result) => out.push(result),
                Err(error) => ctx.item_error(&mut errors, index, item, error)?,
            }
        }
        Ok(NodeResult::with_errors(
            PortItems::from([(MAIN.into(), out)]),
            errors,
        ))
    }
}
