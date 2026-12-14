use super::parse_id;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tonic::{Request, Response, Status};
use wormation_app::marketplace::{self, Listing, Release, Task};
use wormation_auth::Scope;
use wormation_db::{Uuid, marketplace as jobs, plugins, team};
use wormation_plugin_host::installer::Package;

use super::{
    db_err,
    pb::{self, plugin_service_server::PluginService},
};
use crate::{AppState, auth};

pub struct PluginApi(AppState);

impl PluginApi {
    pub fn new(state: AppState) -> Self {
        Self(state)
    }
}

fn to_pb(version: plugins::Version) -> pb::PluginVersion {
    pb::PluginVersion {
        origin: version.provenance.as_ref().map(origin),
        package: version.package,
        version: version.version,
        digest: hex::encode(version.digest),
        kinds: version.kinds,
        requested_hosts: version.requested_hosts,
        approved_hosts: version.approved_hosts,
        requests_credential: version.requests_credential,
        allow_credential: version.allow_credential,
        enabled: version.enabled,
    }
}

fn origin(value: &Value) -> pb::PluginOrigin {
    let r = &value["release"];
    pb::PluginOrigin {
        repository: r["repository"].as_str().unwrap_or_default().into(),
        repository_id: r["repository_id"].as_u64().unwrap_or_default(),
        release_id: r["release_id"].as_u64().unwrap_or_default(),
        asset_id: r["asset_id"].as_u64().unwrap_or_default(),
        tag: r["tag"].as_str().unwrap_or_default().into(),
        commit: r["commit"].as_str().unwrap_or_default().into(),
        bundle_digest: value["bundle"].as_str().unwrap_or_default().into(),
        source_id: value["source"].as_str().unwrap_or_default().into(),
        signed: value["package"]["signed"] == true,
        transport: value["transport"].as_str().unwrap_or_default().into(),
    }
}

fn caller<T>(req: &Request<T>) -> Result<(Uuid, Uuid), Status> {
    Ok((
        auth::require_scope(req, Scope::Admin)?.tenant_id,
        auth::session_user(req)?,
    ))
}

fn missing() -> Status {
    Status::not_found("Source or preview missing, changed or expired. Refresh versions.")
}

async fn source(
    state: &AppState,
    tenant: Uuid,
    input: pb::PluginSource,
) -> Result<jobs::Source, Status> {
    let url = wormation_app::git::repository(&input.repository).map_err(super::app_err)?;
    let credential_id = if input.credential_id.is_empty() {
        None
    } else {
        let credential = parse_id(&input.credential_id)?;
        let metadata = wormation_db::credentials::get(
            &state.pool,
            wormation_credentials::Address { tenant, credential },
        )
        .await
        .map_err(db_err)?
        .ok_or_else(missing)?;
        if metadata.kind != "httpBasic"
            || metadata
                .public_meta
                .get("origin")
                .and_then(|v| reqwest::Url::parse(v).ok())
                .is_none_or(|o| o.origin() != url.origin())
        {
            return Err(Status::invalid_argument(
                "Select an HTTP Basic credential bound to the exact Git origin",
            ));
        }
        Some(credential)
    };
    if input.name.trim().is_empty()
        || input.name.len() > 100
        || !marketplace::identifier(&input.package)
    {
        return Err(Status::invalid_argument(
            "Provide a source name and expected package ID",
        ));
    }
    Ok(jobs::Source {
        id: if input.revision == 0 {
            Uuid::nil()
        } else {
            parse_id(&input.id)?
        },
        name: input.name.trim().into(),
        repository: url.as_str().trim_end_matches('/').into(),
        package: input.package,
        revision: input.revision,
        credential_id,
    })
}

fn changed(previous: &Value, next: &Value) -> bool {
    let a = &previous["release"];
    let b = &next["release"];
    a["repository"] != b["repository"] || a["repository_id"] != b["repository_id"]
}

fn preview(value: &Value) -> Result<pb::PluginVersion, Status> {
    let r: Release = serde_json::from_value(value["release"].clone()).map_err(|_| missing())?;
    let package = &value["package"];
    Ok(pb::PluginVersion {
        package: r.package,
        version: r.tag[1..].into(),
        digest: package["component"].as_str().ok_or_else(missing)?.into(),
        kinds: serde_json::from_value(package["kinds"].clone()).map_err(|_| missing())?,
        requested_hosts: serde_json::from_value(package["hosts"].clone()).map_err(|_| missing())?,
        requests_credential: package["credential"] == true,
        origin: Some(origin(value)),
        ..Default::default()
    })
}

