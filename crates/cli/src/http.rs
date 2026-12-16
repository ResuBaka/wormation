use std::{
    future::Future,
    pin::Pin,
    str::FromStr,
    task::{Context, Poll},
    time::Duration,
};

use bytes::{Bytes, BytesMut};
use http::{Request, Response, StatusCode, Version, header};
use http_body_util::{BodyExt, Full, Limited};
use tokio::time::{Instant, timeout_at};
use tonic::{Code, Status, body::Body};
use tonic_web::{GrpcWebCall, GrpcWebClientService};
use tower_service::Service;
use url::{Host, Url};

use crate::Failure;

const RPC_BYTES: usize = 4 * 1024 * 1024;
const PROBE_BYTES: usize = 1024;

#[derive(Clone, Debug)]
pub struct Origin(Url);

impl FromStr for Origin {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let invalid = "provide an HTTP(S) origin without a path, userinfo, query, or fragment";
        let (_, authority) = value.split_once("://").ok_or(invalid)?;
        let authority = authority.strip_suffix('/').unwrap_or(authority);
        if authority.contains(['/', '\\', '@', '?', '#'])
            || value.contains(|ch: char| ch.is_whitespace() || ch.is_control())
        {
            return Err(invalid);
        }
        let url = Url::parse(value).map_err(|_| invalid)?;
        let host = url.host().ok_or(invalid)?;
        let loopback = match host {
            Host::Ipv4(ip) => ip.is_loopback(),
            Host::Ipv6(ip) => ip.is_loopback(),
            Host::Domain(domain) => domain == "localhost",
        };
        match url.scheme() {
            "https" => Ok(Self(url)),
            "http" if loopback => Ok(Self(url)),
            "http" => Err("plain HTTP is allowed only on loopback; use an HTTPS origin"),
            _ => Err(invalid),
        }
    }
}

impl Origin {
    fn endpoint(&self, path: &str) -> Url {
        // Paths originate from generated unary Tonic requests or fixed CLI probe paths.
        let mut url = self.0.clone();
        url.set_path(path);
        url
    }

    pub fn invitation(&self, token: &str) -> String {
        let mut url = self.endpoint("/invite");
        url.set_fragment(Some(token));
        url.into()
    }
}

#[derive(Clone)]
pub struct Http {
    client: reqwest::Client,
    origin: Origin,
    deadline: Instant,
}

