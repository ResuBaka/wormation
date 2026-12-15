//! Development-only filesystem access. Workers use only the published snapshot.
use crate::{
    cli, icon,
    tenant::{Catalog, MAX_HOSTS, MAX_ICONS, MAX_MANIFEST, Manifest, valid_host},
};
use anyhow::{Context, Result, ensure};
use cap_std::fs::Dir;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    io::Read,
    path::{Component, Path},
    sync::Arc,
    time::Duration,
};
use wormation_db::{
    PgPool, Uuid,
    plugins::Upload,
    plugins_dev::{self as db, Link},
};

pub fn enabled() -> bool {
    std::env::var("WORMATION_PLUGIN_DEV_LINKS").is_ok_and(|value| value == "true")
}

fn project(path: &str, pinned: Option<&str>) -> Result<(String, Dir)> {
    ensure!(!path.starts_with("//"), "use a local directory");
    let path = Path::new(path);
    #[cfg(windows)]
    if let Some(Component::Prefix(prefix)) = path.components().next() {
        use std::path::Prefix;
        ensure!(
            matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)),
            "use a local drive"
        );
    }
    ensure!(
        path.is_absolute() && !path.components().any(|c| c == Component::ParentDir),
        "use an absolute local path without .."
    );
    let path = path.canonicalize().context("plugin directory not found")?;
    ensure!(
        path.parent().is_some(),
        "link a plugin project, not a filesystem root"
    );
    ensure!(
        pinned.is_none_or(|root| Path::new(root) == path),
        "project directory changed target; unlink and link it again"
    );
    let dir = Dir::open_ambient_dir(&path, cap_std::ambient_authority())?;
    Ok((
        path.to_str().context("non-UTF8 plugin path")?.to_owned(),
        dir,
    ))
}

fn relative(path: &str) -> Result<()> {
    ensure!(
        Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir)),
        "plugin files must be relative paths without .."
    );
    Ok(())
}

fn read(dir: &Dir, path: &str, max: usize) -> Result<Vec<u8>> {
    relative(path)?;
    let meta = dir
        .metadata(path)
        .with_context(|| format!("check {path}"))?;
    ensure!(
        meta.is_file() && meta.len() <= max as u64,
        "invalid or oversized {path}"
    );
    let mut bytes = Vec::new();
    dir.open(path)?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= max, "oversized {path}");
    Ok(bytes)
}

fn manifest(dir: &Dir, name: &str, bytes: &[u8], stamp: &mut Stamp) -> Result<Manifest> {
    let mut m: Manifest = if name == "manifest.toml" {
        toml::from_str(std::str::from_utf8(bytes)?)?
    } else {
        serde_json::from_slice(bytes)?
    };
    ensure!(m.icons.len() <= MAX_ICONS, "at most {MAX_ICONS} icons");
    for markup in m.icons.values_mut() {
        if !markup.trim_start().starts_with('<') {
            stamp.insert(markup.clone(), metadata(dir, markup)?);
            *markup = String::from_utf8(read(dir, markup, icon::MAX_MARKUP)?)?;
        }
        *markup = icon::parse(markup)?.to_svg();
    }
    Ok(m)
}

pub struct Source {
    pub path: String,
    pub component: String,
    pub hosts: Vec<String>,
    pub actor: Option<Uuid>,
}

struct Files {
    root: String,
    path: String,
    component: String,
    manifest: Manifest,
    bytes: Arc<[u8]>,
}

type FileStamp = (cap_std::time::SystemTime, u64);
type Stamp = BTreeMap<String, FileStamp>;

fn metadata(dir: &Dir, name: &str) -> Result<FileStamp> {
    relative(name)?;
    let meta = dir
        .metadata(name)
        .with_context(|| format!("check {name}"))?;
    ensure!(meta.is_file(), "expected a file: {name}");
    Ok((meta.modified()?, meta.len()))
}

