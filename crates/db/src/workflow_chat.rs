use chrono::{DateTime, Utc};
use sqlx::{PgConnection, types::Json};
use wormation_engine::FlowDefinition;

use crate::{PgPool, Result, RunStatus, Uuid};

pub const PAGE_SIZE: usize = 25;

#[derive(Clone, Copy)]
pub struct Participant {
    pub tenant: Uuid,
    pub user: Uuid,
}

#[derive(sqlx::FromRow)]
pub struct Workflow {
    pub id: Uuid,
    pub name: String,
}

#[derive(sqlx::FromRow)]
pub struct Conversation {
    pub id: Uuid,
    pub flow_id: Uuid,
    pub flow_name: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
pub struct Turn {
    pub id: Uuid,
    pub turn: i32,
    pub message: String,
    pub reply: Option<String>,
    pub status: RunStatus,
    pub created_at: DateTime<Utc>,
}

pub async fn workflows(pool: &PgPool, tenant: Uuid, offset: u32) -> Result<Vec<Workflow>> {
    Ok(sqlx::query_as(
        "SELECT f.id, f.name FROM flows f
         JOIN flow_versions v ON v.tenant_id = f.tenant_id AND v.flow_id = f.id AND v.version = f.published_version
         WHERE f.tenant_id = $1 AND f.enabled AND f.archive_id IS NULL AND f.package_name IS NULL
           AND EXISTS (
               SELECT 1 FROM jsonb_array_elements(v.definition -> 'nodes') node
               WHERE node ->> 'type' = $4 AND coalesce(node ->> 'disabled', 'false') = 'false'
           )
         ORDER BY f.name, f.id LIMIT $2 OFFSET $3",
    )
    .bind(tenant)
    .bind((PAGE_SIZE + 1) as i64)
    .bind(i64::from(offset))
    .bind(wormation_triggers::CONVERSATION)
    .fetch_all(pool)
    .await?)
}

pub async fn conversations(
    pool: &PgPool,
    who: Participant,
    offset: u32,
) -> Result<Vec<Conversation>> {
    Ok(sqlx::query_as(
        "SELECT c.id, c.flow_id, f.name AS flow_name, c.updated_at FROM workflow_conversations c
         JOIN flows f ON f.tenant_id = c.tenant_id AND f.id = c.flow_id
         WHERE c.tenant_id = $1 AND c.user_id = $2 AND NOT c.deleted AND c.expires_at > clock_timestamp()
         ORDER BY c.updated_at DESC, c.id DESC LIMIT $3 OFFSET $4",
    )
    .bind(who.tenant)
    .bind(who.user)
    .bind((PAGE_SIZE + 1) as i64)
    .bind(i64::from(offset))
    .fetch_all(pool)
    .await?)
}

pub async fn conversation(
    pool: &PgPool,
    who: Participant,
    id: Uuid,
) -> Result<Option<Conversation>> {
    Ok(sqlx::query_as(
        "SELECT c.id, c.flow_id, f.name AS flow_name, c.updated_at FROM workflow_conversations c
         JOIN flows f ON f.tenant_id = c.tenant_id AND f.id = c.flow_id
         WHERE c.tenant_id = $1 AND c.user_id = $2 AND c.id = $3
           AND NOT c.deleted AND c.expires_at > clock_timestamp()",
    )
    .bind(who.tenant)
    .bind(who.user)
    .bind(id)
    .fetch_optional(pool)
    .await?)
}

pub async fn turns(pool: &PgPool, who: Participant, id: Uuid, after: u32) -> Result<Vec<Turn>> {
    Ok(sqlx::query_as(
        "SELECT t.id, t.turn, t.message, t.reply, t.status, t.created_at
         FROM workflow_conversations c JOIN workflow_chat_turns t
           ON t.tenant_id = c.tenant_id AND t.conversation_id = c.id
         WHERE c.tenant_id = $1 AND c.user_id = $2 AND c.id = $3
            AND NOT c.deleted AND c.expires_at > clock_timestamp() AND t.turn > $4
         ORDER BY t.turn",
    )
    .bind(who.tenant)
    .bind(who.user)
    .bind(id)
    .bind(i64::from(after))
    .fetch_all(pool)
    .await?)
}

/// Remove the transcript while retaining the ID until its original expiry.
pub async fn delete(pool: &PgPool, who: Participant, id: Uuid) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let updated = sqlx::query(
        "UPDATE workflow_conversations SET deleted = true
         WHERE tenant_id = $1 AND user_id = $2 AND id = $3 AND expires_at > clock_timestamp()",
    )
    .bind(who.tenant)
    .bind(who.user)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 0 {
        return Ok(false);
    }

