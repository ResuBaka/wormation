use std::time::Duration;

use serde::Serialize;
use wormation_db::{PgPool, Uuid, search};

pub use search::{Hit, Kind};

const DEADLINE: Duration = Duration::from_millis(500);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("search terms must be at most 160 UTF-8 bytes and contain no NUL characters")]
    InvalidQuery,
    #[error("permission does not allow tenant search")]
    Forbidden,
    #[error("Search timed out. Try again.")]
    Timeout,
    #[error("Search could not be completed. Try again.")]
    Database,
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        if let sqlx::Error::Database(database) = &error
            && database.code().as_deref() == Some("57014")
        {
            return Self::Timeout;
        }
        // Do not log a database message that might contain user input.
        tracing::error!("tenant search database operation failed");
        Self::Database
    }
}

#[derive(Debug, Serialize)]
pub struct Group {
    pub kind: Kind,
    pub results: Vec<Hit>,
    pub has_more: bool,
}

pub async fn find(
    pool: &PgPool,
    tenant: Uuid,
    allowed: &[Kind],
    package_members: bool,
    query: &str,
    kind: Option<Kind>,
) -> Result<Vec<Group>, Error> {
    if allowed.is_empty() {
        return Err(Error::Forbidden);
    }
    let term = query.trim();
    if term.len() > 160 || term.contains('\0') {
        return Err(Error::InvalidQuery);
    }
    let length = term.chars().count();
    let id = term.parse::<Uuid>().ok();
    let kinds = allowed.iter().copied().filter(|candidate| {
        kind.is_none_or(|selected| selected == *candidate)
            && (*candidate != Kind::Execution || id.is_some())
    });
    if length < 2 || kinds.clone().next().is_none() {
        return Ok(Vec::new());
    }
    let limit = if kind.is_some() { 20 } else { 5 };
    tokio::time::timeout(DEADLINE, async {
        let mut tx = pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SET LOCAL statement_timeout = '500ms'")
            .execute(&mut *tx)
            .await?;
        let mut groups = Vec::new();
        for kind in kinds {
            let mut results = match kind {
                Kind::Execution => {
                    let Some(id) = id else { continue };
                    search::execution(&mut tx, tenant, id, package_members)
                        .await?
                        .into_iter()
                        .collect()
                }
                _ => search::named(&mut tx, tenant, kind, term, id, length >= 3, limit + 1).await?,
            };
            if !results.is_empty() {
                let has_more = results.len() > limit as usize;
                results.truncate(limit as usize);
                groups.push(Group {
                    kind,
                    results,
                    has_more,
                });
            }
        }
        tx.commit().await?;
        Ok(groups)
    })
    .await
    .map_err(|_| Error::Timeout)?
}
