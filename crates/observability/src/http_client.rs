//! One span per logical send, ending when the response headers arrive.
use prometheus::{HistogramVec, register_histogram_vec};
use reqwest::{Client, Request, RequestBuilder, Response};
use std::{sync::LazyLock, time::Instant};
use tracing::{Instrument, Span, field};

static DESTINATIONS: LazyLock<Vec<String>> = LazyLock::new(|| {
    std::env::var("WORMATION_TRACE_ORIGINS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
});
static DURATION: LazyLock<HistogramVec> = LazyLock::new(|| {
    register_histogram_vec!(
        "wormation_http_client_duration_seconds",
        "Outbound sends to response headers, including failed sends",
        &["method", "outcome"]
    )
    .unwrap()
});

fn inject(request: &mut Request, origins: &[String]) {
    if origins.is_empty()
        || !matches!(request.url().scheme(), "http" | "https")
        || !origins.contains(&request.url().origin().ascii_serialization())
    {
        return;
    }
    if let Some(value) = crate::trace_parent().and_then(|v| v.parse().ok()) {
        let headers = request.headers_mut();
        headers.remove("baggage");
        headers.remove("tracestate");
        headers.insert("traceparent", value);
    }
}

struct Measurement {
    span: Span,
    start: Instant,
    method: &'static str,
    outcome: &'static str,
}

impl Drop for Measurement {
    fn drop(&mut self) {
        DURATION
            .with_label_values(&[self.method, self.outcome])
            .observe(self.start.elapsed().as_secs_f64());
        if !matches!(self.outcome, "2xx" | "3xx" | "1xx") {
            self.span.record("otel.status_code", "ERROR");
            if !matches!(self.outcome, "4xx" | "5xx") {
                self.span.record("error.type", self.outcome);
            }
        }
    }
}

pub async fn send(builder: RequestBuilder) -> reqwest::Result<Response> {
    let (client, request) = builder.build_split();
    execute(&client, request?, false).await
}

/// Pass true only for clients with automatic redirects disabled.
pub async fn execute(
    client: &Client,
    request: Request,
    no_redirects: bool,
) -> reqwest::Result<Response> {
    execute_with_origins(
        client,
        request,
        if no_redirects { &DESTINATIONS } else { &[] },
    )
    .await
}

async fn execute_with_origins(
    client: &Client,
    mut request: Request,
    origins: &[String],
) -> reqwest::Result<Response> {
    let method = [
        "GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS", "CONNECT", "TRACE",
    ]
    .into_iter()
    .find(|m| request.method().as_str() == *m)
    .unwrap_or("_OTHER");
    let span = tracing::info_span!(target: "wormation", "http.client",
        otel.kind = "client", otel.name = method, http.request.method = method,
        http.response.status_code = field::Empty, error.type = field::Empty,
        otel.status_code = field::Empty);
    let mut measurement = Measurement {
        span: span.clone(),
        start: Instant::now(),
        method,
        outcome: "cancelled",
    };
    async {
        inject(&mut request, origins);
        let response = client.execute(request).await;
        measurement.outcome = match &response {
            Err(error) if error.is_timeout() => "timeout",
            Err(_) => "transport_error",
            Ok(response) => {
                let status = response.status().as_u16();
                measurement
                    .span
                    .record("http.response.status_code", i64::from(status));
                if status >= 400 {
                    measurement.span.record(
                        "error.type",
                        match status {
                            401 => "authentication_error",
                            403 => "authorization_error",
                            404 => "not_found",
                            408 | 504 => "timeout",
                            429 => "rate_limited",
                            400 | 422 => "validation_error",
                            400..500 => "client_error",
                            _ => "server_error",
                        },
                    );
                }
                match status / 100 {
                    1 => "1xx",
                    2 => "2xx",
                    3 => "3xx",
                    4 => "4xx",
                    _ => "5xx",
                }
            }
        };
        response
    }
    .instrument(span)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentelemetry::trace::{SpanKind, Status};
    use opentelemetry_sdk::{
        error::OTelSdkResult,
        trace::{SdkTracerProvider, SpanData, SpanExporter},
    };
    use std::sync::{Arc, Mutex};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[derive(Debug, Clone, Default)]
    struct Capture(Arc<Mutex<Vec<SpanData>>>);

    impl SpanExporter for Capture {
        async fn export(&self, batch: Vec<SpanData>) -> OTelSdkResult {
            self.0.lock().unwrap().extend(batch);
            Ok(())
        }
    }

    #[tokio::test]
    async fn client_parent_propagation_failure_and_redaction() {
        let capture = Capture::default();
        let provider = SdkTracerProvider::builder()
            .with_simple_exporter(capture.clone())
            .build();
        let subscriber = crate::subscriber(Some(&provider), "test");
        let _guard = tracing::subscriber::set_default(subscriber);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut data = vec![];
            while !data.ends_with(b"\r\n\r\n") {
                assert_ne!(socket.read_buf(&mut data).await.unwrap(), 0);
            }
            socket
                .write_all(b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
            String::from_utf8(data).unwrap()
        });
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let mut request = client
            .get(format!("{origin}/secret?email=secret"))
            .header("authorization", "secret")
            .build()
            .unwrap();
        // A log-only enabled! probe must not filter out the following span.
        let _ = tracing::enabled!(target: "sqlx::query", tracing::Level::WARN);
        let parent = tracing::info_span!(target: "wormation", "execute");
        parent.in_scope(|| inject(&mut request, &["https://other.invalid".into()]));
        assert!(!request.headers().contains_key("traceparent"));
        request
            .headers_mut()
            .insert("traceparent", "forged".parse().unwrap());
        request
            .headers_mut()
            .insert("baggage", "secret".parse().unwrap());
        let response = execute_with_origins(&client, request, &[origin])
            .instrument(parent)
            .await
            .unwrap();
        assert_eq!(response.status(), 429);
        let wire = server.await.unwrap();
        let spans = capture.0.lock().unwrap();
        let child = spans
            .iter()
            .find(|s| s.span_kind == SpanKind::Client)
            .unwrap();
        let parent = spans.iter().find(|s| s.name == "execute").unwrap();
        assert_eq!(child.parent_span_id, parent.span_context.span_id());
        assert!(matches!(child.status, Status::Error { .. }));
        assert!(
            child
                .attributes
                .iter()
                .any(|a| a.key.as_str() == "error.type" && a.value.as_str() == "rate_limited")
        );
        assert!(wire.contains(&format!(
            "traceparent: 00-{}-{}-01",
            parent.span_context.trace_id(),
            child.span_context.span_id()
        )));
        assert!(!wire.contains("forged") && !wire.contains("baggage"));
        assert!(!format!("{spans:?}").contains("secret"));
    }

    #[tokio::test]
    async fn timeouts_and_dropped_sends_close_with_distinct_outcomes() {
        let capture = Capture::default();
        let provider = SdkTracerProvider::builder()
            .with_simple_exporter(capture.clone())
            .build();
        let _guard = tracing::subscriber::set_default(crate::subscriber(Some(&provider), "test"));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let client = Client::builder().no_proxy().build().unwrap();
        let timeout = std::time::Duration::from_millis(50);
        // The socket accepts connections but never returns response headers.
        assert!(
            send(client.get(&url).timeout(timeout))
                .await
                .unwrap_err()
                .is_timeout()
        );
        assert!(
            tokio::time::timeout(timeout, send(client.get(&url)))
                .await
                .is_err()
        );
        let spans = capture.0.lock().unwrap();
        let errors = spans
            .iter()
            .flat_map(|s| &s.attributes)
            .filter(|a| a.key.as_str() == "error.type")
            .map(|a| a.value.as_str())
            .collect::<Vec<_>>();
        assert_eq!(errors, ["timeout", "cancelled"]);
    }

    #[test]
    fn no_trace_header_without_a_provider() {
        let _guard = tracing::subscriber::set_default(crate::subscriber(None, "test"));
        let mut request = Client::new().get("https://example.test/").build().unwrap();
        tracing::info_span!(target:"wormation","execute").in_scope(|| {
            inject(&mut request, &["https://example.test".into()]);
        });
        assert!(!request.headers().contains_key("traceparent"));
    }
}