impl Http {
    pub fn new(origin: Origin, timeout: Duration) -> Result<Self, Failure> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .http1_only()
            .build()
            .map_err(|_| Failure::Input("could not initialize HTTPS transport"))?;
        Ok(Self {
            client,
            origin,
            deadline: Instant::now() + timeout,
        })
    }

    pub fn cleanup(&self) -> Self {
        Self {
            deadline: Instant::now() + Duration::from_secs(2),
            ..self.clone()
        }
    }

    pub fn grpc(&self) -> GrpcWebClientService<Self> {
        GrpcWebClientService::new(self.clone())
    }

    pub async fn probe(&self, origin: &Origin, path: &str, body: &[u8]) -> Result<(), Status> {
        let request = self.client.get(origin.endpoint(path));
        let (headers, actual) = self.send(request, PROBE_BYTES, false).await?;
        if actual.as_ref() != body
            || path == "/healthz"
                && !content_type(&headers).is_some_and(|value| value == "text/plain")
        {
            return Err(Status::data_loss("unexpected HTTP probe response"));
        }
        Ok(())
    }

    pub async fn verify_invite_page(&self) -> Result<(), Failure> {
        let request = self.client.get(self.origin.endpoint("/invite"));
        let (headers, body) = self.send(request, RPC_BYTES, false).await?;
        if content_type(&headers) != Some("text/html")
            || !std::str::from_utf8(&body).is_ok_and(|html| html.contains("id=\"app\""))
        {
            return Err(Failure::Request(
                "invitation requires --url to point to a reachable Admin UI",
            ));
        }
        Ok(())
    }

    async fn send(
        &self,
        request: reqwest::RequestBuilder,
        budget: usize,
        grpc: bool,
    ) -> Result<(http::HeaderMap, Bytes), Status> {
        timeout_at(self.deadline, async {
            let mut response = request.send().await.map_err(|error| {
                if error.is_timeout() {
                    Status::deadline_exceeded("network deadline exceeded")
                } else if error.is_connect() {
                    Status::unavailable("endpoint unavailable or TLS verification failed")
                } else {
                    Status::data_loss("invalid HTTP response")
                }
            })?;
            match response.status() {
                StatusCode::OK => {}
                StatusCode::GATEWAY_TIMEOUT => {
                    return Err(Status::deadline_exceeded("gateway timed out"));
                }
                StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE => {
                    return Err(Status::unavailable("endpoint unavailable"));
                }
                _ => {
                    return Err(Status::data_loss(
                        "unexpected HTTP status; check the origin and proxy",
                    ));
                }
            }
            let headers = response.headers().clone();
            if grpc
                && !matches!(
                    content_type(&headers),
                    Some("application/grpc-web" | "application/grpc-web+proto")
                )
            {
                return Err(Status::data_loss("expected a binary gRPC-Web response"));
            }
            if response
                .content_length()
                .is_some_and(|len| len > budget as u64)
            {
                return Err(Status::resource_exhausted(
                    "response exceeds the size limit",
                ));
            }
            let mut body = BytesMut::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| Status::data_loss("incomplete HTTP response"))?
            {
                if chunk.len() > budget - body.len() {
                    return Err(Status::resource_exhausted(
                        "response exceeds the size limit",
                    ));
                }
                body.extend_from_slice(&chunk);
            }
            Ok((headers, body.freeze()))
        })
        .await
        .map_err(|_| Status::deadline_exceeded("network deadline exceeded"))?
    }
}

fn content_type(headers: &http::HeaderMap) -> Option<&str> {
    headers
        .get(header::CONTENT_TYPE)?
        .to_str()
        .ok()?
        .split(';')
        .next()
}

impl Service<Request<GrpcWebCall<Body>>> for Http {
    type Response = Response<Full<Bytes>>;
    type Error = Status;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Status>> + Send>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Status>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: Request<GrpcWebCall<Body>>) -> Self::Future {
        let http = self.clone();
        Box::pin(async move {
            let (parts, body) = request.into_parts();
            let body = Limited::new(body, RPC_BYTES)
                .collect()
                .await
                .map_err(|_| Status::resource_exhausted("request exceeds the size limit"))?
                .to_bytes();
            let request = http
                .client
                .request(parts.method, http.origin.endpoint(parts.uri.path()))
                .version(Version::HTTP_11)
                .headers(parts.headers)
                .header("x-grpc-web", "1")
                .header("x-wormation-client", "wormationctl")
                .body(body);
            let (headers, body) = http.send(request, RPC_BYTES, true).await?;
            let mut response = Response::new(Full::new(body));
            *response.headers_mut() = headers;
            Ok(response)
        })
    }
}

pub fn status_message(code: Code) -> &'static str {
    match code {
        Code::Unauthenticated => "authentication failed",
        Code::PermissionDenied => "permission denied",
        Code::DeadlineExceeded => "network deadline exceeded",
        Code::Unavailable => {
            "endpoint unavailable; check the address, service, and TLS configuration"
        }
        Code::NotFound => "resource is unavailable",
        Code::AlreadyExists => "the requested name or slug already exists",
        Code::FailedPrecondition => "the server rejected a precondition for this operation",
        Code::InvalidArgument => "the server rejected the request arguments",
        Code::ResourceExhausted => "a response size, resource, or rate limit was exceeded",
        Code::DataLoss | Code::Unknown | Code::Unimplemented => {
            "unexpected gRPC-Web response; check the origin and proxy"
        }
        _ => "request failed",
    }
}