fn load(
    path: &str,
    pinned: Option<&str>,
    component: &str,
    previous: Option<Stamp>,
    failed: &mut Option<Vec<u8>>,
) -> Result<Option<(Files, Stamp)>> {
    let (root, dir) = project(path, pinned)?;
    let component = if component.is_empty() {
        "plugin.wasm"
    } else {
        component
    };
    let bundle = component.ends_with(".wormation-plugin");
    ensure!(
        bundle || component.ends_with(".wasm"),
        "choose a .wasm component or .wormation-plugin bundle"
    );
    let mut stamp = Stamp::from([(component.to_owned(), metadata(&dir, component)?)]);
    let name = if bundle {
        None
    } else if dir.try_exists("manifest.toml")? {
        Some("manifest.toml")
    } else {
        Some("manifest.json")
    };
    if let Some(name) = name {
        stamp.insert(name.into(), metadata(&dir, name)?);
    }
    // Include icon dependencies, but don't reopen an obsolete icon if
    // the manifest itself changed and may have removed it.
    if let Some(previous) = previous
        && stamp
            .iter()
            .all(|(path, value)| previous.get(path) == Some(value))
        && previous.iter().all(|(path, value)| {
            stamp.contains_key(path) || metadata(&dir, path).is_ok_and(|v| v == *value)
        })
    {
        return Ok(None);
    }
    // When parsing fails there is no decoded component to fingerprint.
    // Identify the malformed manifest or bundle instead.
    let raw = match name {
        Some(name) => read(&dir, name, MAX_MANIFEST)?,
        None => read(&dir, component, 33 * 1024 * 1024)?,
    };
    let (manifest, bytes) = match name {
        None => cli::decode_bundle(&raw),
        Some(name) => manifest(&dir, name, &raw, &mut stamp)
            .and_then(|m| Ok((m, read(&dir, component, 24 * 1024 * 1024)?))),
    }
    .inspect_err(|_| *failed = Some(Sha256::digest(&raw).to_vec()))?;
    ensure!(
        serde_json::to_vec(&manifest)?.len() <= MAX_MANIFEST,
        "manifest exceeds 96 KiB"
    );
    Ok(Some((
        Files {
            root,
            path: path.to_owned(),
            component: component.into(),
            manifest,
            bytes: bytes.into(),
        },
        stamp,
    )))
}

async fn publish(
    catalog: &Catalog,
    pool: &PgPool,
    tenant: Uuid,
    source: Source,
    files: Files,
    old: Option<&Link>,
) -> Result<String> {
    let prepared = catalog
        .prepare_build(files.manifest, files.bytes.clone(), true)
        .await?;
    let m = prepared.manifest;
    ensure!(
        old.is_none_or(|l| l.package == m.id),
        "manifest ID changed; unlink before changing package"
    );
    let mut hosts = m.hosts.clone();
    let extra = if m.tenant_hosts {
        source.hosts
    } else {
        ensure!(
            old.is_some() || source.hosts.is_empty(),
            "manifest does not request tenant_hosts"
        );
        vec![]
    };
    ensure!(extra.iter().all(|h| valid_host(h)), "invalid tenant host");
    hosts.extend(extra.iter().cloned());
    ensure!(hosts.len() <= MAX_HOSTS, "too many hosts");
    let recipes = m
        .recipes(&prepared.digest)
        .into_values()
        .map(|r| {
            let hash = wormation_db::plugin_links::fingerprint(
                &r.definition,
                m.tenant_hosts,
                m.hosts_from_credentials,
            );
            (
                format!(
                    "plugin:devlink.{}.{}:{}",
                    m.id,
                    r.definition.id,
                    hex::encode(hash)
                ),
                r,
            )
        })
        .collect();
    let upload = Upload {
        recipes,
        package: &m.id,
        version: "dev",
        digest: &prepared.digest,
        kinds: &prepared.qualified_kinds,
        hosts: &hosts.into_iter().collect::<Vec<_>>(),
        tenant_hosts: m.tenant_hosts,
        hosts_from_credentials: m.hosts_from_credentials,
        credential: m.http_credential,
        component: &files.bytes,
        icon: m.icon.as_deref().unwrap_or_default(),
        icons: serde_json::to_value(m.glyphs()?)?,
    };
    let build = db::Build {
        upload,
        manifest: serde_json::to_value(&m)?,
        root: &files.root,
        path: &files.path,
        component_path: &files.component,
        extra_hosts: &extra,
        actor: source.actor,
    };
    ensure!(
        db::publish(pool, tenant, build, old).await?,
        "link exists or changed concurrently"
    );
    Ok(hex::encode(prepared.digest))
}

pub async fn link(
    catalog: &Catalog,
    pool: &PgPool,
    tenant: Uuid,
    source: Source,
) -> Result<String> {
    ensure!(enabled(), "development plugin links disabled");
    let path = source.path.clone();
    let component = source.component.clone();
    let (files, _) =
        tokio::task::spawn_blocking(move || load(&path, None, &component, None, &mut None))
            .await??
            .context("no build")?;
    publish(catalog, pool, tenant, source, files, None).await
}

