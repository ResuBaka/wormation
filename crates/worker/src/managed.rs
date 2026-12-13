use crate::credential_resolver::Resolver;
use reqwest::{Client, StatusCode, header::HeaderValue};
use std::collections::BTreeMap;
use wormation_credentials::{Address, ResolveError, SecretFields, external::vault_path};
use wormation_db::secret_managers::{self, Approved, Binding, Bindings, Probe};
use wormation_nodes::HttpOptions;
use zeroize::Zeroizing;

pub fn approved(ids: Approved) -> Bindings {
    ids.into_iter()
        .map(|(field, id)| (field, Binding::Approved(id)))
        .collect()
}
impl Resolver<'_> {
    pub async fn managed(&self, fields: Bindings) -> Result<SecretFields, ResolveError> {
        let mut grouped = BTreeMap::<_, BTreeMap<String, Vec<(String, String)>>>::new();
        for (field, binding) in fields {
            let (id, path, key) = match binding {
                Binding::Approved(id) => secret_managers::lookup(self.pool, self.tenant, id)
                    .await
                    .map_err(|_| ResolveError::ExternalDenied)?,
                Binding::Draft {
                    manager_id,
                    path,
                    key,
                    ..
                } => (manager_id, path, key),
            };
            if !vault_path(&path) || key.is_empty() {
                return Err(ResolveError::ExternalInvalid);
            }
            grouped
                .entry(id)
                .or_default()
                .entry(path)
                .or_default()
                .push((field, key));
        }
        let mut pending = Vec::new();
        for (id, paths) in grouped {
            let c = secret_managers::get(self.pool, self.tenant, id)
                .await
                .map_err(|_| ResolveError::Load)?
                .ok_or(ResolveError::ExternalDenied)?;
            let key = self.key.ok_or(ResolveError::Unavailable)?;
            if key.public().id() != c.key_id {
                return Err(ResolveError::KeyMismatch);
            }
            let auth = key
                .open_fields(
                    Address {
                        tenant: self.tenant,
                        credential: id,
                    },
                    &c.sealed_fields.0,
                )
                .map_err(|_| ResolveError::Invalid)?;
            let m = c.config;
            let vault = Vault::new(&m.origin, &m.mount, &m.auth_mount)
                .map_err(|_| ResolveError::ExternalDenied)?;
            pending.push((vault, auth, paths));
        }
        let mut values = BTreeMap::new();
        for (vault, auth, paths) in pending {
            let token = vault
                .login(&auth)
                .await
                .map_err(|_| ResolveError::ExternalUnavailable)?;
            for (path, keys) in paths {
                let data = vault
                    .read(&token, &path)
                    .await
                    .map_err(|_| ResolveError::ExternalUnavailable)?;
                for (field, key) in keys {
                    values.insert(
                        field,
                        field_value(&data, &key)
                            .map_err(|_| ResolveError::ExternalInvalid)?
                            .to_owned(),
                    );
                }
            }
        }
        Ok(SecretFields::from_strings(values))
    }
}

