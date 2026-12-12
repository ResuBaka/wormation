use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::{StreamExt, stream};
use reqwest::{Body, StatusCode, Url, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use wormation_credentials::{Resolved, oauth::AUTHORIZATION_CODE};
use wormation_db::{PgPool, Uuid};
use wormation_expr::{Scope, render_string};
use wormation_nodes::{
    CredentialField, HttpOptions, MAIN, Node, NodeContext, NodeDescriptor, NodeError, NodeResult,
    PortItems, Registry, binary::BinaryStore,
};

use crate::{PostgresBinaryStore, fixed_http::Client};

#[cfg(test)]
mod tests;

const KIND: &str = "integration.googleDrive";
const ORIGIN: &str = "https://www.googleapis.com";
const UPLOAD_PATH: &str = "/upload/drive/v3/files";
const MAX_FILE_BYTES: i64 = 5_000_000;
const MAX_REPLY_BYTES: usize = 64 * 1024;
const FILE_ID: &str = "{{ $json.binary.id }}";
const CONTENT_TYPE: &str = "application/octet-stream";

fn endpoint(mut origin: Url) -> Url {
    origin.set_path(UPLOAD_PATH);
    origin
        .query_pairs_mut()
        .append_pair("uploadType", "multipart")
        .append_pair("fields", "id,name,mimeType,parents,size,webViewLink")
        .append_pair("supportsAllDrives", "true");
    origin
}

pub(super) fn register(registry: &mut Registry, pool: PgPool, network: &HttpOptions) {
    registry.register(Arc::new(GoogleDrive {
        client: Client::new(network),
        endpoint: endpoint(Url::parse(ORIGIN).expect("fixed Google Drive origin")),
        store: PostgresBinaryStore(pool),
    }));
}

struct GoogleDrive {
    client: Client,
    endpoint: Url,
    store: PostgresBinaryStore,
}

#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Config {
    binary_id: String,
    filename: String,
    media_type: String,
    parent_id: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            binary_id: FILE_ID.into(),
            filename: String::new(),
            media_type: CONTENT_TYPE.into(),
            parent_id: String::new(),
        }
    }
}

