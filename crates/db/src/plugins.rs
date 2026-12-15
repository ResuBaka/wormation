use crate::{PgPool, Result, Uuid};
use wormation_credentials::plugin::Recipe;
pub type Recipes = std::collections::BTreeMap<String, Recipe>;

const MAX_PACKAGES: i64 = 16;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Version {
    #[sqlx(json)]
    pub credential_recipes: Recipes,
    pub approved_types: Vec<String>,
    pub provenance: Option<serde_json::Value>,
    pub package: String,
    pub version: String,
    pub digest: Vec<u8>,
    pub kinds: Vec<String>,
    pub requested_hosts: Vec<String>,
    pub approved_hosts: Vec<String>,
    pub requests_credential: bool,
    pub allow_credential: bool,
    pub enabled: bool,
    /// Administrators may approve hosts beyond `requested_hosts`.
    pub tenant_hosts: bool,
    /// Credentials of origin-less types may point to any public origin.
    pub hosts_from_credentials: bool,
    /// Package icon: a built-in icon name or `plugin:<name>`; empty if unset.
    pub icon: String,
    /// Validated glyph trees by icon name (plan 179).
    pub icons: serde_json::Value,
}

macro_rules! columns {
    () => {
        "package, version, digest, kinds, requested_hosts, approved_hosts,
         requests_credential, allow_credential, enabled, provenance, credential_recipes, approved_types,
         tenant_hosts, hosts_from_credentials, icon, icons"
    };
}

/// SQL condition on a recipe `r.value` and a host array: a fixed origin must be
/// on an approved host; a credential-supplied origin needs at least one host,
/// unless the version takes its hosts from credentials.
macro_rules! granted_origin {
    ($hosts:literal) => {
        concat!(
            "(CASE WHEN r.value->'definition' ? 'origin'
               THEN r.value->'definition'->>'origin' = ANY(SELECT 'https://' || h FROM unnest(",
            $hosts,
            ") h)
               ELSE cardinality(",
            $hosts,
            ") > 0 OR hosts_from_credentials END)"
        )
    };
}

pub async fn list(pool: &PgPool, tenant: Uuid) -> Result<Vec<Version>> {
    Ok(sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM plugin_versions WHERE tenant_id = $1 ORDER BY package, version"
    ))
    .bind(tenant)
    .fetch_all(pool)
    .await?)
}

pub async fn component(
    pool: &PgPool,
    tenant: Uuid,
    package: &str,
    version: &str,
    digest: &[u8],
) -> Result<Option<Vec<u8>>> {
    Ok(sqlx::query_scalar(
        "SELECT component FROM plugin_versions
         WHERE tenant_id = $1 AND package = $2 AND version = $3 AND digest = $4 AND enabled",
    )
    .bind(tenant)
    .bind(package)
    .bind(version)
    .bind(digest)
    .fetch_optional(pool)
    .await?)
}

pub struct Upload<'a> {
    pub recipes: Recipes,
    pub package: &'a str,
    pub version: &'a str,
    pub digest: &'a [u8],
    pub kinds: &'a [String],
    pub hosts: &'a [String],
    pub tenant_hosts: bool,
    pub hosts_from_credentials: bool,
    pub credential: bool,
    pub component: &'a [u8],
    pub icon: &'a str,
    pub icons: serde_json::Value,
}

pub enum UploadResult {
    Installed(Box<Version>),
    Limit,
    Conflict,
}

pub async fn upload(pool: &PgPool, tenant: Uuid, manifest: Upload<'_>) -> Result<UploadResult> {
    let mut tx = pool.begin().await?;
    let result = upload_in(&mut tx, tenant, manifest).await?;
    tx.commit().await?;
    Ok(result)
}

pub async fn install(
    db: &mut sqlx::PgConnection,
    tenant: Uuid,
    manifest: Upload<'_>,
    hash: &[u8],
    provenance: Option<&serde_json::Value>,
) -> Result<UploadResult> {
    let mut result = upload_in(db, tenant, manifest).await?;
    if let UploadResult::Installed(row) = &mut result {
        sqlx::query("UPDATE plugin_versions SET provenance=$4,manifest_hash=$5 WHERE tenant_id=$1 AND package=$2 AND version=$3")
            .bind(tenant).bind(&row.package).bind(&row.version).bind(provenance).bind(hash).execute(db).await?;
        row.provenance = provenance.cloned();
    }
    Ok(result)
}