fn installed(result: plugins::UploadResult) -> Result<pb::PluginVersion, Status> {
    match result {
        plugins::UploadResult::Installed(version) => Ok(to_pb(version)),
        plugins::UploadResult::Limit => Err(Status::resource_exhausted(
            "tenant can store up to 16 plugin versions",
        )),
        plugins::UploadResult::Conflict => Err(Status::already_exists(
            "this package version is already installed",
        )),
    }
}

#[tonic::async_trait]
impl PluginService for PluginApi {
    async fn search_plugins(
        &self,
        req: Request<pb::SearchPluginsRequest>,
    ) -> Result<Response<pb::SearchPluginsResponse>, Status> {
        let (tenant, _) = caller(&req)?;
        let input = req.into_inner();
        let page = marketplace::search(input.query.trim(), input.page)
            .await
            .map_err(|e| {
                let msg = e.to_string();
                if msg.starts_with("GitHub rate limit") {
                    Status::resource_exhausted(msg)
                } else if msg.starts_with("Use literal") || msg.starts_with("Public plugin") {
                    Status::invalid_argument(msg)
                } else {
                    Status::unavailable("GitHub search is unavailable. Try again later.")
                }
            })?;
        let versions = plugins::list(&self.0.pool, tenant).await.map_err(db_err)?;
        Ok(Response::new(pb::SearchPluginsResponse {
            partial: page.partial,
            more: page.more,
            repositories: page
                .repos
                .into_iter()
                .map(|(id, name, description)| pb::PluginRepository {
                    id,
                    name,
                    description,
                    installed: versions.iter().any(|v| {
                        v.provenance
                            .as_ref()
                            .is_some_and(|p| p["release"]["repository_id"] == id)
                    }),
                })
                .collect(),
        }))
    }

    async fn list_plugin_sources(
        &self,
        req: Request<pb::ListPluginSourcesRequest>,
    ) -> Result<Response<pb::ListPluginSourcesResponse>, Status> {
        let (tenant, _) = caller(&req)?;
        let sources = jobs::sources(&self.0.pool, tenant).await.map_err(db_err)?;
        Ok(Response::new(pb::ListPluginSourcesResponse {
            discovery_enabled: marketplace::public_enabled(),
            sources: sources
                .into_iter()
                .map(|s| pb::PluginSource {
                    id: s.id.to_string(),
                    name: s.name,
                    package: s.package,
                    repository: s.repository,
                    revision: s.revision,
                    credential_id: s.credential_id.map(|c| c.to_string()).unwrap_or_default(),
                })
                .collect(),
        }))
    }

    async fn save_plugin_source(
        &self,
        req: Request<pb::SavePluginSourceRequest>,
    ) -> Result<Response<pb::SavePluginSourceResponse>, Status> {
        let (tenant, actor) = caller(&req)?;
        let item = source(
            &self.0,
            tenant,
            req.into_inner().source.ok_or_else(missing)?,
        )
        .await?;
        let id = jobs::save(&self.0.pool, tenant, actor, &item)
            .await
            .map_err(|e| {
                if e.is_unique_violation() {
                    Status::already_exists("Source name or repository is already registered")
                } else {
                    db_err(e)
                }
            })?
            .ok_or_else(missing)?;
        Ok(Response::new(pb::SavePluginSourceResponse {
            id: id.to_string(),
        }))
    }

    async fn remove_plugin_source(
        &self,
        req: Request<pb::RemovePluginSourceRequest>,
    ) -> Result<Response<pb::RemovePluginSourceResponse>, Status> {
        let (tenant, actor) = caller(&req)?;
        if !jobs::remove(&self.0.pool, tenant, actor, parse_id(&req.get_ref().id)?)
            .await
            .map_err(db_err)?
        {
            return Err(missing());
        }
        Ok(Response::new(pb::RemovePluginSourceResponse {}))
    }