pub async fn check(probe: &Probe, auth: &SecretFields) -> Result<(), &'static str> {
    let vault = Vault::new(&probe.origin, &probe.mount, &probe.auth_mount)?;
    let token = vault.login(auth).await?;
    if !probe.path.is_empty() {
        let data = vault.read(&token, &probe.path).await?;
        field_value(&data, &probe.key)?;
    } else if probe.auth_mount.is_empty() {
        let req = vault
            .client
            .get(format!("{}/v1/auth/token/lookup-self", probe.origin))
            .header("x-vault-token", token);
        let result = response(
            req,
            "Token lookup denied. Check a known secret or verify your token.",
        )
        .await?;
        if !result["data"].is_object() {
            return Err("Unexpected token lookup response");
        }
    }
    Ok(())
}
fn field_value<'a>(data: &'a serde_json::Value, key: &str) -> Result<&'a str, &'static str> {
    data["data"]["data"][key]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 16 * 1024)
        .ok_or("Key missing, empty, too large or not a string")
}
struct Vault {
    client: Client,
    origin: String,
    mount: String,
    auth_mount: String,
}
impl Vault {
    fn new(origin: &str, mount: &str, auth_mount: &str) -> Result<Self, &'static str> {
        let url = reqwest::Url::parse(origin).map_err(|_| "Invalid server URL")?;
        let allowed = std::env::var("WORMATION_SECRET_MANAGER_PRIVATE_ORIGINS").unwrap_or_default();
        let policy = HttpOptions {
            deny_private_networks: !allowed
                .split(',')
                .any(|entry| entry.trim().trim_end_matches('/') == origin),
        };
        if url.scheme() != "https"
            || url.origin().ascii_serialization() != origin
            || !policy.allows(&url)
            || !vault_path(mount)
            || (!auth_mount.is_empty() && !vault_path(auth_mount))
        {
            return Err("Secret manager origin or mount blocked");
        }
        Ok(Self {
            client: policy.authenticated_client(),
            origin: origin.into(),
            mount: mount.into(),
            auth_mount: auth_mount.into(),
        })
    }
    async fn login(&self, auth: &SecretFields) -> Result<HeaderValue, &'static str> {
        let secret = auth.get("secret").ok_or("Missing login")?;
        let login;
        let token = if self.auth_mount.is_empty() {
            secret
        } else {
            let req = self
                .client
                .post(format!("{}/v1/auth/{}/login", self.origin, self.auth_mount))
                .json(
                    &[
                        ("role_id", auth.get("role").ok_or("Missing Role ID")?),
                        ("secret_id", secret),
                    ]
                    .into_iter()
                    .collect::<BTreeMap<_, _>>(),
                );
            login = response(req, "AppRole login denied. Check Role ID and Secret ID.").await?;
            login["auth"]["client_token"]
                .as_str()
                .filter(|t| !t.is_empty())
                .ok_or("Missing login token")?
        };
        let mut value = HeaderValue::from_str(token).map_err(|_| "Invalid token")?;
        value.set_sensitive(true);
        Ok(value)
    }
    async fn read(
        &self,
        token: &HeaderValue,
        path: &str,
    ) -> Result<serde_json::Value, &'static str> {
        if !vault_path(path) {
            return Err("Invalid path");
        }
        response(
            self.client
                .get(format!("{}/v1/{}/data/{path}", self.origin, self.mount))
                .header("x-vault-token", token),
            "Read denied. Check the token and path permissions.",
        )
        .await
    }
}
async fn response(
    request: reqwest::RequestBuilder,
    denied: &'static str,
) -> Result<serde_json::Value, &'static str> {
    let mut r = request
        .timeout(std::time::Duration::from_secs(8))
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                "Secret manager timed out"
            } else {
                "Connection failed. Check the worker network policy, DNS and TLS certificate."
            }
        })?;
    match r.status() {
        StatusCode::OK => {}
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::BAD_REQUEST => {
            return Err(denied);
        }
        StatusCode::NOT_FOUND => return Err("Path not found. Check the mount and path."),
        _ => return Err("Unexpected secret manager status"),
    }
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = r.chunk().await.map_err(|_| "Incomplete response")? {
        if bytes.len() + chunk.len() > 256 * 1024 {
            return Err("Secret manager response too large");
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| "Invalid secret manager response")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_bounded_nonempty_kv2_strings() {
        let data = serde_json::json!({"data":{"data":{"token":"ok","empty":"","nested":{"token":"other"},"huge":"x".repeat(16385)}}});
        assert_eq!(field_value(&data, "token"), Ok("ok"));
        for key in ["empty", "nested", "huge", "missing"] {
            assert!(field_value(&data, key).is_err());
        }
    }

    #[tokio::test]
    async fn rejects_redirects_and_never_returns_error_bodies() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", server.local_addr().unwrap());
        assert!(Vault::new(&origin, "secret", "").is_err());
        let target = origin.clone();
        tokio::spawn(async move {
            for status in ["302 Found", "403 Forbidden", "200 OK"] {
                let (mut socket, _) = server.accept().await.unwrap();
                let mut buf = [0; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                assert!(
                    String::from_utf8_lossy(&buf[..n])
                        .starts_with("GET /v1/secret/data/orders/api ")
                );
                let body = r#"{"data":{"data":{"token":"sentinel"}}}"#;
                let reply = format!(
                    "HTTP/1.1 {status}\r\nConnection: close\r\nLocation: {target}/redirect\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        let vault = Vault {
            client: HttpOptions::default().authenticated_client(),
            origin,
            mount: "secret".into(),
            auth_mount: String::new(),
        };
        let token = HeaderValue::from_static("test-only");
        for _ in 0..2 {
            assert!(
                !vault
                    .read(&token, "orders/api")
                    .await
                    .unwrap_err()
                    .contains("sentinel")
            );
        }
        let data = vault.read(&token, "orders/api").await.unwrap();
        assert_eq!(field_value(&data, "token"), Ok("sentinel"));
    }

    /// Live drill against a disposable local OpenBao dev server behind a trusted
    /// TLS reverse proxy. The regular Postgres gate does not need a vault.
    #[sqlx::test(migrator = "wormation_db::MIGRATOR")]
    #[ignore = "needs Postgres and E2E_BAO_TEST_TOKEN"]
    async fn two_workers_follow_rotation(pool: wormation_db::PgPool) {
        use crate::credential_resolver::Services;
        use wormation_credentials::{CredentialResolver, OpenKey};
        use wormation_db::{DEFAULT_TENANT_ID, Uuid, credentials, users};
        let Ok(login) = std::env::var("E2E_BAO_TEST_TOKEN") else {
            return;
        };
        let tenant = DEFAULT_TENANT_ID;
        let user = users::create(&pool, tenant, "vault@example.invalid", "test", "unused")
            .await
            .unwrap();
        let origin = "https://127.0.0.1:19451";
        let id = Uuid::new_v4();
        let auth = SecretFields::from_strings(BTreeMap::from([("secret".into(), login.clone())]));
        let key = OpenKey::generate();
        let c = secret_managers::Connection {
            config: secret_managers::Manager {
                id,
                name: "Production".into(),
                provider: "openbao".into(),
                origin: origin.into(),
                mount: "secret".into(),
                auth_mount: String::new(),
                revision: 0,
                checked_at: None,
                result: None,
            },
            key_id: key.public().id(),
            sealed_fields: sqlx::types::Json(
                key.public()
                    .seal_fields(
                        Address {
                            tenant,
                            credential: id,
                        },
                        &auth,
                    )
                    .unwrap(),
            ),
        };
        secret_managers::save(&pool, tenant, &c)
            .await
            .unwrap()
            .unwrap();
        let address = Address {
            tenant,
            credential: Uuid::new_v4(),
        };
        let fields = Bindings::from([(
            "token".into(),
            Binding::Draft {
                manager_id: id,
                path: "drill/rotation".into(),
                key: "token".into(),
                label: "Rotation".into(),
            },
        )]);
        credentials::create_with_sources_and_app(
            &pool,
            credentials::Create {
                address,
                owner: user.id,
                name: "test",
                kind: "httpBearer",
                key_id: &key.public().id(),
                sealed_fields: &Default::default(),
                public_meta: &Default::default(),
                inbound_verifier: None,
            },
            &Default::default(),
            &fields,
            None,
        )
        .await
        .unwrap();
        let workers = [
            Services::new(Default::default(), Default::default()),
            Services::new(Default::default(), Default::default()),
        ];
        let next = OpenKey::generate();
        for (i, value) in ["initial", "rotated", "rekeyed"].iter().enumerate() {
            if i == 2 {
                credentials::rotate(&pool, &key, &next).await.unwrap();
            }
            HttpOptions::default()
                .authenticated_client()
                .post(format!("{origin}/v1/secret/data/drill/rotation"))
                .header("x-vault-token", &login)
                .json(&serde_json::json!({"data":{"token":value}}))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            for services in &workers {
                let resolver = Resolver {
                    pool: &pool,
                    tenant,
                    key: Some(if i == 2 { &next } else { &key }),
                    services,
                };
                let resolved = resolver.resolve(address.credential).await.unwrap();
                assert_eq!(resolved.secrets.get("token"), Some(*value));
            }
        }
    }
}
