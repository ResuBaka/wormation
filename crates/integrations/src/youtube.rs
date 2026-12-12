use std::{collections::BTreeSet, sync::Arc};

use async_trait::async_trait;
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use wormation_credentials::Resolved;
use wormation_expr::{Scope, render_string, value_size};
use wormation_nodes::{
    CredentialField, HttpOptions, MAIN, Node, NodeContext, NodeDescriptor, NodeError, NodeResult,
    PortItems, Registry,
};

use crate::{
    TIMEOUT,
    fixed_http::{Client, Reply},
};

#[cfg(test)]
mod tests;

const KIND: &str = "integration.youtube";
const ENDPOINT: &str = "https://youtube.googleapis.com/youtube/v3/videos";
const READ_SCOPE: &str = "https://www.googleapis.com/auth/youtube.readonly";
const MAX_REPLY: usize = 512 * 1024;
const MAX_OUTPUT: usize = 2 * 1024 * 1024;
const MAX_PAGES: usize = 10;
const MAX_PAGE_SIZE: usize = 50;
const CURSOR_ERROR: &str = "YouTube returned an invalid or repeated page token";

pub(super) fn register(registry: &mut Registry, network: &HttpOptions) {
    registry.register(Arc::new(YouTube {
        client: Client::new(network),
        endpoint: Url::parse(ENDPOINT).expect("fixed YouTube API endpoint"),
    }));
}

struct YouTube {
    client: Client,
    endpoint: Url,
}

#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Config {
    page_size: usize,
    max_pages: usize,
    page_token: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            page_size: MAX_PAGE_SIZE,
            max_pages: 1,
            page_token: String::new(),
        }
    }
}

