use crate::api::pb::{self, GetUpdateStatusResponse as Status, UpdateCheckState as State};
use reqwest::{Client, StatusCode, header};
use sha2::{Digest, Sha256};
use std::{sync::RwLock, time::Duration};
use url::Url;
use wormation_app::changelog::{evaluate_updates, parse_all};
use wormation_db::{
    PgPool,
    update_check::{self, ClaimedCheck},
};

const LIMIT: usize = 2 * 1024 * 1024;
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone)]
pub struct Checker {
    url: Url,
    client: Client,
}

struct Snapshot {
    etag: Option<String>,
    modified: Option<String>,
    text: Option<String>,
}

impl Checker {
    pub fn new(enabled: bool, source: &str) -> anyhow::Result<Option<Self>> {
        if !enabled {
            return Ok(None);
        }
        let url = Url::parse(source)?;
        anyhow::ensure!(
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none(),
            "Update URL must use HTTP(S) without credentials"
        );
        if url.scheme() == "http" {
            tracing::warn!("Update checks use unencrypted HTTP");
        }
        let client = Client::builder()
            .user_agent("wormation-update-check")
            .no_gzip()
            .referer(false)
            .redirect(reqwest::redirect::Policy::limited(3))
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .build()?;
        Ok(Some(Self { url, client }))
    }

    pub async fn run(self, pool: PgPool, age: Duration) {
        tokio::time::sleep(Duration::from_secs(5)).await;
        loop {
            if self.check(&pool, age).await.is_err() {
                tracing::warn!("Could not persist update check");
            }
            tokio::time::sleep(Duration::from_secs(300)).await;
        }
    }

    pub async fn check(&self, pool: &PgPool, age: Duration) -> wormation_db::Result<()> {
        let Some(claim) =
            update_check::claim_due(pool, self.url.as_str(), age, Duration::from_secs(60)).await?
        else {
            return Ok(());
        };
        match self.fetch(&claim).await {
            Ok(Snapshot {
                etag,
                modified,
                text: Some(text),
            }) => {
                let sha = hex::encode(Sha256::digest(text.as_bytes()));
                claim
                    .record_success(pool, etag.as_deref(), modified.as_deref(), &sha, &text)
                    .await
            }
            Ok(snapshot) => {
                claim
                    .record_not_modified(
                        pool,
                        snapshot.etag.as_deref(),
                        snapshot.modified.as_deref(),
                    )
                    .await
            }
            Err(message) => claim.record_failure(pool, message).await,
        }
    }

    async fn fetch(&self, claim: &ClaimedCheck) -> Result<Snapshot, &'static str> {
        let mut request = self.client.get(self.url.clone());
        if let Some(tag) = &claim.etag {
            request = request.header(header::IF_NONE_MATCH, tag);
        }
        if let Some(date) = &claim.last_modified {
            request = request.header(header::IF_MODIFIED_SINCE, date);
        }
        let mut response = request
            .send()
            .await
            .map_err(|_| "Could not reach the changelog source")?;
        let value = |key| {
            response
                .headers()
                .get(key)?
                .to_str()
                .ok()
                .map(str::to_owned)
        };
        let mut snapshot = Snapshot {
            etag: value(header::ETAG),
            modified: value(header::LAST_MODIFIED),
            text: None,
        };
        match response.status() {
            StatusCode::NOT_MODIFIED if claim.etag.is_some() || claim.last_modified.is_some() => {
                return Ok(snapshot);
            }
            StatusCode::OK => (),
            _ => return Err("Unexpected HTTP status from changelog source"),
        }
        let mut bytes = vec![];
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "Could not read changelog")?
        {
            if chunk.len() > LIMIT - bytes.len() {
                return Err("Changelog exceeds 2 MiB");
            }
            bytes.extend_from_slice(&chunk);
        }
        let text = String::from_utf8(bytes).map_err(|_| "Changelog is not UTF-8")?;
        let releases = parse_all(&text);
        if releases.is_empty() {
            return Err("No valid releases in changelog");
        }
        // A security match repeats its section title for each item. Bound that
        // expansion before caching, and reject NULs that PostgreSQL text cannot store.
        let title_bytes: usize = releases
            .iter()
            .flat_map(|r| &r.sections)
            .map(|s| s.title.len().saturating_mul(s.items.len()))
            .sum();
        if text.contains('\0') || title_bytes > LIMIT {
            return Err("Invalid changelog content");
        }
        snapshot.text = Some(text);
        Ok(snapshot)
    }
}

