use crate::credential_resolver::{Resolver, Services};
use std::{sync::Arc, time::Duration};
use wormation_credentials::{Address, CredentialResolver, OpenKey};
use wormation_db::{PgPool, credentials, graphql};
use wormation_nodes::{HttpOptions, apply_http_credential, redact_http_json};

pub async fn run(
    pool: PgPool,
    key: Option<Arc<OpenKey>>,
    services: Arc<Services>,
    network: HttpOptions,
) {
    let client = network.authenticated_client();
    loop {
        match graphql::claim(&pool).await {
            Ok(Some(job)) => {
                let resolver = Resolver {
                    pool: &pool,
                    tenant: job.tenant_id,
                    key: key.as_deref(),
                    services: &services,
                };
                let result = tokio::time::timeout(
                    Duration::from_secs(20),
                    introspect(&job, &resolver, &network, &client),
                )
                .await
                .unwrap_or_else(|_| Err("Schema request timed out".into()));
                if let Err(err) = graphql::finish(&pool, &job, result).await {
                    tracing::warn!(%err, "could not record GraphQL schema");
                }
                continue;
            }
            Err(err) => tracing::warn!(%err, "could not claim GraphQL job"),
            Ok(None) => {}
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn introspect(
    job: &graphql::Job,
    resolver: &Resolver<'_>,
    network: &HttpOptions,
    client: &reqwest::Client,
) -> Result<String, String> {
    let mut request = client
        .post(&job.endpoint)
        .json(&serde_json::json!({"query":include_str!("introspection.graphql")}))
        .build()
        .map_err(|_| "Invalid endpoint")?;
    if !network.allows(request.url()) {
        return Err("Endpoint blocked by network policy".into());
    }
    let auth = if let Some(credential) = job.credential_id {
        credentials::get(
            resolver.pool,
            Address {
                tenant: job.tenant_id,
                credential,
            },
        )
        .await
        .map_err(|_| "Cannot load credential")?
        .filter(|c| {
            Some(c.updated_at) == job.credential_version
                && wormation_nodes::HTTP_CREDENTIALS.contains(&c.kind.as_str())
        })
        .ok_or("Credential changed; reload schema")?;
        let resolved = resolver
            .resolve(credential)
            .await
            .map_err(|_| "Cannot resolve HTTP credential")?;
        let encoded = apply_http_credential(&mut request, &resolved)?;
        Some((resolved, encoded))
    } else {
        None
    };
    let mut response = client
        .execute(request)
        .await
        .map_err(|_| "Cannot connect to GraphQL endpoint")?;
    if matches!(response.status().as_u16(), 401 | 403) {
        return Err("Access denied; check the selected credential".into());
    }
    let status = response.status();
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Cannot read GraphQL response")?
    {
        if bytes.len() + chunk.len() > 8 * 1024 * 1024 {
            return Err("Schema exceeds 8 MiB".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let mut body: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|_| format!("Invalid JSON response (HTTP {status})"))?;
    if body["errors"]
        .as_array()
        .is_some_and(|errors| !errors.is_empty())
    {
        return Err(
            "Introspection rejected or disabled. You can still write and run a document.".into(),
        );
    }
    if !status.is_success() || !body["data"]["__schema"]["types"].is_array() {
        return Err(format!("Invalid schema response (HTTP {status})"));
    }
    let data = serde_json::json!({"__schema": body["data"]["__schema"].take()});
    let data = match auth {
        Some((credential, encoded)) => {
            redact_http_json(&credential.secrets.redactor(&[encoded.as_str()]), data)
        }
        None => data,
    };
    Ok(data.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, routing::post};
    use wormation_db::{DEFAULT_TENANT_ID, Uuid};

    #[tokio::test]
    async fn anonymous_introspection_honors_network_policy_and_bounds_untrusted_results() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let routes = Router::new()
            .route(
                "/ok",
                post(|body: String| async move {
                    assert!(body.contains("IntrospectionQuery"));
                    r#"{"data":{"__schema":{"types":[]}},"extensions":{"secret":"omit"}}"#
                }),
            )
            .route(
                "/disabled",
                post(|| async { r#"{"errors":[{"message":"sensitive details"}]}"# }),
            )
            .route("/large", post(|| async { vec![b' '; 8 * 1024 * 1024 + 1] }));
        tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
        let pool = PgPool::connect_lazy("postgres://unused@localhost/unused").unwrap();
        let network = HttpOptions::default();
        let services = Services::new(network.clone(), Default::default());
        let resolver = Resolver {
            pool: &pool,
            tenant: DEFAULT_TENANT_ID,
            key: None,
            services: &services,
        };
        let mut job = graphql::Job {
            id: Uuid::new_v4(),
            tenant_id: DEFAULT_TENANT_ID,
            endpoint: format!("{origin}/ok"),
            credential_id: None,
            credential_version: None,
        };
        let blocked = HttpOptions {
            deny_private_networks: true,
        };
        assert!(
            introspect(&job, &resolver, &blocked, &blocked.authenticated_client())
                .await
                .unwrap_err()
                .contains("blocked")
        );
        let client = network.authenticated_client();
        assert_eq!(
            introspect(&job, &resolver, &network, &client)
                .await
                .unwrap(),
            r#"{"__schema":{"types":[]}}"#
        );
        job.endpoint = format!("{origin}/disabled");
        let error = introspect(&job, &resolver, &network, &client)
            .await
            .unwrap_err();
        assert!(error.contains("disabled") && !error.contains("sensitive"));
        job.endpoint = format!("{origin}/large");
        assert!(
            introspect(&job, &resolver, &network, &client)
                .await
                .unwrap_err()
                .contains("8 MiB")
        );
    }
}
