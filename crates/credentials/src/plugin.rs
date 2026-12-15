//! Declarative authentication for tenant packages. No guest code runs here.
use crate::{Error, ExternalFields, PublicMeta, Resolved, SecretFields, descriptor};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    pub label: String,
    pub secret: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Auth {
    Bearer { token: String },
    Header { name: String, value: String },
    Basic { username: String, password: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub id: String,
    pub label: String,
    pub origin: String,
    pub fields: Vec<Field>,
    pub auth: Auth,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_path: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub kinds: Vec<String>,
    #[serde(rename = "type")]
    pub local_id: String,
    #[serde(default = "required")]
    pub required: bool,
}

fn required() -> bool {
    true
}

#[test]
fn reject_ambiguous_destinations_and_untrusted_fields() {
    let mut d: Definition = serde_json::from_value(serde_json::json!({
        "id":"key","label":"Service","origin":"https://example.org",
        "fields":[{"name":"key","label":"Key","secret":true}],
        "auth":{"kind":"header","name":"X-Api-Key","value":"key"}
    }))
    .unwrap();
    let allowed = BTreeSet::from(["example.org".into()]);
    d.validate(&allowed).unwrap();
    assert!(
        d.split(PublicMeta::new(), true, &ExternalFields::new())
            .is_err()
    );
    assert!(
        d.split(PublicMeta::new(), false, &ExternalFields::new())
            .is_ok()
    );
    assert!(
        d.split(
            PublicMeta::from([("key".into(), "x".into())]),
            true,
            &ExternalFields::from([("key".into(), "alias".into())])
        )
        .is_err()
    );
    for path in [
        "//evil.org",
        "/a/../b",
        "/a%2fb",
        "/a?token",
        "/a#b",
        "/\\evil.org",
    ] {
        d.test_path = Some(path.into());
        assert!(d.validate(&allowed).is_err());
    }
    d.test_path = Some("/me".into());
    for origin in [
        "https://example.org:8080",
        "https://evil.org",
        "https://example.org/path",
        "http://example.org",
    ] {
        d.origin = origin.into();
        assert!(d.validate(&allowed).is_err());
    }
    d.origin = "https://example.org".into();
    d.fields[0].secret = false;
    assert!(d.validate(&allowed).is_err());
    d.fields[0].secret = true;
    d.auth = Auth::Header {
        name: "X-Forwarded-Host".into(),
        value: "key".into(),
    };
    assert!(d.validate(&allowed).is_err());
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recipe {
    pub definition: Definition,
    pub bindings: Vec<Binding>,
}

fn identifier(s: &str) -> bool {
    s.len() <= 32
        && s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

fn label(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 80 && !s.contains(char::is_control)
}

impl Definition {
    pub fn host(&self) -> &str {
        self.origin.strip_prefix("https://").unwrap_or_default()
    }

    pub fn validate(&self, hosts: &BTreeSet<String>) -> Result<(), &'static str> {
        let url = url::Url::parse(&self.origin).map_err(|_| "invalid credential origin")?;
        if !identifier(&self.id)
            || !label(&self.label)
            || !hosts.contains(self.host())
            || url.host_str() != Some(self.host())
            || url.origin().ascii_serialization() != self.origin
        {
            return Err("use a valid credential id, label and exact requested HTTPS origin");
        }
        if let Some(path) = &self.test_path
            && (!path.starts_with('/')
                || path.starts_with("//")
                || path.contains(['\\', '?', '#', '%'])
                || path.contains(char::is_control)
                || !url
                    .join(path)
                    .is_ok_and(|u| u.origin() == url.origin() && u.path() == path))
        {
            return Err("invalid plugin credential test path");
        }
        let (secret, public) = match &self.auth {
            Auth::Bearer { token } => (token, None),
            Auth::Basic { username, password } => (password, Some(username)),
            Auth::Header { name, value } => {
                let key = name.to_ascii_lowercase();
                if key.len() > 80
                    || !key.starts_with("x-")
                    || key.len() == 2
                    || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                    || [
                        "x-forward",
                        "x-real-",
                        "x-original",
                        "x-rewrite",
                        "x-http-",
                        "x-method-",
                        "x-proxy",
                        "x-host",
                        "x-envoy",
                        "x-accel",
                        "x-client-ip",
                    ]
                    .iter()
                    .any(|prefix| key.starts_with(prefix))
                {
                    return Err("invalid plugin authentication header");
                }
                (value, None)
            }
        };
        if self.fields.len() != 1 + usize::from(public.is_some())
            || public == Some(secret)
            || !self.fields.iter().any(|f| f.secret && &f.name == secret)
            || public.is_some_and(|p| !self.fields.iter().any(|f| !f.secret && &f.name == p))
            || self.fields.iter().any(|f| {
                !identifier(&f.name)
                    || !label(&f.label)
                    || matches!(
                        f.name.as_str(),
                        "constructor"
                            | "prototype"
                            | "fingerprint"
                            | "origin"
                            | "header"
                            | "tls"
                            | "scope"
                            | "model"
                            | "host"
                            | "port"
                            | "database"
                            | "bucket"
                    )
            })
        {
            return Err("credential fields must match authentication names and secrecy");
        }
        Ok(())
    }

    pub fn split(
        &self,
        fields: PublicMeta,
        creating: bool,
        external: &ExternalFields,
    ) -> Result<(PublicMeta, SecretFields), Error> {
        if fields
            .keys()
            .any(|k| !self.fields.iter().any(|f| f.name == *k))
        {
            return Err(Error::UnknownField);
        }
        for (key, alias) in external {
            if !self.fields.iter().any(|f| f.secret && f.name == *key)
                || !descriptor::valid_external_alias(alias)
            {
                return Err(Error::InvalidExternalField);
            }
        }
        let fields: std::collections::BTreeMap<_, _> = fields
            .into_iter()
            .map(|(name, value)| (name, zeroize::Zeroizing::new(value)))
            .collect();
        let mut public = PublicMeta::new();
        let mut secrets = SecretFields::default();
        for field in &self.fields {
            let value = fields
                .get(&field.name)
                .map(|v| v.as_str())
                .unwrap_or_default();
            if value.len() > 16384 {
                return Err(Error::FieldTooLong("plugin field"));
            }
            if value.is_empty() {
                if creating && !external.contains_key(&field.name)
                    || !field.secret && fields.contains_key(&field.name)
                {
                    return Err(Error::RequiredField("plugin field"));
                }
            } else if field.secret {
                if external.contains_key(&field.name) {
                    return Err(Error::DuplicateSecretSource("plugin secret"));
                }
                if !matches!(self.auth, Auth::Basic { .. })
                    && (value.trim().is_empty()
                        || reqwest::header::HeaderValue::from_str(value).is_err())
                {
                    return Err(Error::InvalidPluginHeader);
                }
                secrets.insert(field.name.clone(), value);
            } else {
                if value.trim().is_empty()
                    || value.contains(':')
                    || value.contains(char::is_control)
                {
                    return Err(Error::RequiredField("Basic username"));
                }
                public.insert(field.name.clone(), value.trim().to_owned());
            }
        }
        Ok((public, secrets))
    }

    /// Convert only after the caller has checked the exact granted type.
    pub fn http(&self, source: &Resolved) -> Result<Resolved, String> {
        let mut public = PublicMeta::from([("origin".into(), self.origin.clone())]);
        let (kind, key, source_key) = match &self.auth {
            Auth::Bearer { token } => ("httpBearer", "token", token),
            Auth::Header { name, value } => {
                public.insert("header".into(), name.clone());
                ("httpHeader", "value", value)
            }
            Auth::Basic { username, password } => {
                public.insert(
                    "username".into(),
                    source
                        .public
                        .get(username)
                        .ok_or("missing Basic username")?
                        .clone(),
                );
                ("httpBasic", "password", password)
            }
        };
        let mut secrets = SecretFields::default();
        let value = source
            .secrets
            .get(source_key)
            .filter(|v| !v.is_empty())
            .ok_or("missing plugin secret")?;
        secrets.insert(key.into(), value);
        Ok(Resolved {
            kind: kind.into(),
            public,
            secrets,
        })
    }
}
