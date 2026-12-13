//! Installation-wide OIDC state. Publication and password policy always lock
//! this singleton first, then the target tenant, in the same transaction.
use crate::{PgPool, Result, Uuid, team};
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    pub tenant: Uuid,
    pub issuer: String,
    pub client_id: String,
    pub label: String,
    pub scopes: Vec<String>,
    pub group_claim: String,
    pub rules: BTreeMap<String, String>,
    pub sealed: Option<String>,
    pub endpoint: Option<String>,
}
#[derive(sqlx::FromRow)]
pub struct State {
    pub version: Uuid,
    pub live_revision: Option<Uuid>,
    pub active: Option<Json<Settings>>,
    pub draft: Option<Json<Settings>>,
    pub test_result: Option<String>,
    pub tested: bool,
}
pub async fn read(pool: &PgPool, session: &[u8]) -> Result<State> {
    Ok(sqlx::query_as(
        "SELECT version, live_revision, active, draft,
         CASE WHEN test_session = $1 THEN CASE
         WHEN test_state IS NOT NULL AND test_started_at <= now()-interval '10 minutes'
         THEN 'Test ended. Please retry.'
         WHEN tested_at <= now()-interval '10 minutes'
         THEN 'Test expired. Please retry.' ELSE test_result END END AS test_result,
         coalesce(test_session = $1 AND tested_at>now()-interval '10 minutes', false) AS tested
         FROM oidc_settings
         WHERE singleton",
    )
    .bind(session)
    .fetch_one(pool)
    .await?)
}

pub enum Change<'a> {
    Save(&'a Settings),
    Discard,
    Activate,
    Disable,
}
pub async fn change(
    pool: &PgPool,
    version: Uuid,
    actor: Uuid,
    session: &[u8],
    target: Uuid,
    change: Change<'_>,
) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let Some((draft_tenant, verified, owner)) =
        sqlx::query_as::<_, (Option<Uuid>, bool, Option<Uuid>)>(
            "SELECT draft_tenant, coalesce(test_session = $2
             AND test_actor = $3 AND tested_at>now()-interval '10 minutes', false), tested_owner
             FROM oidc_settings
             WHERE singleton AND version = $1 FOR UPDATE",
        )
        .bind(version)
        .bind(session)
        .bind(actor)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(false);
    };
    let action = match change {
        Change::Save(draft) => {
            sqlx::query("UPDATE oidc_settings SET draft=$1,draft_tenant=$2 WHERE singleton")
                .bind(Json(draft))
                .bind(draft.tenant)
                .execute(&mut *tx)
                .await?;
            "oidc.save"
        }
        Change::Discard => {
            sqlx::query("UPDATE oidc_settings SET draft=NULL,draft_tenant=NULL WHERE singleton")
                .execute(&mut *tx)
                .await?;
            "oidc.discard"
        }
        Change::Activate | Change::Disable => {
            let activate = matches!(change, Change::Activate);
            if activate && (!verified || draft_tenant != Some(target)) {
                return Ok(false);
            }
            let protected: Vec<Uuid> = sqlx::query_scalar(
                "SELECT id FROM tenants WHERE NOT local_login FOR NO KEY UPDATE",
            )
            .fetch_all(&mut *tx)
            .await?;
            if !protected.is_empty() {
                if !activate || protected != [target] {
                    return Ok(false);
                }
                let valid: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM memberships
                     WHERE tenant_id = $1 AND user_id = $2 AND role = 'owner')",
                )
                .bind(target)
                .bind(owner)
                .fetch_one(&mut *tx)
                .await?;
                if !valid {
                    return Ok(false);
                }
            }
            sqlx::query(
                "UPDATE oidc_settings SET active = CASE WHEN $1 THEN draft END, active_tenant = CASE WHEN $1 THEN draft_tenant END,
                 live_revision = gen_random_uuid(), draft = NULL, draft_tenant = NULL
                 WHERE singleton",
            ).bind(activate).execute(&mut *tx).await?;
            if activate {
                "oidc.activate"
            } else {
                "oidc.disable"
            }
        }
    };
    let revision: Uuid = sqlx::query_scalar(
        "UPDATE oidc_settings SET version = gen_random_uuid(), editor = $1, edited_at = now(),
         test_actor = NULL,
         test_session = NULL,
         test_state = NULL,
         test_result = NULL, tested_at = NULL,
         tested_owner = NULL
         WHERE singleton
         RETURNING version",
    )
    .bind(actor)
    .fetch_one(&mut *tx)
    .await?;
    team::audit(
        &mut *tx,
        target,
        Some(actor),
        action,
        Some(target),
        &serde_json::json!({"revision":revision,"outcome":"success"}),
    )
    .await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn preview(
    pool: &PgPool,
    tenant: Uuid,
    issuer: &str,
    subject: &str,
    email: &str,
) -> Result<(Option<Uuid>, bool)> {
    Ok(sqlx::query_as(
        "WITH linked AS (SELECT user_id FROM oidc_identities
         WHERE issuer = $2 AND subject = $3)
         SELECT (SELECT m.user_id FROM memberships m JOIN linked USING(user_id)
         WHERE tenant_id = $1 AND role = 'owner'),
         NOT EXISTS(SELECT 1 FROM linked)
         AND EXISTS(SELECT 1 FROM users
         WHERE lower(email) = lower($4))",
    )
    .bind(tenant)
    .bind(issuer)
    .bind(subject)
    .bind(email)
    .fetch_one(pool)
    .await?)
}