    async fn fetch_plugin(
        &self,
        req: Request<pb::FetchPluginRequest>,
    ) -> Result<Response<pb::FetchPluginResponse>, Status> {
        use pb::fetch_plugin_request::Target;
        let (tenant, actor) = caller(&req)?;
        let input = req.into_inner();
        let (page, prerelease) = (input.page, input.prerelease);
        if page >= 1000 {
            return Err(Status::invalid_argument("Too many pages"));
        }
        let (src, task) = match input.target.ok_or_else(missing)? {
            Target::Github(repo) => {
                if !marketplace::public_enabled()
                    || !marketplace::repo_name(&repo.name)
                    || repo.id == 0
                {
                    return Err(missing());
                }
                (
                    None,
                    Task::Github {
                        repository: repo.name,
                        id: repo.id,
                        prerelease,
                        page,
                    },
                )
            }
            Target::SourceId(id) => {
                let id = parse_id(&id)?;
                let item = jobs::sources(&self.0.pool, tenant)
                    .await
                    .map_err(db_err)?
                    .into_iter()
                    .find(|s| s.id == id)
                    .ok_or_else(missing)?;
                (Some((id, item.revision)), Task::Git { prerelease, page })
            }
            Target::Test(item) => {
                let item = source(&self.0, tenant, item).await?;
                (
                    None,
                    Task::Test {
                        url: item.repository,
                        credential: item.credential_id,
                    },
                )
            }
            Target::Preview(selection) => {
                let job = jobs::job(
                    &self.0.pool,
                    tenant,
                    actor,
                    parse_id(&selection.listing_id)?,
                )
                .await
                .map_err(db_err)?
                .ok_or_else(missing)?;
                let listing: Listing = serde_json::from_value(job.result.ok_or_else(missing)?)
                    .map_err(|_| missing())?;
                let release = listing
                    .releases
                    .into_iter()
                    .nth(selection.index as usize)
                    .ok_or_else(missing)?;
                (
                    job.source_id.zip(job.source_revision),
                    Task::Preview(release),
                )
            }
        };
        let id = jobs::enqueue(&self.0.pool, tenant, actor, src, json!(task))
            .await
            .map_err(db_err)?
            .ok_or_else(|| {
                Status::resource_exhausted("Fetch queue full or source changed; refresh and retry")
            })?;
        Ok(Response::new(pb::FetchPluginResponse {
            id: id.to_string(),
        }))
    }

    async fn get_plugin_fetch(
        &self,
        req: Request<pb::GetPluginFetchRequest>,
    ) -> Result<Response<pb::GetPluginFetchResponse>, Status> {
        let (tenant, actor) = caller(&req)?;
        let job = jobs::job(&self.0.pool, tenant, actor, parse_id(&req.get_ref().id)?)
            .await
            .map_err(db_err)?
            .ok_or_else(missing)?;
        let mut response = pb::GetPluginFetchResponse {
            ready: job.result.is_some() || job.error.is_some(),
            error: job.error.unwrap_or_default(),
            expires_at: job.expires_at.to_rfc3339(),
            ..Default::default()
        };
        if let Some(data) = job.result {
            if data.get("release").is_some() {
                let version = preview(&data)?;
                response.source_change = plugins::list(&self.0.pool, tenant)
                    .await
                    .map_err(db_err)?
                    .iter()
                    .any(|v| {
                        v.package == version.package
                            && v.provenance.as_ref().is_some_and(|old| changed(old, &data))
                    });
                response.preview = Some(version);
            } else if data["tested"] != true {
                let listing: Listing = serde_json::from_value(data).map_err(|_| missing())?;
                response.warnings = listing.warnings;
                response.more = listing.more;
                response.releases = listing
                    .releases
                    .into_iter()
                    .map(|r| pb::PluginRelease {
                        tag: r.tag,
                        package: r.package,
                        commit: r.commit,
                        prerelease: r.prerelease,
                    })
                    .collect();
            }
        }
        Ok(Response::new(response))
    }