impl Config {
    fn parse(config: &Value) -> Result<Self, String> {
        let config: Self = serde_json::from_value(config.clone())
            .map_err(|error| format!("invalid Google Drive configuration: {error}"))?;
        if config.filename.trim().is_empty() {
            return Err("enter the Drive file name".into());
        }
        Ok(config)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveFile {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parents: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    web_view_link: Option<String>,
}

impl GoogleDrive {
    async fn upload(
        &self,
        config: &Config,
        scope: &Scope<'_>,
        credential: &Resolved,
        tenant: Uuid,
    ) -> Result<Value, String> {
        let render = |source| render_string(source, scope).map_err(|error| error.to_string());
        let reference = render(&config.binary_id)?
            .trim()
            .parse()
            .map_err(|_| "invalid binary object ID")?;
        let name = render(&config.filename)?;
        if name.trim().is_empty() || name.len() > 1024 || name.chars().any(char::is_control) {
            return Err("file name must contain 1 to 1024 bytes and no control characters".into());
        }
        let mime = render(&config.media_type)?;
        let media_type: mime::Mime = (if mime.trim().is_empty() {
            CONTENT_TYPE
        } else {
            mime.trim()
        })
        .parse()
        .map_err(|_| "invalid file media type")?;
        if media_type
            .essence_str()
            .starts_with("application/vnd.google-apps.")
        {
            return Err("use the source media type for file uploads".into());
        }
        let parent = render(&config.parent_id)?;
        let parent = parent.trim();
        let mut metadata = json!({"name": name, "mimeType": media_type.essence_str()});
        if !parent.is_empty() {
            if parent.len() > 256
                || !parent
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            {
                return Err("enter a valid Drive parent folder ID".into());
            }
            metadata["parents"] = json!([parent]);
        }
        let (size, file) = self.store.read(tenant, reference).await?;
        if !(0..=MAX_FILE_BYTES).contains(&size) {
            return Err("Google Drive upload is limited to 5 MB (5,000,000 bytes)".into());
        }
        let boundary = format!("wormation-{}", Uuid::new_v4().simple());
        let prefix = format!(
            "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata}\
             \r\n--{boundary}\r\nContent-Type: {media_type}\r\n\r\n"
        );
        let suffix = format!("\r\n--{boundary}--\r\n");
        let length = size as u64 + prefix.len() as u64 + suffix.len() as u64;
        let body = stream::iter([Ok(Bytes::from(prefix))])
            .chain(file)
            .chain(stream::iter([Ok(Bytes::from(suffix))]));
        let request = self
            .client
            .http
            .post(self.endpoint.clone())
            .header(
                header::CONTENT_TYPE,
                format!("multipart/related; boundary={boundary}"),
            )
            .header(header::CONTENT_LENGTH, length)
            .timeout(Duration::from_secs(120))
            .body(Body::wrap_stream(body))
            .build()
            .map_err(|_| "could not build Google Drive upload")?;
        let reply = self
            .client
            .send_json(request, Some(credential), MAX_REPLY_BYTES)
            .await
            .map_err(|error| format!("Google Drive upload: {error}"))?;
        match reply.status {
            StatusCode::UNAUTHORIZED => return Err(
                "Google Drive rejected the OAuth grant (HTTP 401); authorize the credential again"
                    .into(),
            ),
            status @ (StatusCode::FORBIDDEN | StatusCode::NOT_FOUND) if !parent.is_empty() => {
                return Err(format!(
                    "Google Drive returned HTTP {status}; check the parent folder and permissions"
                ));
            }
            status if !status.is_success() => {
                return Err(format!("Google Drive upload returned HTTP {status}"));
            }
            _ => {}
        }
        let result: DriveFile = serde_json::from_value(reply.body)
            .map_err(|_| "Google Drive did not return valid file metadata")?;
        if result.id.is_empty() {
            return Err("Google Drive did not return a file ID".into());
        }
        serde_json::to_value(result)
            .map_err(|_| "could not encode Google Drive file metadata".into())
    }
}

#[async_trait]
impl Node for GoogleDrive {
    fn descriptor(&self) -> NodeDescriptor {
        NodeDescriptor {
            kind: KIND.into(),
            display_name: "Google Drive".into(),
            category: "Integrations".into(),
            description: "Upload a workflow file to Google Drive.".into(),
            icon: "cloud-upload".into(),
            inputs: vec![MAIN.into()],
            outputs: vec![MAIN.into()],
            dynamic_outputs: false,
            trigger: false,
            config_schema: json!({"fields":[
                {"name":"credential","label":"Google OAuth credential","type":"credential","required":true},
                {"name":"binaryId","label":"Binary object ID","type":"string","expression":true,"required":true,"default":FILE_ID},
                {"name":"filename","label":"File name","type":"string","expression":true,"required":true},
                {"name":"mediaType","label":"Media type","type":"string","expression":true,"default":CONTENT_TYPE},
                {"name":"parentId","label":"Parent folder ID","type":"string","expression":true}
            ]}),
            credentials: &[CredentialField {
                field: "credential",
                types: &[AUTHORIZATION_CODE],
                required: true,
            }],
        }
    }

    fn check_config(&self, config: &Value) -> Result<(), String> {
        Config::parse(config).map(|_| ())
    }

    fn allows_automatic_retry(&self) -> bool {
        false
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let cfg = Config::parse(ctx.config).map_err(NodeError::Config)?;
        let tenant = ctx
            .run
            .tenant_id
            .ok_or_else(|| NodeError::Execution("tenant required".into()))?;
        let credential = super::credential(&ctx, AUTHORIZATION_CODE).await?;
        let items = ctx.take_main();
        let base = ctx.scope();
        let mut out = Vec::with_capacity(items.len());
        let mut errors = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let scope = base.item(item, &items, index);
            match self.upload(&cfg, &scope, &credential, tenant).await {
                Ok(file) => out.push(file),
                Err(error) => {
                    ctx.item_error(&mut errors, index, item, credential.secrets.redact(&error))?
                }
            }
        }
        Ok(NodeResult::with_errors(
            PortItems::from([(MAIN.into(), out)]),
            errors,
        ))
    }
}
