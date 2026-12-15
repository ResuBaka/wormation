use crate::{Error, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use wormation_credentials::plugin::{Destinations, approved_origin};
use wormation_db::{PgPool, Uuid, plugin_links, plugins, team, workers};

#[derive(Deserialize, JsonSchema)]
pub struct Preview {
    pub package: String,
    pub version: String,
    pub after: Option<String>,
}

#[derive(Serialize)]
pub struct Page {
    pub candidates: Vec<plugin_links::Candidate>,
    pub installation: Uuid,
    pub signer: Option<String>,
    pub next: Option<Uuid>,
}

pub async fn preview(pool: &PgPool, tenant: Uuid, input: Preview) -> Result<Page> {
    let version = plugins::list(pool, tenant)
        .await?
        .into_iter()
        .find(|v| v.package == input.package && v.version == input.version)
        .ok_or(Error::NotFound("plugin version"))?;
    let after = input
        .after
        .map(|id| {
            id.parse()
                .map_err(|_| Error::Invalid("invalid cursor".into()))
        })
        .transpose()?;
    let mut db = pool.acquire().await?;
    let mut candidates = plugin_links::candidates(&mut db, tenant, &version, after, None).await?;
    let next = (candidates.len() > 50).then(|| candidates[49].id);
    candidates.truncate(50);
    Ok(Page {
        candidates,
        installation: version.installation,
        signer: version.signer,
        next,
    })
}

#[derive(Deserialize, JsonSchema)]
pub struct Change {
    pub id: String,
    pub target_type: String,
    pub grant: bool,
    pub revision: String,
}

#[derive(Deserialize, JsonSchema)]
pub struct Review {
    pub installation: String,
    pub acknowledge_unsigned: bool,
    pub changes: Vec<Change>,
}

/// gRPC may approve capabilities and links together. MCP can only change
/// links on an already reviewed installation, never widen its host grants.
pub async fn apply(
    pool: &PgPool,
    tenant: Uuid,
    actor: Option<Uuid>,
    mut review: Review,
    activation: Option<plugins::Activation<'_>>,
) -> Result<plugins::Version> {
    if review.changes.len() > 100 || (activation.is_none() && review.changes.is_empty()) {
        return Err(Error::Invalid("select up to 100 credentials".into()));
    }
    if review.changes.iter().any(|change| change.grant)
        && !workers::supports(pool, workers::PLUGIN_REUSE).await?
    {
        return Err(Error::Conflict(
            "start a worker and upgrade all live workers before sharing credentials",
        ));
    }
    let mut tx = pool.begin().await?;
    let version = if let Some(update) = activation {
        plugins::activate_in(&mut *tx, tenant, update).await?
    } else {
        plugins::lock(&mut tx, tenant, &review.installation).await?
    }
    .ok_or(Error::Conflict(
        "plugin not installed or capability not requested",
    ))?;
    if !review.changes.is_empty() && review.installation != version.installation.to_string() {
        return Err(Error::Conflict("installation changed; reload capabilities"));
    }
    review.changes.sort_by(|a, b| a.id.cmp(&b.id));
    for change in review.changes {
        let id = change
            .id
            .parse()
            .map_err(|_| Error::Invalid("invalid credential ID".into()))?;
        let candidate = plugin_links::candidates(&mut tx, tenant, &version, None, Some(id))
            .await?
            .pop()
            .ok_or(Error::NotFound("credential candidate"))?;
        if candidate.target_type != change.target_type
            || (change.grant && !candidate.reason.is_empty())
        {
            return Err(Error::Conflict("incompatible plugin credential"));
        }
        if change.grant == candidate.linked {
            continue;
        }
        if change.revision != candidate.revision {
            return Err(Error::Conflict("credential changed; reload capabilities"));
        }
        if change.grant {
            if version.signer.is_none() && !review.acknowledge_unsigned {
                return Err(Error::Conflict(
                    "confirm the unsigned plugin before sharing",
                ));
            }
            let destinations = Destinations {
                hosts: &version.approved_hosts,
                from_credentials: version.hosts_from_credentials,
            };
            if !version.enabled
                || !version.approved_types.contains(&change.target_type)
                || approved_origin(&candidate.origin, destinations).is_none()
            {
                return Err(Error::Conflict(
                    "enable the version and approve the credential type and destination",
                ));
            }
            sqlx::query("INSERT INTO plugin_credential_links(tenant_id,credential_id,installation,recipe,actor)
                VALUES ($1,$2,$3,$4,$5) ON CONFLICT (tenant_id,credential_id,installation)
                DO UPDATE SET granted_at=clock_timestamp(),revoked_at=NULL,actor=excluded.actor").bind(tenant).bind(id).bind(version.installation).bind(&change.target_type)
                .bind(actor).execute(&mut *tx).await?;
        } else {
            sqlx::query("UPDATE plugin_credential_links SET revoked_at=clock_timestamp() WHERE tenant_id=$1 AND credential_id=$2 AND installation=$3")
                .bind(tenant).bind(id).bind(version.installation).execute(&mut *tx).await?;
        }
        let action = if change.grant {
            "plugin.credential.grant"
        } else {
            "plugin.credential.revoke"
        };
        let details = serde_json::json!({
            "package":version.package,"version":version.version,
            "installation":version.installation,"recipe":change.target_type
        });
        team::audit(&mut *tx, tenant, actor, action, Some(id), &details).await?;
    }
    tx.commit().await?;
    Ok(version)
}