    // Use a fresh snapshot after locking the conversation so a concurrent send's turn is deleted too.
    sqlx::query("DELETE FROM workflow_chat_turns WHERE tenant_id = $1 AND conversation_id = $2")
        .bind(who.tenant)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

/// Lock before taking the published snapshot, in flow-then-conversation order.
pub async fn lock_flow(db: &mut PgConnection, tenant: Uuid, flow: Uuid) -> Result<bool> {
    Ok(
        sqlx::query_scalar("SELECT true FROM flows WHERE tenant_id = $1 AND id = $2 FOR SHARE")
            .bind(tenant)
            .bind(flow)
            .fetch_optional(db)
            .await?
            .unwrap_or(false),
    )
}

pub async fn definition(
    db: &mut PgConnection,
    tenant: Uuid,
    flow: Uuid,
) -> Result<Option<Json<FlowDefinition>>> {
    Ok(sqlx::query_scalar(
        "SELECT v.definition FROM flows f JOIN flow_versions v ON v.tenant_id = f.tenant_id
           AND v.flow_id = f.id AND v.version = f.published_version
         WHERE f.tenant_id = $1 AND f.id = $2 AND f.enabled AND f.archive_id IS NULL AND f.package_name IS NULL",
    )
    .bind(tenant)
    .bind(flow)
    .fetch_optional(db)
    .await?)
}

pub async fn create(db: &mut PgConnection, who: Participant, flow: Uuid, id: Uuid) -> Result<()> {
    sqlx::query(
        "INSERT INTO workflow_conversations (tenant_id, user_id, flow_id, id)
         VALUES ($1, $2, $3, $4) ON CONFLICT (tenant_id, id) DO NOTHING",
    )
    .bind(who.tenant)
    .bind(who.user)
    .bind(flow)
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn lock_conversation(
    db: &mut PgConnection,
    who: Participant,
    flow: Uuid,
    id: Uuid,
) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT true FROM workflow_conversations
         WHERE tenant_id = $1 AND user_id = $2 AND id = $3 AND flow_id = $4
            AND NOT deleted AND expires_at > clock_timestamp() FOR UPDATE",
    )
    .bind(who.tenant)
    .bind(who.user)
    .bind(id)
    .bind(flow)
    .fetch_optional(db)
    .await?
    .unwrap_or(false))
}

pub async fn attempt(
    db: &mut PgConnection,
    tenant: Uuid,
    conversation: Uuid,
    id: Uuid,
) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT message FROM workflow_chat_turns WHERE tenant_id = $1 AND conversation_id = $2 AND id = $3",
    )
    .bind(tenant)
    .bind(conversation)
    .bind(id)
    .fetch_optional(db)
    .await?)
}

pub async fn last_turn(
    db: &mut PgConnection,
    tenant: Uuid,
    id: Uuid,
) -> Result<Option<(i32, RunStatus)>> {
    Ok(sqlx::query_as(
        "SELECT turn, status FROM workflow_chat_turns
         WHERE tenant_id = $1 AND conversation_id = $2 ORDER BY turn DESC LIMIT 1",
    )
    .bind(tenant)
    .bind(id)
    .fetch_optional(db)
    .await?)
}

pub struct RecordTurn<'a> {
    pub conversation: Uuid,
    pub id: Uuid,
    pub turn: i32,
    pub run: Uuid,
    pub reply_node: &'a str,
    pub message: &'a str,
}

pub async fn record(db: &mut PgConnection, tenant: Uuid, record: RecordTurn<'_>) -> Result<()> {
    sqlx::query(
        "WITH recorded AS (
             INSERT INTO workflow_chat_turns (tenant_id, conversation_id, id, turn, run_id, reply_node, message)
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING created_at
         )
         UPDATE workflow_conversations SET updated_at = recorded.created_at,
             expires_at = recorded.created_at + interval '30 days'
         FROM recorded WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(record.conversation)
    .bind(record.id)
    .bind(record.turn)
    .bind(record.run)
    .bind(record.reply_node)
    .bind(record.message)
    .execute(db)
    .await?;
    Ok(())
}
