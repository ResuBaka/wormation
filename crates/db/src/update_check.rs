//! Installation-wide changelog cache. Lease timestamps fence late responses.
use crate::{PgPool, Result};
use chrono::{DateTime, Utc};
use std::time::Duration;

#[derive(sqlx::FromRow)]
pub struct UpdateState {
    pub checked_at: Option<DateTime<Utc>>,
    pub succeeded_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub changelog_text: Option<String>,
    pub changelog_sha256: Option<String>,
}

#[derive(sqlx::FromRow)]
pub struct ClaimedCheck {
    source_url: String,
    lease_until: DateTime<Utc>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

pub async fn get(pool: &PgPool) -> Result<Option<UpdateState>> {
    Ok(sqlx::query_as("SELECT checked_at, succeeded_at, last_error, changelog_text, changelog_sha256 FROM installation_update_state")
        .fetch_optional(pool).await?)
}

pub async fn claim_due(
    pool: &PgPool,
    url: &str,
    min_age: Duration,
    lease: Duration,
) -> Result<Option<ClaimedCheck>> {
    Ok(sqlx::query_as("INSERT INTO installation_update_state AS s (source_url, lease_until)
        VALUES ($1, now() + make_interval(secs => $3))
        ON CONFLICT (singleton) DO UPDATE SET
            source_url = $1, lease_until = excluded.lease_until,
            etag = CASE WHEN s.source_url = $1 THEN s.etag END,
            last_modified = CASE WHEN s.source_url = $1 THEN s.last_modified END
        WHERE (s.lease_until IS NULL OR s.lease_until <= now())
          AND (s.source_url <> $1 OR s.checked_at IS NULL OR s.checked_at <= now() - make_interval(secs => $2))
        RETURNING source_url, lease_until, etag, last_modified")
        .bind(url).bind(min_age.as_secs_f64()).bind(lease.as_secs_f64()).fetch_optional(pool).await?)
}

impl ClaimedCheck {
    pub async fn record_success(
        self,
        pool: &PgPool,
        etag: Option<&str>,
        modified: Option<&str>,
        sha: &str,
        text: &str,
    ) -> Result<()> {
        sqlx::query("UPDATE installation_update_state SET checked_at=now(), succeeded_at=now(),
            last_error=NULL, lease_until=NULL, etag=$3, last_modified=$4, changelog_sha256=$5, changelog_text=$6
            WHERE source_url=$1 AND lease_until=$2")
            .bind(self.source_url).bind(self.lease_until).bind(etag).bind(modified).bind(sha).bind(text).execute(pool).await?;
        Ok(())
    }

    pub async fn record_not_modified(
        self,
        pool: &PgPool,
        etag: Option<&str>,
        modified: Option<&str>,
    ) -> Result<()> {
        sqlx::query("UPDATE installation_update_state SET checked_at=now(), succeeded_at=now(),
            last_error=NULL, lease_until=NULL, etag=coalesce($3,etag), last_modified=coalesce($4,last_modified)
            WHERE source_url=$1 AND lease_until=$2")
            .bind(self.source_url).bind(self.lease_until).bind(etag).bind(modified).execute(pool).await?;
        Ok(())
    }

    pub async fn record_failure(self, pool: &PgPool, error: &str) -> Result<()> {
        sqlx::query("UPDATE installation_update_state SET checked_at=now(), lease_until=NULL, last_error=left($3,512)
            WHERE source_url=$1 AND lease_until=$2")
            .bind(self.source_url).bind(self.lease_until).bind(error).execute(pool).await?;
        Ok(())
    }
}