impl Config {
    fn parse(config: &Value) -> Result<Self, String> {
        if !matches!(config["operation"].as_str(), None | Some("listLiked")) {
            return Err("select List Liked Videos".into());
        }
        let config =
            Self::deserialize(config).map_err(|_| "invalid YouTube pagination configuration")?;
        if !(1..=MAX_PAGE_SIZE).contains(&config.page_size) {
            return Err("page size must be between 1 and 50".into());
        }
        if !(1..=MAX_PAGES).contains(&config.max_pages) {
            return Err("maximum pages must be between 1 and 10".into());
        }
        Ok(config)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    #[serde(default)]
    items: Vec<Video>,
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Video {
    id: String,
    snippet: Option<Snippet>,
    content_details: Option<ContentDetails>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Snippet {
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    channel_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    channel_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    published_at: Option<String>,
}

#[derive(Deserialize)]
struct ContentDetails {
    duration: Option<String>,
}

#[derive(Serialize)]
struct VideoItem {
    id: String,
    #[serde(flatten)]
    metadata: Snippet,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration: Option<String>,
}

fn video(data: Video) -> Result<Value, String> {
    if data.id.is_empty()
        || data.id.len() > 64
        || !data
            .id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err("YouTube returned an invalid video ID".into());
    }
    Ok(json!(VideoItem {
        id: data.id,
        metadata: data.snippet.unwrap_or_default(),
        duration: data.content_details.and_then(|details| details.duration),
    }))
}

fn page_response(reply: Reply) -> Result<Page, String> {
    if reply.status.is_success() {
        return serde_json::from_value(reply.body).map_err(|_| "invalid YouTube video page".into());
    }
    let quota = reply.body["error"]["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|entry| {
            matches!(
                entry["reason"].as_str(),
                Some(
                    "quotaExceeded"
                        | "dailyLimitExceeded"
                        | "rateLimitExceeded"
                        | "userRateLimitExceeded"
                )
            )
        });
    match reply.status {
        StatusCode::TOO_MANY_REQUESTS => Err("YouTube rate limit reached (HTTP 429); wait before retrying".into()),
        StatusCode::FORBIDDEN if quota => Err("YouTube quota or rate limit reached (HTTP 403); check your Google Cloud project's quota before retrying".into()),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN =>
            Err(format!("YouTube rejected the OAuth grant (HTTP {}); check the read-only scope and authorize again", reply.status.as_u16())),
        _ => Err(format!("YouTube returned HTTP {}", reply.status)),
    }
}

fn valid_token(token: &str) -> bool {
    token.len() <= 2048 && token.bytes().all(|byte| byte.is_ascii_graphic())
}

impl YouTube {
    async fn liked(
        &self,
        config: &Config,
        scope: &Scope<'_>,
        credential: &Resolved,
    ) -> Result<Value, String> {
        let mut token =
            render_string(&config.page_token, scope).map_err(|error| error.to_string())?;
        if !valid_token(&token) {
            return Err("invalid YouTube starting page token".into());
        }
        let mut base = self.endpoint.clone();
        base.query_pairs_mut().extend_pairs([
            ("myRating", "like"),
            ("part", "snippet,contentDetails"),
            ("maxResults", &config.page_size.to_string()),
            ("fields", "nextPageToken,items(id,snippet(title,description,channelId,channelTitle,publishedAt),contentDetails(duration))"),
        ]);
        let mut seen = BTreeSet::new();
        let mut videos = Vec::new();
        let mut remaining = MAX_OUTPUT;
        for _ in 0..config.max_pages {
            let mut url = base.clone();
            if !token.is_empty() {
                url.query_pairs_mut().append_pair("pageToken", &token);
                seen.insert(token);
            }
            let request = self
                .client
                .http
                .get(url)
                .timeout(TIMEOUT)
                .build()
                .map_err(|_| "invalid YouTube request")?;
            let reply = self
                .client
                .send_json_with_errors(request, credential, MAX_REPLY)
                .await?;
            let page = page_response(reply)?;
            if page.items.len() > config.page_size {
                return Err("YouTube exceeded the requested page size".into());
            }
            for entry in page.items {
                let entry = video(entry)?;
                let size = value_size(&entry).map_err(|_| "YouTube video metadata is too large")?;
                remaining = remaining
                    .checked_sub(size)
                    .ok_or("YouTube data exceeded the output byte limit")?;
                videos.push(entry);
            }
            token = page.next_page_token.unwrap_or_default();
            if token.is_empty() {
                break;
            }
            if !valid_token(&token) || seen.contains(&token) {
                return Err(CURSOR_ERROR.into());
            }
        }
        Ok(json!({"videos":videos, "nextPageToken":(!token.is_empty()).then_some(token)}))
    }
}

#[async_trait]
impl Node for YouTube {
    fn descriptor(&self) -> NodeDescriptor {
        NodeDescriptor {
            kind: KIND.into(),
            display_name: "YouTube".into(),
            description: "List videos liked by the authorized YouTube user.".into(),
            category: "Integrations".into(),
            icon: "video".into(),
            inputs: vec![MAIN.into()],
            outputs: vec![MAIN.into()],
            dynamic_outputs: false,
            trigger: false,
            credentials: &[CredentialField {
                field: "credential",
                types: &["oauth2AuthorizationCode"],
                required: true,
            }],
            config_schema: json!({"fields":[
                {"name":"operation","label":"Operation","type":"select","default":"listLiked","options":[{"value":"listLiked","label":"List Liked Videos"}]},
                {"name":"credential","label":"YouTube read-only OAuth credential","type":"credential","required":true},
                {"name":"pageSize","label":"Page size","type":"number","default":MAX_PAGE_SIZE,"min":1,"max":MAX_PAGE_SIZE},
                {"name":"maxPages","label":"Maximum pages","type":"number","default":1,"min":1,"max":MAX_PAGES},
                {"name":"pageToken","label":"Starting page token","type":"string","expression":true}
            ]}),
        }
    }

    fn check_config(&self, config: &Value) -> Result<(), String> {
        Config::parse(config).map(drop)
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let config = Config::parse(ctx.config).map_err(NodeError::Config)?;
        let credential = crate::credential(&ctx, "oauth2AuthorizationCode").await?;
        if !credential
            .public
            .get("scope")
            .is_some_and(|scope| scope.trim() == READ_SCOPE)
        {
            return Err(NodeError::Config(format!(
                "configure the OAuth credential with only {READ_SCOPE}"
            )));
        }
        let items = ctx.take_main();
        let scope = ctx.scope();
        let mut output = Vec::with_capacity(items.len());
        let mut errors = Vec::new();
        let mut sources = ctx.output_sources();
        for (index, item) in items.iter().enumerate() {
            match self
                .liked(&config, &scope.item(item, &items, index), &credential)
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
