use crate::{PgPool, Result, Uuid, team};

pub struct Request<'a> {
    pub state_hash: &'a [u8],
    pub browser_hash: &'a [u8],
    pub nonce: &'a str,
    pub verifier: &'a str,
    pub return_to: &'a str,
    pub revision: &'a str,
    pub test: Option<(Uuid, &'a [u8])>,
}

pub async fn start(pool: &PgPool, pending: Request<'_>) -> Result<bool> {
    let mut tx = pool.begin().await?;
    if let Some((actor, session)) = pending.test {
        let result = sqlx::query(
            "UPDATE oidc_settings
             SET test_started_at = now(),
             test_session = $2, test_actor = $3, test_state = $4, tested_at = NULL,
             tested_owner = NULL,
             test_result = 'Waiting for sign-in'
             WHERE singleton AND version::text = $1 AND draft IS NOT NULL",
        )
        .bind(pending.revision)
        .bind(session)
        .bind(actor)
        .bind(pending.state_hash)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Ok(false);
        }
    }
    sqlx::query("DELETE FROM oidc_requests WHERE expires_at <= now()")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO oidc_requests (state_hash, browser_hash, nonce, verifier, return_to, expires_at,
                                     revision, test_actor, test_session)
         VALUES ($1, $2, $3, $4, $5, now() + interval '10 minutes', $6, $7, $8)",
    ).bind(pending.state_hash).bind(pending.browser_hash).bind(pending.nonce)
        .bind(pending.verifier).bind(pending.return_to).bind(pending.revision).bind(pending.test.map(|t|t.0)).bind(pending.test.map(|t|t.1)).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(true)
}

#[derive(sqlx::FromRow)]
pub struct Pending {
    pub nonce: String,
    pub verifier: String,
    pub return_to: String,
    pub revision: String,
    pub test_actor: Option<Uuid>,
    pub test_session: Option<Vec<u8>>,
}

pub async fn consume(pool: &PgPool, state: &[u8], browser: &[u8]) -> Result<Option<Pending>> {
    Ok(sqlx::query_as(
        "DELETE FROM oidc_requests
         WHERE state_hash = $1 AND browser_hash = $2 AND expires_at > now()
         RETURNING nonce, verifier, return_to, revision, test_actor, test_session",
    )
    .bind(state)
    .bind(browser)
    .fetch_optional(pool)
    .await?)
}

pub struct Identity<'a> {
    pub issuer: &'a str,
    pub subject: &'a str,
    pub email: &'a str,
    pub display_name: &'a str,
    pub role: &'a str,
}

pub fn revision_matches(live: Option<Uuid>, revision: &str) -> bool {
    live.map_or_else(
        || revision.starts_with("env:"),
        |v| v.to_string() == revision,
    )
}

pub async fn provision(
    pool: &PgPool,
    tenant: Uuid,
    identity: Identity<'_>,
    revision: &str,
) -> Result<Option<Uuid>> {
    let mut tx = pool.begin().await?;
    let live: Option<Uuid> =
        sqlx::query_scalar("SELECT live_revision FROM oidc_settings WHERE singleton FOR SHARE")
            .fetch_one(&mut *tx)
            .await?;
    if !revision_matches(live, revision) {
        return Ok(None);
    }
    sqlx::query("SELECT id FROM tenants WHERE id = $1 FOR NO KEY UPDATE")
        .bind(tenant)
        .fetch_one(&mut *tx)
        .await?;
    let linked: Option<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM oidc_identities WHERE issuer = $1 AND subject = $2",
    )
    .bind(identity.issuer)
    .bind(identity.subject)
    .fetch_optional(&mut *tx)
    .await?;
    let user = if let Some(user) = linked {
        user
    } else {
        let inserted: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO users (tenant_id, email, display_name, password_hash)
             VALUES ($1, $2, $3, '') ON CONFLICT DO NOTHING
             RETURNING id",
        )
        .bind(tenant)
        .bind(identity.email)
        .bind(identity.display_name)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(user) = inserted else {
            // Same email is insufficient proof that two identities are the same.
            return Ok(None);
        };
        sqlx::query("INSERT INTO oidc_identities (issuer, subject, user_id) VALUES ($1, $2, $3)")
            .bind(identity.issuer)
            .bind(identity.subject)
            .bind(user)
            .execute(&mut *tx)
            .await?;
        user
    };
    sqlx::query(
        "INSERT INTO memberships (tenant_id, user_id, role) VALUES ($1, $2, $3)
         ON CONFLICT (tenant_id, user_id) DO UPDATE SET role = EXCLUDED.role
         WHERE memberships.role <> 'owner'",
    )
    .bind(tenant)
    .bind(user)
    .bind(identity.role)
    .execute(&mut *tx)
    .await?;
    team::audit(
        &mut *tx,
        tenant,
        Some(user),
        "auth.oidc_login",
        Some(user),
        &serde_json::Value::Null,
    )
    .await?;
    tx.commit().await?;
    Ok(Some(user))
}
