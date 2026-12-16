use crate::{PgPool, Result, Uuid};
use chrono::{DateTime, Utc};

#[derive(sqlx::FromRow)]
pub struct Job {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub endpoint: String,
    pub credential_id: Option<Uuid>,
    pub credential_version: Option<DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
pub struct Page {
    pub schema_json: Option<String>,
    pub error: Option<String>,
}

pub async fn enqueue(
    pool: &PgPool,
    tenant: Uuid,
    actor: Uuid,
    endpoint: &str,
    credential: Option<Uuid>,
) -> Result<Option<Uuid>> {
    Ok(sqlx::query_scalar("INSERT INTO graphql_schema_jobs (tenant_id, actor_id, id, endpoint, credential_id, credential_version)
        SELECT $1, $2, $3, $4, $5, c.updated_at FROM (SELECT 1) seed
        LEFT JOIN credentials c ON c.tenant_id = $1 AND c.id = $5
        WHERE $5 IS NULL OR c.id IS NOT NULL RETURNING id")
        .bind(tenant).bind(actor).bind(Uuid::new_v4()).bind(endpoint).bind(credential)
        .fetch_optional(pool).await?)
}

pub async fn get(pool: &PgPool, tenant: Uuid, actor: Uuid, id: Uuid) -> Result<Option<Page>> {
    Ok(sqlx::query_as(
        "SELECT j.schema_json, CASE WHEN j.schema_json IS NULL AND j.error IS NULL
            AND (j.created_at <= now() - interval '40 seconds' OR
                 (NOT j.claimed AND j.created_at <= now() - interval '20 seconds'))
            THEN 'Schema request timed out; check the worker and retry' ELSE j.error END AS error
        FROM graphql_schema_jobs j
        LEFT JOIN credentials c ON c.tenant_id = j.tenant_id AND c.id = j.credential_id
        WHERE j.tenant_id = $1 AND j.actor_id = $2 AND j.id = $3
        AND (j.credential_id IS NULL OR j.credential_version = c.updated_at)
        AND j.created_at > now() - interval '5 minutes'",
    )
    .bind(tenant)
    .bind(actor)
    .bind(id)
    .fetch_optional(pool)
    .await?)
}

pub async fn claim(pool: &PgPool) -> Result<Option<Job>> {
    Ok(sqlx::query_as("WITH expired AS (
        DELETE FROM graphql_schema_jobs WHERE created_at <= now() - interval '5 minutes'
    ) UPDATE graphql_schema_jobs SET claimed = true WHERE id = (
        SELECT id FROM graphql_schema_jobs WHERE NOT claimed AND created_at > now() - interval '20 seconds'
        ORDER BY created_at LIMIT 1 FOR UPDATE SKIP LOCKED
    ) RETURNING id, tenant_id, endpoint, credential_id, credential_version")
        .fetch_optional(pool).await?)
}

pub async fn finish(
    pool: &PgPool,
    job: &Job,
    result: std::result::Result<String, String>,
) -> Result<()> {
    let (schema, error) = match result {
        Ok(schema) => (Some(schema), None),
        Err(error) => (None, Some(error)),
    };
    sqlx::query("UPDATE graphql_schema_jobs SET schema_json = $3, error = $4 WHERE tenant_id = $1 AND id = $2")
        .bind(job.tenant_id).bind(job.id).bind(schema).bind(error).execute(pool).await?;
    Ok(())
}
