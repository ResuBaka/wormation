use crate::{PgPool, Result, Uuid};
use chrono::{DateTime, Utc};
use serde_json::Value;

pub struct Prompt<'a> {
    pub application: &'a str,
    pub channel: &'a str,
    pub responder: &'a str,
    pub modal: bool,
    pub seconds: i32,
}

#[derive(sqlx::FromRow)]
pub struct Wait {
    pub reference: Uuid,
    pub channel: String,
    pub responder: String,
    pub message: Option<String>,
    pub deadline: DateTime<Utc>,
    pub response: Option<Value>,
    pub answered_at: Option<DateTime<Utc>>,
    pub expired: bool,
}

/// Only the transaction that creates the reservation may send. A missing
/// receipt on reclaim is ambiguous, including after the nonce window.
pub async fn reserve(
    pool: &PgPool,
    tenant: Uuid,
    run: Uuid,
    node: &str,
    p: Prompt<'_>,
) -> Result<(Wait, bool)> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT id FROM runs WHERE tenant_id=$1 AND id=$2 AND status='running' AND NOT cancel_requested FOR UPDATE")
        .bind(tenant).bind(run).fetch_one(&mut *tx).await?;
    let created=sqlx::query("INSERT INTO discord_waits(tenant_id,run_id,node_id,application,channel,responder,modal,deadline)
        SELECT tenant_id,id,$3,$4,$5,$6,$7,clock_timestamp()+make_interval(secs=>$8)
        FROM runs WHERE tenant_id=$1 AND id=$2 AND status='running' AND NOT cancel_requested
        ON CONFLICT DO NOTHING")
        .bind(tenant).bind(run).bind(node).bind(p.application).bind(p.channel).bind(p.responder).bind(p.modal).bind(f64::from(p.seconds))
        .execute(&mut *tx).await?.rows_affected()==1;
    let wait = sqlx::query_as(
        "SELECT *,deadline<=clock_timestamp() AS expired FROM discord_waits
        WHERE tenant_id=$1 AND run_id=$2 AND node_id=$3 AND application=$4",
    )
    .bind(tenant)
    .bind(run)
    .bind(node)
    .bind(p.application)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((wait, created))
}

pub async fn sent(pool: &PgPool, tenant: Uuid, reference: Uuid, message: &str) -> Result<()> {
    sqlx::query("UPDATE discord_waits SET message=$3 WHERE tenant_id=$1 AND reference=$2 AND message IS NULL RETURNING reference")
        .bind(tenant).bind(reference).bind(message).fetch_one(pool).await?;
    Ok(())
}

pub struct Interaction<'a> {
    pub application: &'a str,
    pub channel: &'a str,
    pub message: &'a str,
    pub user: &'a str,
    /// None opens the text modal without consuming it.
    pub answer: Option<Value>,
}

pub async fn interact(
    pool: &PgPool,
    tenant: Uuid,
    reference: Uuid,
    event: Interaction<'_>,
) -> Result<bool> {
    let mut tx = pool.begin().await?;
    // Same lock order as cancellation and parking. Recheck the deadline
    // after acquiring the run lock, including for concurrent clicks.
    let run:Option<Uuid>=sqlx::query_scalar("SELECT r.id FROM runs r JOIN discord_waits w ON w.tenant_id=r.tenant_id AND w.run_id=r.id
        WHERE r.tenant_id=$1 AND w.reference=$2 AND r.status IN ('running','waiting') AND NOT r.cancel_requested
        FOR UPDATE OF r")
        .bind(tenant).bind(reference).fetch_optional(&mut *tx).await?;
    let Some(run) = run else { return Ok(false) };
    let modal = !matches!(event.answer, Some(Value::Bool(_)));
    let accepted=sqlx::query("UPDATE discord_waits SET response=$8, answered_at=CASE WHEN $8::jsonb IS NOT NULL THEN clock_timestamp() END
        WHERE tenant_id=$1 AND reference=$2 AND application=$3 AND channel=$4 AND message=$5 AND responder=$6 AND modal=$7
        AND answered_at IS NULL AND deadline>clock_timestamp()")
        .bind(tenant).bind(reference).bind(event.application).bind(event.channel).bind(event.message).bind(event.user).bind(modal).bind(&event.answer)
        .execute(&mut *tx).await?.rows_affected()==1;
    if accepted && event.answer.is_some() {
        sqlx::query(
            "UPDATE runs SET run_after=now() WHERE tenant_id=$1 AND id=$2 AND status='waiting'",
        )
        .bind(tenant)
        .bind(run)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(accepted)
}