fn evaluate(text: &str, installed: &str) -> Status {
    let Some(u) = evaluate_updates(text, installed) else {
        return Status {
            state: State::Error.into(),
            ..Default::default()
        };
    };
    let security = u.security_releases_behind > 0;
    Status {
        state: if security {
            State::SecurityUpdateAvailable
        } else if u.releases_behind > 0 {
            State::UpdateAvailable
        } else {
            State::UpToDate
        }
        .into(),
        releases_behind: u.releases_behind,
        security_releases_behind: u.security_releases_behind,
        has_security_updates: security,
        installed_version_yanked: u.installed_version_yanked,
        latest_version: u.latest_version,
        latest_release_date: u.latest_release_date,
        newer_releases_truncated: u.releases_behind as usize > u.newer_releases.len(),
        newer_releases: u
            .newer_releases
            .into_iter()
            .map(|(r, matches)| pb::UpdateRelease {
                version: r.version.to_string(),
                release_date: r.release_date,
                summary: r.summary,
                compare_url: r.compare_url,
                sections: r
                    .sections
                    .into_iter()
                    .map(|s| pb::ChangelogSection {
                        title: s.title,
                        items: s.items,
                    })
                    .collect(),
                has_security_changes: !matches.is_empty(),
                security_matches: matches
                    .into_iter()
                    .map(|m| pb::SecurityChangeMatch {
                        section_title: m.section_title,
                        item_text: m.item_text,
                        kind: if m.indicator.is_some() {
                            pb::SecurityMatchKind::AdvisoryOrKeyword
                        } else {
                            pb::SecurityMatchKind::SecuritySection
                        }
                        .into(),
                        indicator: m.indicator,
                    })
                    .collect(),
            })
            .collect(),
        ..Default::default()
    }
}

fn cached(sha: String, text: &str) -> Status {
    static SLOT: RwLock<Option<(String, Status)>> = RwLock::new(None);
    if let Some((key, value)) = SLOT.read().unwrap().as_ref()
        && key == &sha
    {
        return value.clone();
    }
    let result = evaluate(text, VERSION);
    *SLOT.write().unwrap() = Some((sha, result.clone()));
    result
}

pub async fn status(pool: &PgPool, checker: Option<&Checker>) -> wormation_db::Result<Status> {
    let mut result = Status::default();
    if let Some(checker) = checker {
        result.set_state(State::Pending);
        if let Some(row) = update_check::get(pool).await? {
            if let (Some(sha), Some(text)) = (row.changelog_sha256, row.changelog_text) {
                result = cached(sha, &text);
            } else if row.last_error.is_some() {
                result.set_state(State::Error);
            }
            result.checked_at = row.checked_at.map(|t| t.to_rfc3339());
            result.succeeded_at = row.succeeded_at.map(|t| t.to_rfc3339());
            result.last_error = row.last_error;
        }
        let mut url = checker.url.clone();
        url.set_query(None);
        url.set_fragment(None);
        result.source_url = url.into();
    } else {
        result.set_state(State::Disabled);
    }
    result.installed_version = VERSION.into();
    result.build_commit = option_env!("WORMATION_COMPILED_COMMIT").map(str::to_owned);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, http::HeaderMap, response::IntoResponse, routing::get};
    use std::sync::{Arc, Mutex};

    #[sqlx::test(migrator = "wormation_db::MIGRATOR")]
    #[ignore = "needs Postgres (just test-db)"]
    async fn private_conditional_fetch_and_stale_status(pool: PgPool) {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        let app = Router::new().route(
            "/",
            get(move |headers: HeaderMap| async move {
                let mut list = seen.lock().unwrap();
                list.push(headers);
                match list.len() {
                    1 => (
                        [
                            (header::ETAG, "\"one\""),
                            (header::LAST_MODIFIED, "Tue, 01 Dec 2026 10:00:00 GMT"),
                        ],
                        "## 99.0.0\n### Security\n- fixed",
                    )
                        .into_response(),
                    2 => StatusCode::NOT_MODIFIED.into_response(),
                    3 => "x".repeat(LIMIT + 1).into_response(),
                    4 => "## [Unreleased]".into_response(),
                    _ => "".into_response(),
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "http://{}/?secret=yes#private",
            listener.local_addr().unwrap()
        );
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let disabled = Checker::new(false, &url).unwrap();
        assert_eq!(
            status(&pool, disabled.as_ref()).await.unwrap().state(),
            State::Disabled
        );
        assert!(requests.lock().unwrap().is_empty());
        let checker = Checker::new(true, &url).unwrap().unwrap();
        assert_eq!(
            status(&pool, Some(&checker)).await.unwrap().state(),
            State::Pending
        );
        for error in [
            None,
            None,
            Some("2 MiB"),
            Some("No valid"),
            Some("No valid"),
        ] {
            checker.check(&pool, Duration::ZERO).await.unwrap();
            let result = status(&pool, Some(&checker)).await.unwrap();
            assert_eq!(result.state(), State::SecurityUpdateAvailable);
            assert!(result.succeeded_at.is_some() && !result.source_url.contains(['?', '#']));
            assert_eq!(result.last_error.is_some(), error.is_some());
            if let Some(expected) = error {
                assert!(result.last_error.unwrap().contains(expected));
            }
        }
        let row = update_check::get(&pool).await.unwrap().unwrap();
        assert_eq!(
            evaluate(&row.changelog_text.unwrap(), "99.0.0").state(),
            State::UpToDate
        );
        let list = requests.lock().unwrap();
        assert_eq!(list.len(), 5);
        assert_eq!(list[1][header::IF_NONE_MATCH], "\"one\"");
        assert!(list[1].contains_key(header::IF_MODIFIED_SINCE));
        for headers in list.iter() {
            assert_eq!(headers[header::USER_AGENT], "wormation-update-check");
            assert!(headers.keys().all(|h| matches!(
                h.as_str(),
                "user-agent" | "host" | "accept" | "if-none-match" | "if-modified-since"
            )));
        }
        task.abort();
    }

    #[test]
    fn invalid_sources() {
        for source in ["ftp://host/file", "https://user:pass@host/", "bad"] {
            assert!(Checker::new(true, source).is_err());
        }
    }
}
