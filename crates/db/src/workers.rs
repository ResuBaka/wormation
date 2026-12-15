use chrono::{DateTime, Utc};

use crate::{PgPool, Result, Uuid};

const ONLINE_SECONDS: i32 = 30;

pub const PLUGIN_CREDENTIALS: &str = "host:plugin-credentials-v1";
pub const PLUGIN_REUSE: &str = "host:plugin-credential-reuse-v1";

/// Both dispatch backends may assign a run to any live worker.
pub async fn supports_plugin_credentials(pool: &PgPool) -> Result<bool> {
    supports(pool, PLUGIN_CREDENTIALS).await
}

pub async fn supports(pool: &PgPool, capability: &str) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(bool_and(coalesce($1 = ANY(node_capabilities), false)), false)
         FROM worker_registrations WHERE NOT stopped AND last_seen_at >= now() - make_interval(secs=>$2)"
    ).bind(capability).bind(ONLINE_SECONDS).fetch_one(pool).await?)
}

#[derive(sqlx::FromRow)]
pub struct BackendStatus {
    pub queue_backend: String,
    pub event_bus: String,
    pub execution_store: String,
    pub depth: i64,
    pub pending: i64,
    pub mismatched: i64,
}

pub async fn backend_status(pool: &PgPool) -> Result<BackendStatus> {
    Ok(sqlx::query_as(
        "SELECT split_part(queue_backend,':',1) AS queue_backend,
                split_part(event_bus,':',1) AS event_bus, execution_store,
                (SELECT count(*) FROM dispatchable_runs) AS depth,
                (SELECT count(*) FROM run_dispatch_outbox) AS pending,
                (SELECT count(*) FROM worker_registrations w
                  WHERE NOT stopped AND last_seen_at>=now()-make_interval(secs=>$1)
                    AND (w.queue_backend<>c.queue_backend OR w.execution_store<>c.execution_store)) AS mismatched
           FROM queue_runtime_config c")
        .bind(ONLINE_SECONDS).fetch_one(pool).await?)
}

#[derive(sqlx::FromRow)]
pub struct Registration {
    pub instance_id: Uuid,
    pub worker_id: String,
    pub version: String,
    pub build_commit: Option<String>,
    pub last_seen_at: DateTime<Utc>,
    pub online: bool,
    /// None means an older worker; an empty ID means the worker loaded no key.
    pub credential_key_id: Option<String>,
    pub queue_backend: Option<String>,
    pub execution_store: Option<String>,
}

#[derive(Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct OnlineCredentialKeys {
    pub online_workers: i64,
    pub missing: i64,
    pub mismatched: i64,
    pub unreported: i64,
}

/// Upsert so a worker can register again after a temporary database outage.
pub async fn heartbeat(
    pool: &PgPool,
    instance_id: Uuid,
    worker_id: &str,
    version: &str,
    build_commit: Option<&str>,
    credential_key_id: &str,
    backends: Option<(&str, &str)>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO worker_registrations
             (instance_id, worker_id, version, build_commit, last_seen_at, credential_key_id,queue_backend,execution_store)
         VALUES ($1, $2, $3, $4, now(), $5,$6,$7)
         ON CONFLICT (instance_id) DO UPDATE SET last_seen_at = EXCLUDED.last_seen_at,
                                                queue_backend=EXCLUDED.queue_backend,execution_store=EXCLUDED.execution_store,
                                                credential_key_id = EXCLUDED.credential_key_id",
    )
    .bind(instance_id)
    .bind(worker_id)
    .bind(version)
    .bind(build_commit)
    .bind(credential_key_id)
    .bind(backends.map(|b|b.0))
    .bind(backends.map(|b|b.1))
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn report_capabilities(
    pool: &PgPool,
    instance: Uuid,
    capabilities: &[String],
) -> Result<()> {
    sqlx::query(
        "UPDATE worker_registrations SET node_capabilities=$2
                 WHERE instance_id=$1 AND node_capabilities IS NULL",
    )
    .bind(instance)
    .bind(capabilities)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn stop(pool: &PgPool, instance_id: Uuid) -> Result<()> {
    sqlx::query("UPDATE worker_registrations SET stopped = true WHERE instance_id = $1")
        .bind(instance_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// The directory is installation-wide. PostgreSQL determines liveness with the same clock
/// used to record heartbeats.
pub async fn list(pool: &PgPool) -> Result<Vec<Registration>> {
    Ok(sqlx::query_as(
        "SELECT instance_id, worker_id, version, build_commit, last_seen_at, credential_key_id,queue_backend,execution_store,
                NOT stopped AND last_seen_at >= now() - make_interval(secs => $1) AS online
         FROM worker_registrations
         WHERE last_seen_at >= now() - interval '24 hours'
         ORDER BY online DESC, worker_id, instance_id",
    )
    .bind(ONLINE_SECONDS)
    .fetch_all(pool)
    .await?)
}

pub async fn online_credential_keys(
    pool: &PgPool,
    server_key_id: Option<&str>,
) -> Result<OnlineCredentialKeys> {
    Ok(sqlx::query_as(
        "SELECT count(*) AS online_workers,
                count(*) FILTER (WHERE credential_key_id = '') AS missing,
                count(*) FILTER (WHERE credential_key_id <> '' AND credential_key_id <> $1) AS mismatched,
                count(*) FILTER (WHERE credential_key_id IS NULL) AS unreported
         FROM worker_registrations
         WHERE NOT stopped AND last_seen_at >= now() - make_interval(secs => $2)",
    )
    .bind(server_key_id)
    .bind(ONLINE_SECONDS)
    .fetch_one(pool)
    .await?)
}

pub async fn prune(pool: &PgPool) -> Result<()> {
    sqlx::query(
        "DELETE FROM worker_registrations WHERE last_seen_at < now() - interval '24 hours'",
    )
    .execute(pool)
    .await?;
    Ok(())
}
