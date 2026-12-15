use std::collections::HashSet;

use futures_util::TryStreamExt;
use object_store::{
    aws::AwsAuthorizer,
    client::{HttpRequest, HttpResponse},
    path::Path,
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use reqwest::{Method, StatusCode, Url, header::HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Bucket;

const KEY_ENCODING: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~')
    .remove(b'/');
const MAX_TOKEN_BYTES: usize = 8 * 1024;
const MAX_PAGE_BYTES: usize = 4 * 1024 * 1024;

pub(super) struct Options<'a> {
    pub prefix: &'a str,
    pub token: &'a str,
    delimiter: &'a str,
    max_pages: usize,
    page_size: u64,
}

impl<'a> Options<'a> {
    pub(super) fn new(config: &'a Value) -> Result<Self, String> {
        let bound = |field: &str, default, limit| match config.get(field) {
            None => Ok(default),
            Some(value) => value
                .as_u64()
                .filter(|value| (1..=limit).contains(value))
                .ok_or_else(|| format!("{field} must be an integer from 1 to {limit}")),
        };
        Ok(Self {
            prefix: config["prefix"].as_str().unwrap_or_default(),
            token: config["continuationToken"].as_str().unwrap_or_default(),
            delimiter: config["delimiter"].as_str().unwrap_or_default(),
            max_pages: bound("maxPages", 1, 10)? as usize,
            page_size: bound("pageSize", 100, 1000)?,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page {
    #[serde(rename = "Contents", default)]
    objects: Vec<ListedObject>,
    #[serde(rename = "CommonPrefixes", default)]
    prefixes: Vec<CommonPrefix>,
    encoding_type: Option<String>,
    is_truncated: bool,
    next_continuation_token: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all(deserialize = "PascalCase", serialize = "camelCase"))]
struct ListedObject {
    key: String,
    size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_modified: Option<String>,
    #[serde(rename(deserialize = "ETag"), skip_serializing_if = "Option::is_none")]
    etag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    storage_class: Option<String>,
}

#[derive(Deserialize)]
struct CommonPrefix {
    #[serde(rename = "Prefix")]
    prefix: String,
}

impl Bucket {
    #[tracing::instrument(target = "wormation", name = "s3.request", skip_all,
        fields(otel.kind = "client", http.request.method = %method, http.response.status_code = tracing::field::Empty))]
    async fn request(&self, method: Method, url: Url) -> Result<HttpResponse, String> {
        let credentials = self
            .store
            .credentials()
            .get_credential()
            .await
            .map_err(|_| "could not load S3 signing credentials")?;
        // The SigV4 signer expects credential fields to fit in HTTP headers.
        if HeaderValue::from_str(&credentials.key_id).is_err()
            || HeaderValue::from_str(&self.region).is_err()
            || credentials
                .token
                .as_deref()
                .is_some_and(|token| HeaderValue::from_str(token).is_err())
        {
            return Err("invalid S3 signing credentials or region".into());
        }
        let mut request = HttpRequest::new(Vec::new().into());
        *request.method_mut() = method.clone();
        *request.uri_mut() = url.as_str().parse().map_err(|_| "invalid S3 request URI")?;
        if method == Method::PUT {
            let headers = request.headers_mut();
            headers.insert("content-length", HeaderValue::from_static("0"));
            headers.insert("if-none-match", HeaderValue::from_static("*"));
        }
        AwsAuthorizer::new(&credentials, "s3", &self.region)
            .try_authorize(&mut request, None)
            .map_err(|_| "could not sign S3 request")?;
        let response = self
            .http
            .execute(request)
            .await
            .map_err(|_| "S3 request failed or timed out")?;
        tracing::Span::current().record(
            "http.response.status_code",
            i64::from(response.status().as_u16()),
        );
        match response.status() {
            status if status.is_success() => Ok(response),
            StatusCode::PRECONDITION_FAILED if method == Method::PUT => {
                Err("an S3 object already exists at the folder marker key".into())
            }
            StatusCode::FORBIDDEN => Err("S3 access denied (HTTP 403)".into()),
            status => Err(format!("S3 returned HTTP {}", status.as_u16())),
        }
    }

    pub(super) async fn list(
        &self,
        options: &Options<'_>,
        prefix: &str,
        token: String,
    ) -> Result<Value, String> {
        if prefix.len() > 1024 || options.delimiter.len() > 1024 {
            return Err("S3 prefix and delimiter must be at most 1024 bytes each".into());
        }
        if token.len() > MAX_TOKEN_BYTES {
            return Err("S3 continuation token is too large".into());
        }
        tokio::time::timeout(
            super::super::TIMEOUT,
            self.list_pages(options, prefix, token),
        )
        .await
        .map_err(|_| "S3 listing timed out")?
    }

    async fn list_pages(
        &self,
        options: &Options<'_>,
        prefix: &str,
        mut token: String,
    ) -> Result<Value, String> {
        let mut objects = Vec::new();
        let mut prefixes = Vec::new();
        let mut seen_tokens = HashSet::new();
        for _ in 0..options.max_pages {
            let mut url = self.url.clone();
            {
                let mut query = url.query_pairs_mut();
                query
                    .append_pair("list-type", "2")
                    .append_pair("encoding-type", "url")
                    .append_pair("max-keys", &options.page_size.to_string());
                if !prefix.is_empty() {
                    query.append_pair("prefix", prefix);
                }
                if !options.delimiter.is_empty() {
                    query.append_pair("delimiter", options.delimiter);
                }
                if !token.is_empty() {
                    query.append_pair("continuation-token", &token);
                }
            }
            seen_tokens.insert(token);
            let response = self.request(Method::GET, url).await?;
            let mut body = response.into_body().bytes_stream();
            let mut bytes = Vec::new();
            while let Some(chunk) = body
                .try_next()
                .await
                .map_err(|_| "could not read S3 listing response")?
            {
                if bytes.len() + chunk.len() > MAX_PAGE_BYTES {
                    return Err("S3 listing page exceeds 4 MiB".into());
                }
                bytes.extend_from_slice(&chunk);
            }
            let page: Page = quick_xml::de::from_reader(bytes.as_slice())
                .map_err(|_| "invalid S3 listing XML")?;
            if page.objects.len() + page.prefixes.len() > options.page_size as usize {
                return Err("S3 returned more entries than the requested page size".into());
            }
            let decode_key = |key: &mut String| -> Result<(), String> {
                if page.encoding_type.as_deref() == Some("url") {
                    *key = percent_decode_str(key)
                        .decode_utf8()
                        .map_err(|_| "invalid UTF-8 S3 key in listing")?
                        .into_owned();
                }
                Ok(())
            };
            for mut object in page.objects {
                decode_key(&mut object.key)?;
                objects.push(object);
            }
            for mut entry in page.prefixes {
                decode_key(&mut entry.prefix)?;
                prefixes.push(entry.prefix);
            }
            if !page.is_truncated {
                return Ok(
                    json!({"objects": objects, "commonPrefixes": prefixes, "nextContinuationToken": null}),
                );
            }
            token = page
                .next_continuation_token
                .filter(|token| !token.is_empty() && token.len() <= MAX_TOKEN_BYTES)
                .ok_or("S3 returned a truncated listing without a valid continuation token")?;
            if seen_tokens.contains(&token) {
                return Err("S3 returned a repeated continuation token".into());
            }
        }
        Ok(json!({"objects": objects, "commonPrefixes": prefixes, "nextContinuationToken": token}))
    }

    pub(super) async fn create_folder(&self, key: &str) -> Result<Value, String> {
        let name = key.strip_suffix('/').unwrap_or(key);
        let path = Path::parse(name).map_err(|_| "invalid S3 folder key")?;
        if path.is_root() || path.as_ref() != name || name.len() >= 1024 {
            return Err(
                "S3 folder key must be relative and at most 1024 bytes with its slash".into(),
            );
        }
        let key = format!("{name}/");
        // object_store's Path strips trailing slashes, so sign the exact marker URI.
        let mut url = self.url.clone();
        let suffix = utf8_percent_encode(&key, KEY_ENCODING);
        url.set_path(&format!("{}/{suffix}", url.path()));
        self.request(Method::PUT, url).await?;
        Ok(json!({"key": key, "size": 0}))
    }
}
