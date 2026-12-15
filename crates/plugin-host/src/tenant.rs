//! Tenant packages are immutable. The editor saves the qualified kind rather
//! than a floating version, so the worker can resolve it from a run snapshot.

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, ensure};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use wormation_credentials::plugin::{Binding, Definition, Recipe};
use wormation_db::{PgPool, Uuid, plugins};
use wormation_nodes::{CredentialField, HTTP_CREDENTIALS, HttpOptions, Node, Registry};

use super::{Compiled, ComponentNode, Limits, Runtime, valid_identifier};

const PREFIX: &str = "tenantpkg.";
const MAX_UPLOAD_BYTES: usize = 24 * 1024 * 1024;
const CACHE_ENTRIES: usize = 16;
const CREDENTIAL_FIELDS: &[CredentialField] = &[CredentialField {
    field: "credential",
    types: HTTP_CREDENTIALS,
    required: false,
}];

type Fingerprint = [u8; 32];
type Loaded = (Arc<Runtime>, Arc<Compiled>);

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub version: String,
    pub kinds: BTreeSet<String>,
    #[serde(default)]
    pub hosts: BTreeSet<String>,
    #[serde(default)]
    pub http_credential: bool,
    /// Administrators may approve hosts beyond `hosts`. Omitted from the
    /// signed bytes when false so existing signatures stay valid.
    #[serde(default, skip_serializing_if = "is_false")]
    pub tenant_hosts: bool,
    /// Credentials of origin-less types may point to any public HTTPS
    /// origin, and the plugin may call the origin of the selected credential.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hosts_from_credentials: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub credential_types: Vec<Definition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub credential_bindings: Vec<Binding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

fn is_false(value: &bool) -> bool {
    !value
}

/// Maximum number of approved hosts per plugin version.
pub const MAX_HOSTS: usize = 32;

/// An exact host name as used in manifests and host approvals: lowercase,
/// without scheme, port, path, userinfo or wildcard.
pub fn valid_host(host: &str) -> bool {
    !host.contains('*')
        && host.len() <= 253
        && reqwest::Url::parse(&format!("https://{host}"))
            .is_ok_and(|url| url.host_str() == Some(host))
}

pub struct Prepared {
    pub manifest: Manifest,
    pub digest: Fingerprint,
    pub qualified_kinds: Vec<String>,
}

impl Manifest {
    pub fn recipes(&self, digest: &Fingerprint) -> plugins::Recipes {
        self.credential_types
            .iter()
            .map(|definition| {
                let bytes = serde_json::to_vec(&(
                    &self.id,
                    &self.version,
                    digest,
                    &self.credential_types,
                    &self.credential_bindings,
                    &definition.id,
                ))
                .expect("serializable credential contract");
                let id = format!("plugin:{}", hex::encode(Sha256::digest(bytes)));
                let bindings = self
                    .credential_bindings
                    .iter()
                    .filter(|b| b.local_id == definition.id)
                    .cloned()
                    .collect();
                (
                    id,
                    Recipe {
                        definition: definition.clone(),
                        bindings,
                    },
                )
            })
            .collect()
    }

