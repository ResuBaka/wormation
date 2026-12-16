use reqwest::{
    Request, StatusCode, Url,
    header::{ACCEPT, HeaderMap, HeaderValue},
};
use serde_json::Value;
use wormation_credentials::Resolved;
use wormation_nodes::{HttpOptions, apply_http_credential, redact_http_json};

pub(super) fn fixed_url(value: &str) -> Result<Url, String> {
    let url = Url::parse(value.trim()).map_err(|_| "enter a fixed HTTP(S) URL")?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || value.contains("{{")
    {
        return Err("use a literal HTTP(S) URL without credentials, query, or fragment".into());
    }
    Ok(url)
}

pub(super) struct Client {
    policy: HttpOptions,
    pub http: reqwest::Client,
}

pub(super) struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Value,
}

impl Client {
    pub(super) fn new(policy: &HttpOptions) -> Self {
        Self {
            http: policy.authenticated_client(),
            policy: policy.clone(),
        }
    }

    pub(super) async fn send_json(
        &self,
        request: Request,
        credential: Option<&Resolved>,
        max_bytes: usize,
    ) -> Result<Reply, String> {
        self.send(request, credential, Some(max_bytes), false).await
    }

    pub(super) async fn send_json_with_errors(
        &self,
        request: Request,
        credential: &Resolved,
        max_bytes: usize,
    ) -> Result<Reply, String> {
        self.send(request, Some(credential), Some(max_bytes), true)
            .await
    }

    pub(super) async fn send_acknowledgement(
        &self,
        request: Request,
        credential: &Resolved,
    ) -> Result<StatusCode, String> {
        Ok(self
            .send(request, Some(credential), None, false)
            .await?
            .status)
    }

    async fn send(
        &self,
        mut request: Request,
        credential: Option<&Resolved>,
        max_bytes: Option<usize>,
        include_errors: bool,
    ) -> Result<Reply, String> {
        if !self.policy.allows(request.url()) {
            return Err("destination is blocked by the HTTP network policy".into());
        }
        request
            .headers_mut()
            .insert(ACCEPT, HeaderValue::from_static("application/json"));
        let encoded = credential
            .map(|auth| apply_http_credential(&mut request, auth))
            .transpose()?;
        let mut response = wormation_observability::http_client::execute(&self.http, request, true)
            .await
            .map_err(transport_error)?;
        let status = response.status();
        let headers = response.headers().clone();
        let Some(max_bytes) = max_bytes.filter(|_| status.is_success() || include_errors) else {
            return Ok(Reply {
                status,
                headers,
                body: Value::Null,
            });
        };
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
            if chunk.len() > max_bytes - bytes.len() {
                return Err(format!("response exceeds {max_bytes} bytes"));
            }
            bytes.extend_from_slice(&chunk);
        }
        let mut body = match serde_json::from_slice(&bytes) {
            Ok(body) => body,
            Err(_)
                if !status.is_success()
                    || (include_errors && status == StatusCode::NO_CONTENT && bytes.is_empty()) =>
            {
                Value::Null
            }
            Err(_) => return Err("response is not valid JSON".into()),
        };
        if let Some(auth) = credential {
            let extra = encoded.as_deref().map_or("", String::as_str);
            body = redact_http_json(&auth.secrets.redactor(&[extra]), body);
        }
        Ok(Reply {
            status,
            headers,
            body,
        })
    }
}

fn transport_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "request timed out".into()
    } else {
        "HTTP request failed; check the configured URL and connection".into()
    }
}