pub struct TestResult<'a> {
    pub session: &'a [u8],
    pub actor: Uuid,
    pub version: Uuid,
    pub state: &'a [u8],
    pub result: &'a str,
    pub owner: Option<Uuid>,
    pub success: bool,
}
pub async fn finish_test(pool: &PgPool, t: TestResult<'_>) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let tenant: Option<Uuid> = sqlx::query_scalar(
        "UPDATE oidc_settings
         SET test_result = $5,
         tested_owner = $6, tested_at = CASE WHEN $7 THEN now() END,
         test_state = NULL
         WHERE singleton AND version = $1
         AND test_actor = $2 AND test_session = $3
         AND test_state = $4
         AND EXISTS(SELECT 1 FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = $3 AND s.user_id = $2
         AND s.expires_at>now()
         AND u.super_admin)
         RETURNING draft_tenant",
    )
    .bind(t.version)
    .bind(t.actor)
    .bind(t.session)
    .bind(t.state)
    .bind(t.result)
    .bind(t.owner)
    .bind(t.success)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(tenant) = tenant else {
        return Ok(false);
    };
    team::audit(
        &mut *tx,
        tenant,
        Some(t.actor),
        "oidc.test",
        Some(tenant),
        &serde_json::json!({"revision":t.version,"success":t.success}),
    )
    .await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn policy(
    pool: &PgPool,
    tenant: Uuid,
    user: Uuid,
    session: &[u8],
    revision: &str,
) -> Result<(String, bool, bool)> {
    Ok(sqlx::query_as(
        "SELECT t.name, t.local_login, EXISTS(SELECT 1
         FROM sessions s
         JOIN memberships m ON m.tenant_id = s.tenant_id AND m.user_id = s.user_id
         WHERE s.token_hash = $3
         AND s.tenant_id = t.id
         AND s.user_id = $2
         AND s.oidc_tenant = t.id
         AND s.oidc_revision = $4
         AND NOT s.password_login
         AND m.role = 'owner'
         AND s.oidc_verified_at>now()-interval '10 minutes'
         AND s.expires_at>now()) FROM tenants t
         WHERE t.id = $1",
    )
    .bind(tenant)
    .bind(user)
    .bind(session)
    .bind(revision)
    .fetch_one(pool)
    .await?)
}

/// Bind automatically discovered deployment endpoints across replica restarts.
/// A changed deployment fingerprint allows the operator to establish a new pin.
pub async fn trust_endpoint(pool: &PgPool, fingerprint: &str, endpoint: &str) -> Result<bool> {
    let result = sqlx::query(
        "UPDATE oidc_settings SET deployment_fingerprint = $1, deployment_endpoint = $2
         WHERE singleton AND live_revision IS NULL
         AND (deployment_fingerprint IS DISTINCT FROM $1 OR deployment_endpoint = $2)",
    )
    .bind(fingerprint)
    .bind(endpoint)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}