    pub(crate) fn validate_exports(
        &self,
        descriptors: &[wormation_nodes::NodeDescriptor],
    ) -> Result<()> {
        super::validate_forms(descriptors)?;
        let kinds = descriptors
            .iter()
            .map(|d| d.kind.as_ref())
            .collect::<BTreeSet<_>>();
        ensure!(
            kinds == self.kinds.iter().map(String::as_str).collect(),
            "manifest kinds do not match the component exports"
        );
        for d in descriptors {
            if self
                .credential_bindings
                .iter()
                .any(|b| b.kinds.iter().any(|k| k == &*d.kind))
            {
                ensure!(
                    !d.config_schema["fields"]
                        .as_array()
                        .is_some_and(|fields| fields.iter().any(|f| f["name"] == "credential")),
                    "credential is a host-owned field"
                );
            }
        }
        Ok(())
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.id.len() <= 64 && valid_identifier(&self.id),
            "invalid plugin package id"
        );
        ensure!(self.version.len() <= 64, "plugin version is too long");
        semver::Version::parse(&self.version).context("use a semantic version such as 1.0.0")?;
        ensure!(
            (1..=64).contains(&self.kinds.len()) && self.kinds.iter().all(|kind| kind.len() <= 100),
            "declare 1 to 64 plugin node kinds"
        );
        ensure!(
            self.hosts.len() <= MAX_HOSTS,
            "plugin may request up to 32 HTTP hosts"
        );
        for host in &self.hosts {
            ensure!(
                valid_host(host),
                "use an exact host name without a path, wildcard or port"
            );
        }
        ensure!(
            !self.http_credential || !self.hosts.is_empty() || self.tenant_hosts,
            "HTTP credentials require at least one requested host or tenant_hosts"
        );
        ensure!(
            self.credential_types.len() <= 16
                && (self.credential_types.is_empty() || !self.http_credential),
            "request up to 16 credential types without http_credential"
        );
        let mut ids = HashSet::new();
        for d in &self.credential_types {
            d.validate(
                &self.hosts,
                self.tenant_hosts || self.hosts_from_credentials,
            )
            .map_err(anyhow::Error::msg)?;
            ensure!(
                ids.insert(&d.id) && self.credential_bindings.iter().any(|b| b.local_id == d.id),
                "duplicate or unbound credential type"
            );
        }
        ensure!(
            !self.hosts_from_credentials
                || self
                    .credential_types
                    .iter()
                    .any(Definition::credential_origin),
            "hosts_from_credentials needs a credential type without origin"
        );
        let mut bound = HashSet::new();
        for b in &self.credential_bindings {
            ensure!(
                ids.contains(&b.local_id)
                    && !b.kinds.is_empty()
                    && b.kinds
                        .iter()
                        .all(|k| self.kinds.contains(k) && bound.insert(k)),
                "unknown or duplicate credential binding"
            );
        }
        Ok(())
    }

    fn verify(&mut self, digest: Fingerprint) -> Result<()> {
        let trusted = std::env::var("WORMATION_PLUGIN_SIGNING_KEY")
            .ok()
            .filter(|key| !key.is_empty());
        self.verify_with_key(digest, trusted)
    }

    fn verify_with_key(&mut self, digest: Fingerprint, trusted: Option<String>) -> Result<()> {
        let signature = self.signature.take();
        match (trusted, signature) {
            (Some(trusted), Some(signature)) => {
                let trusted: [u8; 32] = hex::decode(trusted)?
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("expected a 32-byte Ed25519 public key"))?;
                let signature = Signature::from_slice(&hex::decode(signature)?)?;
                VerifyingKey::from_bytes(&trusted)?
                    .verify_strict(&self.signing_message(digest)?, &signature)
                    .context("plugin signature is invalid")
            }
            (Some(_), None) => anyhow::bail!("this installation requires a signed plugin"),
            (None, Some(_)) => anyhow::bail!("no plugin signing key is trusted"),
            (None, None) => Ok(()),
        }
    }

    pub(crate) fn signing_message(&self, digest: Fingerprint) -> Result<Vec<u8>> {
        let mut signed = b"rustmation-plugin-v1\0".to_vec();
        signed.extend_from_slice(&serde_json::to_vec(self)?);
        signed.extend_from_slice(&digest);
        Ok(signed)
    }
}

#[test]
fn credential_contract_is_bound_to_the_manifest_and_artifact() {
    let mut m: Manifest = toml::from_str(include_str!(
        "../../../examples/plugins/hello/manifest-credential.toml"
    ))
    .unwrap();
    m.validate().unwrap();
    let id = |m: &Manifest, digest| m.recipes(&digest).into_keys().next().unwrap();
    let original = id(&m, [1; 32]);
    let signed = m.signing_message([1; 32]).unwrap();
    assert_ne!(original, id(&m, [2; 32]));
    m.credential_bindings[0].required = false;
    assert_ne!(original, id(&m, [1; 32]));
    assert_ne!(signed, m.signing_message([1; 32]).unwrap());
    m.credential_bindings[0].required = true;
    m.version = "1.1.0".into();
    assert_ne!(original, id(&m, [1; 32]));
    m.http_credential = true;
    assert!(m.validate().is_err());
    m.http_credential = false;
    m.credential_bindings.push(m.credential_bindings[0].clone());
    assert!(m.validate().is_err());
    m.credential_bindings.clear();
    assert!(m.validate().is_err());
}