async fn upload_in(
    tx: &mut sqlx::PgConnection,
    tenant: Uuid,
    manifest: Upload<'_>,
) -> Result<UploadResult> {
    sqlx::query("SELECT id FROM tenants WHERE id = $1 FOR NO KEY UPDATE")
        .bind(tenant)
        .fetch_one(&mut *tx)
        .await?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM plugin_versions WHERE tenant_id = $1 AND package = $2 AND version = $3)",
    ).bind(tenant).bind(manifest.package).bind(manifest.version).fetch_one(&mut *tx).await?;
    if exists {
        return Ok(UploadResult::Conflict);
    }
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM plugin_versions WHERE tenant_id = $1")
            .bind(tenant)
            .fetch_one(&mut *tx)
            .await?;
    if count >= MAX_PACKAGES {
        return Ok(UploadResult::Limit);
    }
    let installed = sqlx::query_as(concat!(
        "INSERT INTO plugin_versions (tenant_id, package, version, digest, kinds,
                 requested_hosts, requests_credential, component, credential_recipes, tenant_hosts,
                 hosts_from_credentials, icon, icons)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) RETURNING ",
        columns!()
    ))
    .bind(tenant)
    .bind(manifest.package)
    .bind(manifest.version)
    .bind(manifest.digest)
    .bind(manifest.kinds)
    .bind(manifest.hosts)
    .bind(manifest.credential)
    .bind(manifest.component)
    .bind(sqlx::types::Json(manifest.recipes))
    .bind(manifest.tenant_hosts)
    .bind(manifest.hosts_from_credentials)
    .bind(manifest.icon)
    .bind(manifest.icons)
    .fetch_one(&mut *tx)
    .await?;
    Ok(UploadResult::Installed(Box::new(installed)))
}

pub struct Activation<'a> {
    pub approved_types: &'a [String],
    pub package: &'a str,
    pub version: &'a str,
    pub enabled: bool,
    pub hosts: &'a [String],
    pub credential: bool,
}

pub async fn activate(
    pool: &PgPool,
    tenant: Uuid,
    update: Activation<'_>,
) -> Result<Option<Version>> {
    Ok(sqlx::query_as(concat!(
        "UPDATE plugin_versions SET enabled = $4, approved_hosts = $5, allow_credential = $6, approved_types = $7
         WHERE tenant_id = $1 AND package = $2 AND version = $3
           AND credential_recipes ?& $7 AND cardinality($7) <= 16 AND cardinality($5) <= 32
           AND NOT EXISTS (SELECT FROM jsonb_each(credential_recipes) r
              WHERE r.key = ANY($7) AND NOT ",
        granted_origin!("$5::text[]"),
        ")
           AND (tenant_hosts OR $5 <@ requested_hosts) AND (NOT $6 OR requests_credential) RETURNING ",
        columns!()
    ))
    .bind(tenant)
    .bind(update.package)
    .bind(update.version)
    .bind(update.enabled)
    .bind(update.hosts)
    .bind(update.credential)
    .bind(update.approved_types)
    .fetch_optional(pool)
    .await?)
}

/// Remove inactive installations only. Snapshots include the component digest
/// in each qualified kind, so a reinstall cannot replace a pinned implementation.
pub async fn delete(pool: &PgPool, tenant: Uuid, package: &str, version: &str) -> Result<bool> {
    let result = sqlx::query(
        "DELETE FROM plugin_versions WHERE tenant_id = $1 AND package = $2 AND version = $3 AND NOT enabled
         AND NOT EXISTS (SELECT FROM credentials c WHERE c.tenant_id = $1 AND plugin_versions.credential_recipes ? c.type)
         AND NOT EXISTS (SELECT FROM node_behavior_references($1) ref WHERE ref.kind = ANY(plugin_versions.kinds))",
    ).bind(tenant).bind(package).bind(version).execute(pool).await?;
    Ok(result.rows_affected() != 0)
}

/// A usable plugin credential type and the version's current host grant.
#[derive(Debug, Clone)]
pub struct Grant {
    pub recipe: Recipe,
    pub approved_hosts: Vec<String>,
    pub hosts_from_credentials: bool,
}

impl Grant {
    pub fn destinations(&self) -> wormation_credentials::plugin::Destinations<'_> {
        wormation_credentials::plugin::Destinations {
            hosts: &self.approved_hosts,
            from_credentials: self.hosts_from_credentials,
        }
    }
}

pub async fn granted_recipe(pool: &PgPool, tenant: Uuid, id: &str) -> Result<Option<Grant>> {
    let row: Option<(sqlx::types::Json<Recipe>, Vec<String>, bool)> = sqlx::query_as(concat!(
        "SELECT r.value, approved_hosts, hosts_from_credentials FROM plugin_versions,
                LATERAL (SELECT credential_recipes -> $2::text AS value) r
         WHERE tenant_id=$1 AND enabled AND $2 = ANY(approved_types) AND ",
        granted_origin!("approved_hosts")
    ))
    .bind(tenant)
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(
        row.map(|(recipe, approved_hosts, hosts_from_credentials)| Grant {
            recipe: recipe.0,
            approved_hosts,
            hosts_from_credentials,
        }),
    )
}
