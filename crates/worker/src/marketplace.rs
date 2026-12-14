use crate::credential_resolver::{Resolver, Services};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Duration};
use wormation_app::{
    git::plugin::Remote,
    marketplace::{self, Listing, Task},
};
use wormation_credentials::{CredentialResolver, OpenKey};
use wormation_db::{
    PgPool,
    marketplace::{self as jobs, Claim},
    plugins,
};
use wormation_plugin_host::{installer::Package, tenant::Catalog};

pub async fn run(
    pool: PgPool,
    catalog: Catalog,
    key: Option<Arc<OpenKey>>,
    services: Arc<Services>,
) {
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
        let claim = match jobs::claim(&pool).await {
            Ok(Some(job)) => job,
            Ok(None) => continue,
            Err(_) => {
                tracing::warn!("plugin fetch queue unavailable");
                continue;
            }
        };
        let result = tokio::time::timeout(
            Duration::from_secs(60),
            execute(&pool, &catalog, key.as_deref(), &services, &claim),
        )
        .await;
        let (data, bytes, failure) = match result {
            Ok(Ok((result, bytes))) => (Some(result), bytes, None),
            Err(_) => (
                None,
                None,
                Some("Fetch exceeded 60 seconds. Check repository size and retry.".into()),
            ),
            Ok(Err(err)) => {
                // Never reflect URLs, remote error bodies or credential failures.
                let retry = err
                    .chain()
                    .map(|cause| cause.to_string())
                    .find(|message| message.starts_with("GitHub rate limit. Retry in "));
                let message = if claim.source_id.is_none()
                    && let Some(message) = retry
                {
                    message
                } else if err.to_string() == "validation" {
                    "Check tag, package ID, manifest, trusted signature and component exports. Publish a real bundle, not Git LFS.".into()
                } else if err.to_string() == "selection" {
                    "Selection changed or unavailable. Refresh versions, check the tag and release asset or dist/plugin.wormation-plugin.".into()
                } else {
                    "Source unavailable. Check HTTPS origin, read credential, repository visibility and transfer limits.".into()
                };
                (None, None, Some(message))
            }
        };
        if jobs::finish(&pool, &claim, data, bytes.as_deref(), failure.as_deref())
            .await
            .is_err()
        {
            tracing::warn!("could not finish plugin fetch");
        }
    }
}

async fn execute(
    pool: &PgPool,
    catalog: &Catalog,
    key: Option<&OpenKey>,
    services: &Services,
    c: &Claim,
) -> Result<(Value, Option<Vec<u8>>)> {
    let task: Task = serde_json::from_value(c.request.clone())?;
    let source = if let Some(id) = c.source_id {
        Some(
            jobs::sources(pool, c.tenant_id)
                .await?
                .into_iter()
                .find(|s| s.id == id && Some(s.revision) == c.source_revision)
                .context("source changed")?,
        )
    } else {
        None
    };
    let endpoint = match (&task, &source) {
        (Task::Test { url, credential }, None) => Some((url, *credential)),
        (_, Some(s)) => Some((&s.repository, s.credential_id)),
        _ => None,
    };
    let credential = if let Some((_, Some(id))) = endpoint {
        Some(
            Resolver {
                pool,
                tenant: c.tenant_id,
                key,
                services,
            }
            .resolve(id)
            .await?,
        )
    } else {
        None
    };
    let mut git = if let Some((url, _)) = endpoint {
        Some(Remote::open(url, credential.as_ref()).await?)
    } else {
        None
    };
    let mut listing: Listing = match task {
        Task::Github {
            repository,
            id,
            prerelease,
            page,
        } => marketplace::releases(&repository, id, prerelease, page).await?,
        Task::Git { prerelease, page } => {
            git.as_mut()
                .context("missing Git source")?
                .list(
                    &source.as_ref().context("missing source")?.package,
                    prerelease,
                    page,
                )
                .await?
        }
        Task::Test { .. } => {
            git.as_mut()
                .context("missing Git source")?
                .list("", false, 0)
                .await?;
            return Ok((json!({"tested":true}), None));
        }
        Task::Preview(release) => {
            let bytes = if let Some(remote) = git.as_mut() {
                ensure!(
                    release.repository_id == 0
                        && source
                            .as_ref()
                            .is_some_and(|s| s.package == release.package),
                    "selection"
                );
                remote.bundle(&release).await.context("selection")?
            } else {
                marketplace::download(&release).await.context("selection")?
            };
            let package = Package::from_bundle(catalog, &bytes, &release.package, &release.tag)
                .await
                .context("validation")?;
            let preview = json!({"release":release,"bundle":hex::encode(Sha256::digest(&bytes)),
                "package":package.summary(),"source":c.source_id,"transport":if git.is_some(){"git"}else{"github"}});
            return Ok((preview, Some(bytes)));
        }
    };
    for installed in plugins::list(pool, c.tenant_id).await? {
        if let Some(old) = installed
            .provenance
            .and_then(|v| serde_json::from_value::<marketplace::Release>(v["release"].clone()).ok())
            && listing
                .releases
                .iter()
                .any(|r| r.repository == old.repository && r.tag == old.tag && *r != old)
        {
            listing.warnings.push(format!(
                "Source drift: {} {} changed upstream. Installed bytes are unchanged.",
                installed.package, installed.version
            ));
        }
    }
    Ok((serde_json::to_value(listing)?, None))
}
