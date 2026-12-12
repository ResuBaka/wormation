use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction, types::Json};
use wormation_engine::workflow_git::Target;

use crate::{Result, Uuid, workspace::File};

#[derive(Debug, Serialize, Deserialize)]
pub struct Checkout {
    pub target: Target,
    pub head: Option<String>,
    pub files: Vec<GitFile>,
    pub staged: Option<Staged>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct GitFile {
    pub file: File,
    pub oid: String,
    pub executable: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Staged {
    pub revision: String,
    pub files: Vec<GitFile>,
    pub message: String,
    pub timestamp: i64,
}

/// Serialize Git operations in one run without locking its queue row during I/O.
pub async fn checkout(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    run: Uuid,
) -> Result<Option<Checkout>> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('wormation.workflow_git:' || $1::uuid::text || ':' || $2::uuid::text, 0))")
        .bind(tenant).bind(run).execute(&mut **tx).await?;
    let row: Option<Json<Checkout>> = sqlx::query_scalar(
        "SELECT state FROM workflow_git_checkouts WHERE tenant_id = $1 AND run_id = $2",
    )
    .bind(tenant)
    .bind(run)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.map(|Json(state)| state))
}

pub async fn save(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    run: Uuid,
    checkout: &Checkout,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO workflow_git_checkouts (tenant_id, run_id, state) VALUES ($1, $2, $3)
         ON CONFLICT (tenant_id, run_id) DO UPDATE SET state = EXCLUDED.state",
    )
    .bind(tenant)
    .bind(run)
    .bind(Json(checkout))
    .execute(&mut **tx)
    .await?;
    Ok(())
}
