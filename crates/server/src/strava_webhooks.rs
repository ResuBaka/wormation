use std::{collections::HashMap, path::Path, sync::Arc, time::Duration};

use anyhow::{Context, ensure};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path as RoutePath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use wormation_db::{PgPool, Uuid, triggers::strava_ingress};
use wormation_triggers::strava::Delivery;
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    application_id: i64,
    tenant_id: Uuid,
    subscription_id: Option<i64>,
    callback_token: String,
    verify_token: String,
}

struct App {
    tenant: Uuid,
    subscription: Option<i64>,
    callback: [u8; 32],
    verify: [u8; 32],
}

#[derive(Default)]
pub(super) struct Apps(HashMap<i64, App>);

impl Apps {
    pub(super) fn load(path: Option<&Path>) -> anyhow::Result<Self> {
        let Some(path) = path.filter(|path| !path.as_os_str().is_empty()) else {
            return Ok(Self::default());
        };
        let bytes =
            Zeroizing::new(std::fs::read(path).context("reading Strava callback configuration")?);
        Self::parse(&bytes)
    }

    fn parse(bytes: &[u8]) -> anyhow::Result<Self> {
        let entries: Vec<Entry> = serde_json::from_slice(bytes)
            .map_err(|_| anyhow::anyhow!("expected a JSON array of Strava app configurations"))?;
        let mut apps = HashMap::new();
        for entry in entries {
            let callback = Zeroizing::new(entry.callback_token);
            let verify = Zeroizing::new(entry.verify_token);
            ensure!(
                entry.application_id > 0 && entry.subscription_id.is_none_or(|id| id > 0),
                "Strava application and subscription IDs must be positive"
            );
            ensure!(
                (32..=128).contains(&callback.len())
                    && callback
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
                    && (16..=128).contains(&verify.len())
                    && callback.as_str() != verify.as_str(),
                "use a 32–128 character URL-safe Strava callback token and a distinct 16–128 byte verification token"
            );
            let app = App {
                tenant: entry.tenant_id,
                subscription: entry.subscription_id,
                callback: Sha256::digest(callback.as_bytes()).into(),
                verify: Sha256::digest(verify.as_bytes()).into(),
            };
            ensure!(
                apps.values()
                    .all(|existing: &App| existing.callback != app.callback),
                "each Strava application needs a distinct callback token"
            );
            ensure!(
                apps.insert(entry.application_id, app).is_none(),
                "a Strava application may have only one configured callback"
            );
        }
        Ok(Self(apps))
    }

    fn authenticate(&self, application: i64, token: &str) -> Option<&App> {
        let app = self.0.get(&application)?;
        let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        bool::from(app.callback.ct_eq(&digest)).then_some(app)
    }
}

#[derive(Clone)]
struct StateData {
    apps: Arc<Apps>,
    pool: PgPool,
}

pub(super) fn router(pool: PgPool, apps: Apps) -> Router {
    if apps.0.is_empty() {
        return Router::new();
    }
    Router::new()
        .route(
            "/strava/push/{application}/{token}",
            get(challenge).post(deliver),
        )
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(StateData {
            apps: Arc::new(apps),
            pool,
        })
}

#[derive(Debug, clap::Subcommand)]
pub(super) enum AthleteCommand {
    /// Link a Strava athlete who has authorized the application.
    Link,
    /// Revoke a Strava athlete's link.
    Unlink,
}

pub(super) async fn athlete_command(
    pool: &PgPool,
    apps: &Apps,
    application: i64,
    athlete: i64,
    action: AthleteCommand,
) -> anyhow::Result<()> {
    let app = apps
        .0
        .get(&application)
        .context("Strava application is not configured")?;
    ensure!(athlete > 0, "Strava athlete ID must be positive");
    match action {
        AthleteCommand::Link => {
            strava_ingress::link(pool, app.tenant, application, athlete).await?;
            println!("Strava athlete linked");
        }
        AthleteCommand::Unlink => {
            if strava_ingress::unlink(pool, app.tenant, application, athlete, None).await? {
                println!("Strava athlete link revoked");
            } else {
                println!("No Strava athlete link found");
            }
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct Challenge {
    #[serde(rename = "hub.mode")]
    mode: String,
    #[serde(rename = "hub.challenge")]
    challenge: String,
    #[serde(rename = "hub.verify_token")]
    verify_token: String,
}

async fn challenge(
    State(state): State<StateData>,
    RoutePath((application, token)): RoutePath<(i64, String)>,
    Query(query): Query<Challenge>,
) -> Response {
    let Some(app) = state.apps.authenticate(application, &token) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let digest: [u8; 32] = Sha256::digest(query.verify_token.as_bytes()).into();
    if query.mode != "subscribe"
        || query.challenge.is_empty()
        || query.challenge.len() > 256
        || !bool::from(app.verify.ct_eq(&digest))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    Json(json!({"hub.challenge":query.challenge})).into_response()
}

async fn deliver(
    State(state): State<StateData>,
    RoutePath((application, token)): RoutePath<(i64, String)>,
    Json(event): Json<Delivery>,
) -> StatusCode {
    let Some(app) = state.apps.authenticate(application, &token) else {
        return StatusCode::NOT_FOUND;
    };
    if Some(event.subscription_id) != app.subscription {
        return StatusCode::OK;
    }
    let delivery = strava_ingress::deliver(&state.pool, app.tenant, application, &event);
    match tokio::time::timeout(Duration::from_millis(1500), delivery).await {
        Ok(Ok(())) => StatusCode::OK,
        Ok(Err(error)) => {
            tracing::warn!(%error, "Strava delivery could not be recorded");
            StatusCode::SERVICE_UNAVAILABLE
        }
        Err(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}
