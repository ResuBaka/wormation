use crate::{
    cli::decode_bundle,
    tenant::{Catalog, Manifest, Prepared},
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use wormation_db::plugins;

pub struct Package {
    pub prepared: Prepared,
    pub signed: bool,
    pub manifest_hash: Vec<u8>,
    component: Arc<[u8]>,
    hosts: Vec<String>,
}

impl Package {
    pub async fn prepare(
        catalog: &Catalog,
        manifest: Manifest,
        component: Vec<u8>,
    ) -> Result<Self> {
        let canonical = serde_json::to_vec(&manifest)?;
        ensure!(canonical.len() <= 16 * 1024, "manifest exceeds 16 KiB");
        let signed = manifest.signature.is_some();
        let manifest_hash = Sha256::digest(canonical).to_vec();
        let component: Arc<[u8]> = component.into();
        let prepared = catalog.prepare(manifest, component.clone()).await?;
        let hosts = prepared.manifest.hosts.iter().cloned().collect();
        Ok(Self {
            prepared,
            signed,
            manifest_hash,
            component,
            hosts,
        })
    }

    pub async fn from_bundle(
        catalog: &Catalog,
        bytes: &[u8],
        package: &str,
        tag: &str,
    ) -> Result<Self> {
        let (manifest, component) = decode_bundle(bytes)?;
        ensure!(
            manifest.id == package && tag.strip_prefix('v') == Some(&manifest.version),
            "package or tag does not match manifest"
        );
        Self::prepare(catalog, manifest, component).await
    }

    pub fn summary(&self) -> Value {
        json!({"component":hex::encode(self.prepared.digest),"manifest":hex::encode(&self.manifest_hash),
            "signed":self.signed,"kinds":self.prepared.qualified_kinds,"hosts":self.hosts,
            "recipes":self.prepared.manifest.recipes(&self.prepared.digest),
            "credential":self.prepared.manifest.http_credential,
            "tenant_hosts":self.prepared.manifest.tenant_hosts,
            "hosts_from_credentials":self.prepared.manifest.hosts_from_credentials})
    }

    pub fn upload(&self) -> plugins::Upload<'_> {
        plugins::Upload {
            recipes: self.prepared.manifest.recipes(&self.prepared.digest),
            package: &self.prepared.manifest.id,
            version: &self.prepared.manifest.version,
            digest: &self.prepared.digest,
            kinds: &self.prepared.qualified_kinds,
            hosts: &self.hosts,
            tenant_hosts: self.prepared.manifest.tenant_hosts,
            hosts_from_credentials: self.prepared.manifest.hosts_from_credentials,
            credential: self.prepared.manifest.http_credential,
            component: &self.component,
        }
    }
}