async fn check(
    catalog: &Catalog,
    pool: &PgPool,
    tenant: Uuid,
    old: &Link,
    stamps: &mut HashMap<Uuid, Stamp>,
    force: bool,
) -> Result<String> {
    let path = old.path.clone();
    let root = old.root.clone();
    let component = old.component_path.clone();
    let previous = stamps.get(&old.installation).cloned();
    let mut digest = None;
    let mut attempted = None;
    let result = async {
        let (loaded, failed) = tokio::task::spawn_blocking(move || {
            let mut failed = None;
            let result = load(&path, Some(&root), &component, previous, &mut failed);
            (result, failed)
        })
        .await?;
        digest = failed;
        let Some((files, stamp)) = loaded? else {
            return Ok(hex::encode(&old.digest));
        };
        let hash = Sha256::digest(&files.bytes).to_vec();
        digest = Some(hash.clone());
        if !force
            && old.last_error.is_none()
            && hash == old.digest
            && serde_json::to_value(&files.manifest)? == old.manifest
        {
            stamps.insert(old.installation, stamp);
            return Ok(hex::encode(hash));
        }
        let source = Source {
            path: old.path.clone(),
            component: old.component_path.clone(),
            hosts: old.extra_hosts.clone(),
            actor: None,
        };
        attempted = Some(stamp.clone());
        let build = publish(catalog, pool, tenant, source, files, Some(old)).await?;
        stamps.insert(old.installation, stamp);
        Ok(build)
    }
    .await;
    if let Err(ref error) = result {
        let message = format!("{error:#}").chars().take(4096).collect::<String>();
        if old.last_error.as_deref() != Some(&message) || old.failed_digest != digest {
            db::checked(pool, tenant, old, Some(&message), digest.as_deref()).await?;
        }
        stamps.remove(&old.installation);
        // Avoid recompiling a broken component every tick. A changed
        // manifest, icon or component (or Reload now) retries validation.
        if let Some(stamp) = attempted {
            stamps.insert(old.installation, stamp);
        }
    }
    result
}

pub async fn reload(
    catalog: &Catalog,
    pool: &PgPool,
    tenant: Uuid,
    package: &str,
) -> Result<String> {
    ensure!(enabled(), "development plugin links disabled");
    let link = db::list(pool, tenant)
        .await?
        .into_iter()
        .find(|l| l.package == package)
        .context("plugin not linked")?;
    check(catalog, pool, tenant, &link, &mut HashMap::new(), true).await
}

pub async fn poll(catalog: Catalog, pool: PgPool) {
    let ms = std::env::var("WORMATION_PLUGIN_DEV_POLL_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(1500)
        .max(250);
    let mut interval = tokio::time::interval(Duration::from_millis(ms));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut stamps = HashMap::new();
    let mut leader = None;
    loop {
        interval.tick().await;
        let result: Result<()> = async {
            if leader.is_none() {
                leader = db::elect_poller(&pool).await?;
            }
            let Some(session) = leader.as_mut() else {
                return Ok(());
            };
            let mut active = BTreeSet::new();
            for tenant in db::poll_tenants(session).await? {
                for link in db::list(&pool, tenant).await? {
                    active.insert(link.installation);
                    if let Err(error) =
                        check(&catalog, &pool, tenant, &link, &mut stamps, false).await
                    {
                        tracing::debug!(%tenant,%error,"plugin reload failed");
                    }
                }
            }
            stamps.retain(|id, _| active.contains(id));
            Ok(())
        }
        .await;
        if let Err(error) = result {
            leader = None;
            stamps.clear();
            tracing::warn!(%error,"development plugin poll failed")
        } else if leader.is_none() {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }
}

#[test]
fn path_policy() {
    let base = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let dir = base.join("plugin");
    std::fs::create_dir_all(&dir).unwrap();
    assert!(project("plugin", None).is_err());
    assert!(project("/", None).is_err());
    assert!(project(dir.join("../plugin").to_str().unwrap(), None).is_err());
    let (root, opened) = project(dir.to_str().unwrap(), None).unwrap();
    let other = base.join("elsewhere/another-plugin");
    std::fs::create_dir_all(&other).unwrap();
    assert!(project(other.to_str().unwrap(), None).is_ok());
    assert!(project(other.to_str().unwrap(), Some(&root)).is_err());
    assert!(read(&opened, "../outside", 32).is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&base, dir.join("escape")).unwrap();
        assert!(project(dir.join("escape").to_str().unwrap(), Some(&root)).is_err());
        std::fs::write(base.join("outside"), "hidden").unwrap();
        assert!(read(&opened, "escape/outside", 32).is_err());
    }
    assert!(!crate::tenant::is_qualified("devlink.shop.shop.api"));
    std::fs::remove_dir_all(base).unwrap();
}
