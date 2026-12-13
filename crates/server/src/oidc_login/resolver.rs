use anyhow::{Context, Result, ensure};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use std::{
    env,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
use url::Url;
use wormation_auth::{
    oidc::{Config, Provider, public_http_url},
    token_hash,
};
use wormation_db::{
    PgPool,
    oidc_settings::{Settings, State},
    users,
};
use zeroize::Zeroizing;

pub struct Effective {
    pub config: Settings,
    pub revision: String,
    pub deployment: bool,
}
pub struct Resolver {
    pub callback: Option<Url>,
    key: Option<LessSafeKey>,
    cache: Mutex<Vec<(String, Instant, Arc<Provider>)>>,
}
fn read_key() -> Option<LessSafeKey> {
    let path = env::var_os("WORMATION_OIDC_KEY_FILE")?;
    let text = Zeroizing::new(std::fs::read_to_string(path).ok()?);
    let bytes = Zeroizing::new(hex::decode(text.trim()).ok()?);
    Some(LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &bytes).ok()?,
    ))
}
fn http(url: &Url) -> Result<reqwest::Client> {
    ensure!(public_http_url(url), "HTTPS required");
    let approved = env::var("WORMATION_OIDC_PRIVATE_ORIGINS").unwrap_or_default();
    let policy = wormation_nodes::HttpOptions {
        deny_private_networks: !approved
            .split(',')
            .any(|s| s.trim().trim_end_matches('/') == url.origin().ascii_serialization()),
    };
    ensure!(policy.allows(url), "Private provider origin not approved");
    Ok(policy.authenticated_client())
}
fn binding(s: &Settings) -> Vec<u8> {
    serde_json::to_vec(&(
        "wormation:installation:oidc:v1",
        s.tenant,
        &s.issuer,
        &s.client_id,
        &s.endpoint,
    ))
    .expect("serializable identity")
}
impl Resolver {
    pub fn new(base: Option<&Url>) -> Self {
        Self {
            callback: base
                .filter(|v| public_http_url(v))
                .and_then(|v| v.join("/auth/oidc/callback").ok()),
            key: read_key(),
            cache: Mutex::new(Vec::new()),
        }
    }
    pub fn key_available(&self) -> bool {
        self.key.is_some()
    }
    pub fn seal(&self, s: &Settings, secret: &str) -> Result<String> {
        let key = self.key.as_ref().context("missing server key")?;
        let nonce = rand::random::<[u8; 12]>();
        let mut bytes = secret.as_bytes().to_vec();
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(binding(s)),
            &mut bytes,
        )
        .map_err(|_| anyhow::anyhow!("could not protect secret"))?;
        Ok(hex::encode([nonce.as_slice(), &bytes].concat()))
    }
    fn open(&self, s: &Settings) -> Result<Option<String>> {
        let Some(cipher) = &s.sealed else {
            return Ok(None);
        };
        let key = self.key.as_ref().context("missing server key")?;
        let mut bytes = Zeroizing::new(hex::decode(cipher)?);
        let (nonce, body) = bytes
            .split_at_mut_checked(12)
            .context("invalid sealed client")?;
        let nonce = Nonce::try_assume_unique_for_key(nonce)
            .map_err(|_| anyhow::anyhow!("invalid nonce"))?;
        let plain = key
            .open_in_place(nonce, Aad::from(binding(s)), body)
            .map_err(|_| anyhow::anyhow!("restore the OIDC key"))?;
        Ok(Some(std::str::from_utf8(plain)?.into()))
    }
    pub async fn active(&self, pool: &PgPool, state: &State) -> Result<Option<Effective>> {
        if let Some(revision) = state.live_revision {
            return Ok(state.active.as_ref().map(|s| Effective {
                config: s.0.clone(),
                revision: revision.to_string(),
                deployment: false,
            }));
        }
        let get = |key: &str, fallback: &str| {
            env::var(format!("WORMATION_OIDC_{key}")).unwrap_or_else(|_| fallback.into())
        };
        let issuer = get("ISSUER", "");
        if issuer.is_empty() {
            return Ok(None);
        }
        let tenant = users::tenant_by_slug(pool, &get("TENANT", "default"))
            .await?
            .context("unknown deployment tenant")?;
        let config = Settings {
            issuer,
            tenant,
            client_id: get("CLIENT_ID", ""),
            label: get("LABEL", "Single sign-on"),
            scopes: get("SCOPES", "profile email")
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
            group_claim: get("GROUP_CLAIM", "groups"),
            rules: serde_json::from_str(&get("GROUP_ROLES", "{}"))?,
            sealed: None,
            endpoint: env::var("WORMATION_OIDC_TOKEN_ENDPOINT").ok(),
        };
        let fingerprint = serde_json::to_string(&(
            &config,
            self.callback.as_ref().map(Url::as_str),
            hex::encode(token_hash(&get("CLIENT_SECRET", ""))),
        ))?;
        Ok(Some(Effective {
            config,
            revision: format!("env:{}", hex::encode(token_hash(&fingerprint))),
            deployment: true,
        }))
    }
    pub async fn discover(&self, s: &Settings, deployment: bool) -> Result<Provider> {
        let secret = if deployment {
            env::var("WORMATION_OIDC_CLIENT_SECRET")
                .ok()
                .filter(|v| !v.is_empty())
        } else {
            self.open(s)?
        };
        Provider::discover(Config {
            tenant: s.tenant,
            issuer: s.issuer.clone(),
            client_id: s.client_id.clone(),
            label: s.label.clone(),
            group_claim: s.group_claim.clone(),
            scopes: s
                .scopes
                .iter()
                .filter(|v| *v != "openid")
                .cloned()
                .collect(),
            group_roles: s
                .rules
                .iter()
                .map(|(k, v)| Ok((k.clone(), v.parse().map_err(anyhow::Error::msg)?)))
                .collect::<Result<_>>()?,
            callback: self.callback.clone().context("missing public URL")?,
            client_secret: secret,
            http,
            endpoint: s.endpoint.clone(),
        })
        .await
    }
    pub async fn provider(&self, pool: &PgPool, e: &Effective) -> Result<Arc<Provider>> {
        {
            let mut cache = self.cache.lock().await;
            cache.retain(|(_, t, _)| t.elapsed() < Duration::from_secs(300));
            if let Some((_, _, p)) = cache.iter().find(|(rev, _, _)| rev == &e.revision) {
                return Ok(p.clone());
            }
        }
        let provider = Arc::new(self.discover(&e.config, e.deployment).await?);
        if e.deployment
            && std::env::var("WORMATION_OIDC_CLIENT_SECRET").is_ok_and(|v| !v.is_empty())
        {
            ensure!(
                wormation_db::oidc_settings::trust_endpoint(
                    pool,
                    &e.revision,
                    &provider.token_endpoint
                )
                .await?,
                "Deployment token endpoint changed"
            );
        }
        let mut cache = self.cache.lock().await;
        if cache.len() >= 4 {
            cache.remove(0);
        }
        cache.push((e.revision.clone(), Instant::now(), provider.clone()));
        Ok(provider)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sealed_secret_is_bound_to_registration_and_endpoint() {
        let resolver = |bytes: &[u8]| Resolver {
            callback: None,
            key: Some(LessSafeKey::new(
                UnboundKey::new(&AES_256_GCM, bytes).unwrap(),
            )),
            cache: Mutex::new(Vec::new()),
        };
        let r = resolver(&[1; 32]);
        let mut s = Settings {
            tenant: wormation_db::DEFAULT_TENANT_ID,
            issuer: "https://id.example.test".into(),
            client_id: "web".into(),
            label: "SSO".into(),
            scopes: vec![],
            group_claim: "groups".into(),
            rules: Default::default(),
            sealed: None,
            endpoint: Some("https://id.example.test/token".into()),
        };
        s.sealed = Some(r.seal(&s, "client-secret-sentinel").unwrap());
        assert!(
            !serde_json::to_string(&s)
                .unwrap()
                .contains("client-secret-sentinel")
        );
        assert_eq!(
            r.open(&s).unwrap().as_deref(),
            Some("client-secret-sentinel")
        );
        assert!(resolver(&[2; 32]).open(&s).is_err());
        let mut other = s.clone();
        other.client_id = "another".into();
        assert!(r.open(&other).is_err());
        s.endpoint = Some("https://id.example.test/new-token".into());
        assert!(r.open(&s).is_err());
    }
}