    async fn install_plugin(
        &self,
        req: Request<pb::InstallPluginRequest>,
    ) -> Result<Response<pb::InstallPluginResponse>, Status> {
        let (tenant, actor) = caller(&req)?;
        let id = parse_id(&req.get_ref().preview_id)?;
        let (data, bytes) = jobs::staged(&self.0.pool, tenant, actor, id)
            .await
            .map_err(db_err)?
            .ok_or_else(missing)?;
        let hash = Sha256::digest(&bytes);
        let r: Release = serde_json::from_value(data["release"].clone()).map_err(|_| missing())?;
        if data["bundle"] != hex::encode(hash) {
            return Err(missing());
        }
        let package = Package::from_bundle(&self.0.plugins, &bytes, &r.package, &r.tag)
            .await
            .map_err(|_| {
                Status::failed_precondition("Signature policy or validation changed; preview again")
            })?;
        if package.summary() != data["package"] {
            return Err(missing());
        }
        let mut tx = self.0.pool.begin().await.map_err(super::database_error)?;
        sqlx::query("SELECT id FROM tenants WHERE id=$1 FOR NO KEY UPDATE")
            .bind(tenant)
            .execute(&mut *tx)
            .await
            .map_err(super::database_error)?;
        if !jobs::consume(&mut tx, tenant, actor, id, &data, hash.as_slice())
            .await
            .map_err(db_err)?
        {
            return Err(missing());
        }
        let previous:Vec<Value>=sqlx::query_scalar("SELECT provenance FROM plugin_versions WHERE tenant_id=$1 AND package=$2 AND provenance IS NOT NULL")
            .bind(tenant).bind(&r.package).fetch_all(&mut *tx).await.map_err(super::database_error)?;
        if !req.get_ref().accept_source_change && previous.iter().any(|old| changed(old, &data)) {
            return Err(Status::failed_precondition(
                "Confirm the package source change explicitly",
            ));
        }
        let result = plugins::install(
            &mut tx,
            tenant,
            package.upload(),
            &package.manifest_hash,
            Some(&data),
        )
        .await
        .map_err(db_err)?;
        let conflict = if matches!(result, plugins::UploadResult::Conflict) {
            sqlx::query_scalar::<_,bool>("SELECT digest<>$4 OR manifest_hash IS DISTINCT FROM $5 FROM plugin_versions WHERE tenant_id=$1 AND package=$2 AND version=$3")
                .bind(tenant).bind(&r.package).bind(&package.prepared.manifest.version).bind(package.prepared.digest.as_slice())
                .bind(&package.manifest_hash).fetch_one(&mut *tx).await.map_err(super::database_error)?
        } else {
            false
        };
        let outcome = match &result {
            plugins::UploadResult::Installed(_) => "installed",
            plugins::UploadResult::Limit => "quota",
            _ if conflict => "conflict",
            _ => "duplicate",
        };
        team::audit(
            &mut *tx,
            tenant,
            Some(actor),
            "plugin.install",
            Some(id),
            &json!({"package":r.package,"tag":r.tag,
            "bundle":data["bundle"],"component":data["package"]["component"],"result":outcome}),
        )
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(super::database_error)?;
        if conflict {
            return Err(Status::already_exists(
                "Different content or manifest already installed at this version",
            ));
        }
        let mut version = installed(result)?;
        version.origin = Some(origin(&data));
        Ok(Response::new(pb::InstallPluginResponse {
            plugin: Some(version),
        }))
    }
    async fn list_plugins(
        &self,
        req: Request<pb::ListPluginsRequest>,
    ) -> Result<Response<pb::ListPluginsResponse>, Status> {
        let tenant = auth::require_scope(&req, Scope::Admin)?.tenant_id;
        let plugins = plugins::list(&self.0.pool, tenant).await.map_err(db_err)?;
        Ok(Response::new(pb::ListPluginsResponse {
            plugins: plugins.into_iter().map(to_pb).collect(),
        }))
    }

    async fn upload_plugin(
        &self,
        req: Request<pb::UploadPluginRequest>,
    ) -> Result<Response<pb::UploadPluginResponse>, Status> {
        let tenant = auth::require_scope(&req, Scope::Admin)?.tenant_id;
        let req = req.into_inner();
        if req.manifest_json.len() > 16 * 1024 {
            return Err(Status::invalid_argument("plugin manifest exceeds 16 KiB"));
        }
        let manifest = serde_json::from_str(&req.manifest_json).map_err(|error| {
            Status::invalid_argument(format!("invalid plugin manifest: {error}"))
        })?;
        let package = Package::prepare(&self.0.plugins, manifest, req.component)
            .await
            .map_err(|error| Status::invalid_argument(format!("{error:#}")))?;
        let mut tx = self.0.pool.begin().await.map_err(super::database_error)?;
        let result = plugins::install(
            &mut tx,
            tenant,
            package.upload(),
            &package.manifest_hash,
            None,
        )
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(super::database_error)?;
        Ok(Response::new(pb::UploadPluginResponse {
            plugin: Some(installed(result)?),
        }))
    }

    async fn set_plugin_activation(
        &self,
        req: Request<pb::SetPluginActivationRequest>,
    ) -> Result<Response<pb::SetPluginActivationResponse>, Status> {
        let tenant = auth::require_scope(&req, Scope::Admin)?.tenant_id;
        let req = req.into_inner();
        if req.hosts.len() > 32 {
            return Err(Status::invalid_argument("approve up to 32 requested hosts"));
        }
        let plugin = plugins::activate(
            &self.0.pool,
            tenant,
            plugins::Activation {
                package: &req.package,
                version: &req.version,
                enabled: req.enabled,
                hosts: &req.hosts,
                credential: req.allow_credential,
            },
        )
        .await
        .map_err(db_err)?
        .ok_or_else(|| {
            Status::failed_precondition("plugin not installed or capability not requested")
        })?;
        Ok(Response::new(pb::SetPluginActivationResponse {
            plugin: Some(to_pb(plugin)),
        }))
    }

    async fn delete_plugin(
        &self,
        req: Request<pb::DeletePluginRequest>,
    ) -> Result<Response<pb::DeletePluginResponse>, Status> {
        let tenant = auth::require_scope(&req, Scope::Admin)?.tenant_id;
        let req = req.into_inner();
        if !plugins::delete(&self.0.pool, tenant, &req.package, &req.version)
            .await
            .map_err(db_err)?
        {
            return Err(Status::failed_precondition(
                "disable the plugin and retire all referencing drafts, revisions, packages and run snapshots before removal",
            ));
        }
        Ok(Response::new(pb::DeletePluginResponse {}))
    }
}
