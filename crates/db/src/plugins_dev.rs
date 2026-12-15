//! Mutable development builds are deliberately separate from package pins.
use crate::{
    PgPool, Result, Uuid,
    plugins::{self, Upload, Version},
};
use chrono::{DateTime, Utc};
use serde_json::Value;

#[derive(sqlx::FromRow)]
pub struct Link {
    pub root: String,
    pub installation: Uuid,
    pub package: String,
    pub path: String,
    pub component_path: String,
    pub extra_hosts: Vec<String>,
    pub approved_hosts: Vec<String>,
    pub digest: Vec<u8>,
    pub manifest: Value,
    pub last_built_at: DateTime<Utc>,
    pub last_checked_at: DateTime<Utc>,
    pub last_error: Option<String>,
    pub failed_digest: Option<Vec<u8>>,
}

pub async fn configure(pool: &PgPool, enabled: bool) -> Result<()> {
    sqlx::query("UPDATE plugin_dev_settings SET enabled=$1 WHERE enabled IS DISTINCT FROM $1")
        .bind(enabled)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list(pool: &PgPool, tenant: Uuid) -> Result<Vec<Link>> {
    Ok(sqlx::query_as("SELECT installation,package,root,path,component_path,extra_hosts,approved_hosts,digest,manifest,
        last_built_at,last_checked_at,last_error,failed_digest FROM plugin_dev_links WHERE tenant_id=$1 ORDER BY package")
        .bind(tenant).fetch_all(pool).await?)
}

pub async fn revisions(pool: &PgPool, tenant: Uuid) -> Result<Vec<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT package,encode(digest,'hex') || ':' || extract(epoch from last_built_at)::text
        FROM enabled_dev_plugins WHERE tenant_id=$1",
    )
    .bind(tenant)
    .fetch_all(pool)
    .await?)
}

pub async fn runtime_versions(pool: &PgPool, tenant: Uuid) -> Result<Vec<Version>> {
    let mut versions = plugins::list(pool, tenant).await?;
    versions.extend(sqlx::query_as::<_,Version>("SELECT installation,NULL::text signer,package,'dev'::text version,digest,kinds,
        ARRAY(SELECT jsonb_array_elements_text(manifest->'hosts')) requested_hosts,approved_hosts,
        allow_credential requests_credential,allow_credential,true enabled,NULL::jsonb provenance,credential_recipes,
        approved_types,coalesce((manifest->>'tenant_hosts')::boolean,false) tenant_hosts,hosts_from_credentials,
        coalesce(manifest->>'icon','') icon,icons FROM enabled_dev_plugins WHERE tenant_id=$1")
        .bind(tenant).fetch_all(pool).await?);
    Ok(versions)
}

pub async fn component(
    pool: &PgPool,
    tenant: Uuid,
    id: Uuid,
    digest: &[u8],
) -> Result<Option<Vec<u8>>> {
    Ok(sqlx::query_scalar("SELECT component FROM enabled_dev_plugins WHERE tenant_id=$1 AND installation=$2 AND digest=$3")
        .bind(tenant).bind(id).bind(digest).fetch_optional(pool).await?)
}

pub async fn unlink(pool: &PgPool, tenant: Uuid, package: &str) -> Result<bool> {
    Ok(
        sqlx::query("DELETE FROM plugin_dev_links WHERE tenant_id=$1 AND package=$2")
            .bind(tenant)
            .bind(package)
            .execute(pool)
            .await?
            .rows_affected()
            == 1,
    )
}

pub async fn checked(
    pool: &PgPool,
    tenant: Uuid,
    link: &Link,
    error: Option<&str>,
    digest: Option<&[u8]>,
) -> Result<()> {
    sqlx::query("UPDATE plugin_dev_links SET last_checked_at=clock_timestamp(),last_error=$4,failed_digest=$5
        WHERE tenant_id=$1 AND installation=$2 AND last_checked_at=$3")
        .bind(tenant).bind(link.installation).bind(link.last_checked_at).bind(error).bind(digest).execute(pool).await?;
    Ok(())
}

pub struct Build<'a> {
    pub upload: Upload<'a>,
    pub manifest: Value,
    pub root: &'a str,
    pub path: &'a str,
    pub component_path: &'a str,
    pub extra_hosts: &'a [String],
    pub actor: Option<Uuid>,
}

/// Serialize creates per tenant; fence reloads against unlink/relink and
/// concurrent compiles without holding a connection during compilation.
pub async fn publish(
    pool: &PgPool,
    tenant: Uuid,
    b: Build<'_>,
    previous: Option<&Link>,
) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let u = b.upload;
    let types = u.recipes.keys().collect::<Vec<_>>();
    if previous.is_none() {
        sqlx::query("SELECT id FROM tenants WHERE id=$1 FOR NO KEY UPDATE")
            .bind(tenant)
            .fetch_one(&mut *tx)
            .await?;
    }
    let result=sqlx::query(
        "INSERT INTO plugin_dev_links(tenant_id,package,root,path,component_path,manifest,digest,component,kinds,
            approved_hosts,extra_hosts,credential_recipes,approved_types,allow_credential,icons,created_by)
         SELECT $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16
         WHERE $17::uuid IS NULL
            OR EXISTS(SELECT FROM plugin_dev_links WHERE tenant_id=$1 AND installation=$17 AND last_checked_at=$18 FOR UPDATE)
         ON CONFLICT(tenant_id,package) DO UPDATE SET manifest=excluded.manifest,
            digest=excluded.digest,component=excluded.component,kinds=excluded.kinds,approved_hosts=excluded.approved_hosts,
            extra_hosts=excluded.extra_hosts,credential_recipes=excluded.credential_recipes,approved_types=excluded.approved_types,
            allow_credential=excluded.allow_credential,icons=excluded.icons,last_built_at=clock_timestamp(),
            last_checked_at=clock_timestamp(),last_error=NULL,failed_digest=NULL
         WHERE plugin_dev_links.installation=$17 AND plugin_dev_links.last_checked_at=$18")
        .bind(tenant).bind(u.package).bind(b.root).bind(b.path).bind(b.component_path).bind(b.manifest)
        .bind(u.digest).bind(u.component).bind(u.kinds).bind(u.hosts).bind(b.extra_hosts)
        .bind(sqlx::types::Json(&u.recipes)).bind(types).bind(u.credential).bind(u.icons).bind(b.actor)
        .bind(previous.map(|l|l.installation)).bind(previous.map(|l|l.last_checked_at))
        .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(result.rows_affected() == 1)
}

/// Hold the election lock on a dedicated, unpooled session. Dropping it
/// releases leadership, even on cancellation. Never reserve a pool slot
/// or hold a transaction open across Wasmtime compilation.
pub async fn elect_poller(pool: &PgPool) -> Result<Option<sqlx::PgConnection>> {
    use sqlx::Connection;
    let mut session = sqlx::PgConnection::connect_with(&pool.connect_options()).await?;
    let leader: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock(178,1)")
        .fetch_one(&mut session)
        .await?;
    Ok(leader.then_some(session))
}

pub async fn poll_tenants(session: &mut sqlx::PgConnection) -> Result<Vec<Uuid>> {
    Ok(sqlx::query_scalar("SELECT id FROM tenants WHERE EXISTS (SELECT FROM plugin_dev_links WHERE tenant_id=tenants.id)")
        .fetch_all(session).await?)
}