#[test]
fn tenant_hosts_and_credential_supplied_origins() {
    let mut m: Manifest = toml::from_str(
        r#"
id = "shop"
version = "1.0.0"
kinds = ["shop.api"]
tenant_hosts = true

[[credential_types]]
id = "token"
label = "Shop token"
fields = [{ name = "token", label = "Token", secret = true }]
auth = { kind = "bearer", token = "token" }
test_path = "/rest/V1/store/storeViews"

[[credential_bindings]]
type = "token"
kinds = ["shop.api"]
"#,
    )
    .unwrap();
    m.validate().unwrap();
    let json = serde_json::to_string(&m).unwrap();
    assert!(json.contains(r#""tenant_hosts":true"#) && !json.contains("origin"));
    let signed = m.signing_message([1; 32]).unwrap();
    let id = m.recipes(&[1; 32]).into_keys().next().unwrap();
    m.tenant_hosts = false;
    assert!(m.validate().is_err(), "no destination at all");
    m.hosts.insert("shop.example".into());
    m.validate().unwrap();
    assert_ne!(signed, m.signing_message([1; 32]).unwrap());
    m.credential_types[0].origin = Some("https://shop.example".into());
    assert_ne!(id, m.recipes(&[1; 32]).into_keys().next().unwrap());
    m.hosts.clear();
    m.tenant_hosts = true;
    assert!(m.validate().is_err(), "fixed origins must be requested");

    let generic: Manifest = serde_json::from_value(json!({
        "id":"g","version":"1.0.0","kinds":["g.api"],"http_credential":true,"tenant_hosts":true
    }))
    .unwrap();
    generic.validate().unwrap();

    let mut open = m;
    open.credential_types[0].origin = None;
    open.tenant_hosts = false;
    open.hosts_from_credentials = true;
    open.validate().unwrap();
    assert!(
        serde_json::to_string(&open)
            .unwrap()
            .contains(r#""hosts_from_credentials":true"#)
    );
    open.credential_types[0].origin = Some("https://shop.example".into());
    open.hosts.insert("shop.example".into());
    assert!(open.validate().is_err(), "needs an origin-less type");

    for host in ["shop.example", "10.0.0.1", "xn--bcher-kva.example"] {
        assert!(valid_host(host), "{host}");
    }
    for host in [
        "Shop.example",
        "*.example",
        "shop.example:443",
        "https://shop.example",
        "a/b",
        "",
        "u@h",
    ] {
        assert!(!valid_host(host), "{host}");
    }
}

#[test]
fn signing_policy_binds_the_manifest_and_component_digest() {
    use ed25519_dalek::{Signer, SigningKey};

    let key = SigningKey::from_bytes(&[7; 32]);
    let trusted = Some(hex::encode(key.verifying_key().as_bytes()));
    let mut manifest: Manifest = serde_json::from_value(json!({
        "id":"demo", "version":"1.0.0", "kinds":["example.demo"]
    }))
    .unwrap();
    let digest = [1; 32];
    assert_eq!(
        serde_json::to_string(&manifest).unwrap(),
        r#"{"id":"demo","version":"1.0.0","kinds":["example.demo"],"hosts":[],"http_credential":false}"#
    );
    assert!(manifest.verify_with_key(digest, trusted.clone()).is_err());
    let signature = hex::encode(
        key.sign(&manifest.signing_message(digest).unwrap())
            .to_bytes(),
    );
    manifest.signature = Some(signature.clone());
    manifest.verify_with_key(digest, trusted.clone()).unwrap();
    manifest.signature = Some(signature.clone());
    assert!(manifest.verify_with_key([2; 32], trusted.clone()).is_err());
    manifest.signature = Some(signature);
    manifest.version = "2.0.0".into();
    assert!(manifest.verify_with_key(digest, trusted).is_err());
}

pub fn is_qualified(kind: &str) -> bool {
    kind.starts_with(PREFIX)
}

fn qualify(package: &str, version: &str, digest: &[u8], kind: &str) -> String {
    format!("{PREFIX}{package}.{kind}@{version}:{}", hex::encode(digest))
}

#[derive(Clone)]
pub struct Catalog {
    progress: Option<Arc<dyn Fn(String) + Send + Sync>>,
    cache: Arc<Mutex<Cache>>,
    compiler: Arc<tokio::sync::Semaphore>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            progress: None,
            cache: Arc::new(Mutex::new(Cache::default())),
            compiler: Arc::new(tokio::sync::Semaphore::new(1)),
        }
    }
}

#[derive(Default)]
struct Cache {
    runtime: Option<Arc<Runtime>>,
    compiled: VecDeque<(Fingerprint, Arc<Compiled>)>,
}

impl Catalog {
    /// Share the compiler and cache, but scope reporting to one preview.
    pub fn with_progress(&self, report: impl Fn(String) + Send + Sync + 'static) -> Self {
        Self {
            progress: Some(Arc::new(report)),
            ..self.clone()
        }
    }

    fn report(&self, message: impl Into<String>) {
        if let Some(report) = &self.progress {
            report(message.into());
        }
    }

    /// Validates syntax, signature and exported kind names before a package is stored.
    pub async fn prepare(&self, mut manifest: Manifest, bytes: Arc<[u8]>) -> Result<Prepared> {
        manifest.validate()?;
        ensure!(
            !bytes.is_empty() && bytes.len() <= MAX_UPLOAD_BYTES,
            "component upload must be 1 byte to 24 MiB"
        );
        self.report(format!(
            "Decoded {} bytes of WebAssembly. Checking SHA-256 and signature policy.",
            bytes.len()
        ));
        let digest = Sha256::digest(&bytes).into();
        manifest.verify(digest)?;
        self.report("Manifest and signature policy checks passed.");
        let (_, compiled) = self.compile(digest, bytes).await?;
        self.report("Checking node forms and exported kinds against the manifest.");
        manifest.validate_exports(&compiled.descriptors)?;
        let kinds = &manifest.kinds;
        self.report(format!("Validated {} node export(s).", kinds.len()));
        let qualified_kinds = kinds
            .iter()
            .map(|kind| qualify(&manifest.id, &manifest.version, &digest, kind))
            .collect();
        Ok(Prepared {
            manifest,
            digest,
            qualified_kinds,
        })
    }

    fn cached(&self, digest: Fingerprint) -> Result<Option<Loaded>> {
        let mut cache = self
            .cache
            .lock()
            .map_err(|_| anyhow::anyhow!("plugin cache poisoned"))?;
        Ok(touch(&mut cache, digest))
    }

    async fn compile(&self, digest: Fingerprint, bytes: Arc<[u8]>) -> Result<Loaded> {
        if let Some(compiled) = self.cached(digest)? {
            self.report("Reusing the compiled component from memory.");
            return Ok(compiled);
        }
        if self.compiler.available_permits() == 0 {
            self.report("Waiting for the worker’s compiler.");
        }
        let permit = self.compiler.clone().acquire_owned().await?;
        if let Some(compiled) = self.cached(digest)? {
            self.report("Reusing the compiled component from memory.");
            return Ok(compiled);
        }
        let catalog = self.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let runtime = {
                let mut cache = catalog
                    .cache
                    .lock()
                    .map_err(|_| anyhow::anyhow!("plugin cache poisoned"))?;
                match &cache.runtime {
                    Some(runtime) => runtime.clone(),
                    None => {
                        let runtime = Runtime::new(
                            Limits::default(),
                            HttpOptions {
                                deny_private_networks: true,
                            },
                            None,
                        )?;
                        cache.runtime = Some(runtime.clone());
                        runtime
                    }
                }
            };
            catalog.report("Compiling the component with Wasmtime and loading node descriptors.");
            let compiled = Arc::new(runtime.compile(&bytes)?);
            catalog.report("Component loaded.");
            let mut cache = catalog
                .cache
                .lock()
                .map_err(|_| anyhow::anyhow!("plugin cache poisoned"))?;
            if cache.compiled.len() >= CACHE_ENTRIES {
                cache.compiled.pop_front();
            }
            cache.compiled.push_back((digest, compiled.clone()));
            Ok((runtime, compiled))
        })
        .await
        .context("plugin compiler stopped")?
    }

    /// Snapshot of enabled plugins scoped to this tenant. Grant checks always
    /// read the current database rows, even when code is in the compiler cache.
    pub async fn registry(
        &self,
        pool: &PgPool,
        tenant: Uuid,
        base: &Registry,
        only: Option<&HashSet<&str>>,
    ) -> Result<Registry> {
        let mut registry = base.clone();
        if only.is_some_and(|kinds| !kinds.iter().any(|kind| is_qualified(kind))) {
            return Ok(registry);
        }
        for version in plugins::list(pool, tenant).await? {
            if !version.enabled
                || only.is_some_and(|only| {
                    !version
                        .kinds
                        .iter()
                        .any(|kind| only.contains(kind.as_str()))
                })
            {
                continue;
            }
            let digest: Fingerprint = version
                .digest
                .as_slice()
                .try_into()
                .context("invalid stored plugin digest")?;
            let (runtime, compiled) = match self.cached(digest)? {
                Some(cached) => cached,
                None => {
                    let Some(bytes) = plugins::component(
                        pool,
                        tenant,
                        &version.package,
                        &version.version,
                        &digest,
                    )
                    .await?
                    else {
                        continue;
                    };
                    self.compile(digest, bytes.into()).await?
                }
            };
            let hosts = Arc::new(
                version
                    .approved_hosts
                    .iter()
                    .cloned()
                    .collect::<HashSet<_>>(),
            );
            let nodes = compiled.descriptors.iter().map(|descriptor| {
                let guest_kind = descriptor.kind.to_string();
                let mut descriptor = descriptor.clone();
                descriptor.kind = qualify(&version.package, &version.version, &digest, &guest_kind).into();
                descriptor.display_name = format!("{} · {}", descriptor.display_name, version.version).into();
                let binding = bind_credential(pool,tenant,&version,&guest_kind,&mut descriptor);
                if version.allow_credential {
                    descriptor.credentials = CREDENTIAL_FIELDS;
                    if let Some(fields) = descriptor.config_schema["fields"].as_array_mut() {
                        fields.retain(|field| field["name"] != "credential");
                        fields.push(json!({"name":"credential","label":"HTTP credential","type":"credential"}));
                    }
                }
                Arc::new(ComponentNode {
                    guest_kind, descriptor, component: compiled.instance.clone(), runtime: runtime.clone(),
                    hosts: hosts.clone(), credential: version.allow_credential, binding,
                }) as Arc<dyn Node>
            }).collect();
            registry.register_all(nodes).map_err(anyhow::Error::msg)?;
        }
        Ok(registry)
    }
}

fn bind_credential(
    pool: &PgPool,
    tenant: Uuid,
    version: &plugins::Version,
    guest_kind: &str,
    descriptor: &mut wormation_nodes::NodeDescriptor,
) -> Option<super::GrantedBinding> {
    let (id, definition, required) =
        version.credential_recipes.iter().find_map(|(id, recipe)| {
            let binding = recipe
                .bindings
                .iter()
                .find(|b| b.kinds.iter().any(|k| k == guest_kind))?;
            Some((id, &recipe.definition, binding.required))
        })?;
    let approved = version.approved_types.contains(id)
        && definition.granted(wormation_credentials::plugin::Destinations {
            hosts: &version.approved_hosts,
            from_credentials: version.hosts_from_credentials,
        });
    descriptor.credentials = if required {
        &[CredentialField {
            field: "credential",
            types: &[],
            required: true,
        }]
    } else {
        &[CredentialField {
            field: "credential",
            types: &[],
            required: false,
        }]
    };
    descriptor.config_schema["pluginCredential"] = json!({
        "type": id, "package": version.package, "version": version.version,
        "origin": definition.origin.clone().unwrap_or_default(),
        "hosts": if definition.credential_origin() { version.approved_hosts.clone() } else { Vec::new() },
        "anyHost": definition.credential_origin() && version.hosts_from_credentials,
        "approved": approved, "required": required
    });
    if let Some(fields) = descriptor.config_schema["fields"].as_array_mut() {
        fields.push(json!({
            "name":"credential", "label": definition.label, "type":"credential", "required":required
        }));
    }
    Some(super::GrantedBinding {
        pool: pool.clone(),
        tenant,
        id: id.clone(),
        required,
        approved,
    })
}

fn touch(cache: &mut Cache, digest: Fingerprint) -> Option<Loaded> {
    let runtime = cache.runtime.as_ref()?.clone();
    let index = cache
        .compiled
        .iter()
        .position(|(existing, _)| *existing == digest)?;
    let entry = cache.compiled.remove(index)?;
    let compiled = entry.1.clone();
    cache.compiled.push_back(entry);
    Some((runtime, compiled))
}
