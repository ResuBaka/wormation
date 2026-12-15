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
    /// Fixed destination. When absent, each credential stores its own
    /// `origin`, which must be on a host approved for the plugin version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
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
    d.validate(&allowed, false).unwrap();
    assert!(
        d.split(
            PublicMeta::new(),
            true,
            &ExternalFields::new(),
            Destinations::hosts(&[])
        )
        .is_err()
    );
    assert!(
        d.split(
            PublicMeta::new(),
            false,
            &ExternalFields::new(),
            Destinations::hosts(&[])
        )
        .is_ok()
    );
    assert!(
        d.split(
            PublicMeta::from([("key".into(), "x".into())]),
            true,
            &ExternalFields::from([("key".into(), "alias".into())]),
            Destinations::hosts(&[])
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
        assert!(d.validate(&allowed, false).is_err());
    }
    d.test_path = Some("/me".into());
    for origin in [
        "https://example.org:8080",
        "https://evil.org",
        "https://example.org/path",
        "http://example.org",
    ] {
        d.origin = Some(origin.into());
        assert!(d.validate(&allowed, false).is_err());
    }
    d.origin = Some("https://example.org".into());
    d.fields[0].secret = false;
    assert!(d.validate(&allowed, false).is_err());
    d.fields[0].secret = true;
    d.auth = Auth::Header {
        name: "X-Forwarded-Host".into(),
        value: "key".into(),
    };
    assert!(d.validate(&allowed, false).is_err());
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

/// Public metadata key holding a credential-supplied origin.
pub const ORIGIN_FIELD: &str = "origin";

/// Where credentials of a plugin version may point: its approved hosts and,
/// with `hosts_from_credentials`, any public HTTPS origin.
#[derive(Clone, Copy, Debug)]
pub struct Destinations<'a> {
    pub hosts: &'a [String],
    pub from_credentials: bool,
}

impl<'a> Destinations<'a> {
    pub fn hosts(hosts: &'a [String]) -> Self {
        Self {
            hosts,
            from_credentials: false,
        }
    }
}

/// The normalized origin `https://<host>` when `value` is exactly such an
/// origin (no port, path, query, fragment or userinfo) on an allowed host.
/// Private networks are rejected again when a request is sent.
pub fn approved_origin(value: &str, destinations: Destinations) -> Option<String> {
    let url = url::Url::parse(value.trim()).ok()?;
    let host = url.host_str()?;
    let origin = url.origin().ascii_serialization();
    (url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.path() == "/"
        && value
            .trim()
            .trim_end_matches('/')
            .eq_ignore_ascii_case(&origin)
        && (destinations.from_credentials || destinations.hosts.iter().any(|h| h == host)))
    .then_some(origin)
}

impl Definition {
    /// The fixed host, if the publisher declared an origin.
    pub fn host(&self) -> Option<&str> {
        self.origin.as_deref()?.strip_prefix("https://")
    }

    /// Whether each credential supplies its own origin.
    pub fn credential_origin(&self) -> bool {
        self.origin.is_none()
    }

    /// Whether this type can be used with the version's current grant.
    pub fn granted(&self, destinations: Destinations) -> bool {
        match self.host() {
            Some(host) => destinations.hosts.iter().any(|h| h == host),
            None => destinations.from_credentials || !destinations.hosts.is_empty(),
        }
    }

    /// The destination of a stored credential under the current grant.
    pub fn destination(
        &self,
        source: &Resolved,
        destinations: Destinations,
    ) -> Result<String, String> {
        match &self.origin {
            Some(origin) if self.granted(destinations) => Ok(origin.clone()),
            Some(_) => Err("plugin credential host is not approved".into()),
            None => source
                .public
                .get(ORIGIN_FIELD)
                .and_then(|origin| approved_origin(origin, destinations))
                .ok_or_else(|| "plugin credential origin is not an approved host".into()),
        }
    }

    /// `hosts` are the requested hosts; `open` is set when the administrator
    /// approves hosts (`tenant_hosts`) or credentials supply them
    /// (`hosts_from_credentials`).
    pub fn validate(&self, hosts: &BTreeSet<String>, open: bool) -> Result<(), &'static str> {
        if !identifier(&self.id) || !label(&self.label) {
            return Err("use a valid credential id, label and exact requested HTTPS origin");
        }
        let url = match &self.origin {
            Some(origin) => {
                let url = url::Url::parse(origin).map_err(|_| "invalid credential origin")?;
                let host = self.host().unwrap_or_default();
                if !hosts.contains(host)
                    || url.host_str() != Some(host)
                    || url.origin().ascii_serialization() != *origin
                {
                    return Err(
                        "use a valid credential id, label and exact requested HTTPS origin",
                    );
                }
                url
            }
            None => {
                if hosts.is_empty() && !open {
                    return Err(
                        "a credential type without origin needs hosts, tenant_hosts or hosts_from_credentials",
                    );
                }
                url::Url::parse("https://destination.invalid").expect("static URL")
            }
        };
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

    /// Splits editor input. `destinations` are the version's current host
    /// grant, used for a credential-supplied origin.
    pub fn split(
        &self,
        mut fields: PublicMeta,
        creating: bool,
        external: &ExternalFields,
        destinations: Destinations,
    ) -> Result<(PublicMeta, SecretFields), Error> {
        let origin = if self.credential_origin() {
            match fields.remove(ORIGIN_FIELD) {
                Some(value) => Some(
                    approved_origin(&value, destinations).ok_or(Error::UnapprovedPluginOrigin)?,
                ),
                None if creating => return Err(Error::RequiredField("origin")),
                None => None,
            }
        } else {
            None
        };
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
        if let Some(origin) = origin {
            public.insert(ORIGIN_FIELD.into(), origin);
        }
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
    /// `destinations` is the version's current grant.
    pub fn http(&self, source: &Resolved, destinations: Destinations) -> Result<Resolved, String> {
        let origin = self.destination(source, destinations)?;
        let mut public = PublicMeta::from([("origin".into(), origin)]);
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

#[test]
fn credential_supplied_origins_follow_the_host_grant() {
    let d: Definition = serde_json::from_value(serde_json::json!({
        "id":"token","label":"Shop token",
        "fields":[{"name":"token","label":"Token","secret":true}],
        "auth":{"kind":"bearer","token":"token"},
        "test_path":"/rest/V1/store/storeViews"
    }))
    .unwrap();
    assert!(d.credential_origin());
    assert!(!serde_json::to_string(&d).unwrap().contains("origin"));
    assert!(d.validate(&BTreeSet::new(), false).is_err());
    d.validate(&BTreeSet::new(), true).unwrap();
    d.validate(&BTreeSet::from(["shop.example".into()]), false)
        .unwrap();

    let hosts = ["shop.example".to_owned(), "b.example".to_owned()];
    let input = |origin: &str| {
        PublicMeta::from([
            ("origin".into(), origin.into()),
            ("token".into(), "secret".into()),
        ])
    };
    let (public, secrets) = d
        .split(
            input("https://Shop.Example/"),
            true,
            &ExternalFields::new(),
            Destinations::hosts(&hosts),
        )
        .unwrap();
    assert_eq!(
        public.get("origin").map(String::as_str),
        Some("https://shop.example")
    );
    for bad in [
        "http://shop.example",
        "https://shop.example:8443",
        "https://shop.example/rest",
        "https://u@shop.example",
        "https://shop.example?x=1",
        "https://other.example",
        "shop.example",
    ] {
        assert_eq!(
            d.split(
                input(bad),
                true,
                &ExternalFields::new(),
                Destinations::hosts(&hosts)
            )
            .err(),
            Some(Error::UnapprovedPluginOrigin),
            "{bad}"
        );
    }
    let only_token = PublicMeta::from([("token".into(), "secret".into())]);
    assert_eq!(
        d.split(
            only_token.clone(),
            true,
            &ExternalFields::new(),
            Destinations::hosts(&hosts)
        )
        .err(),
        Some(Error::RequiredField("origin"))
    );
    assert!(
        d.split(
            only_token,
            false,
            &ExternalFields::new(),
            Destinations::hosts(&hosts)
        )
        .is_ok()
    );

    let resolved = Resolved {
        kind: "plugin:x".into(),
        public,
        secrets,
    };
    let http = d.http(&resolved, Destinations::hosts(&hosts)).unwrap();
    assert_eq!(
        http.public.get("origin").map(String::as_str),
        Some("https://shop.example")
    );
    assert!(
        d.http(&resolved, Destinations::hosts(&["b.example".into()]))
            .is_err(),
        "revoked host"
    );
    assert!(!d.granted(Destinations::hosts(&[])));

    let mut fixed = d.clone();
    fixed.origin = Some("https://shop.example".into());
    assert!(
        fixed.validate(&BTreeSet::new(), true).is_err(),
        "fixed origins must be requested"
    );
    assert!(
        fixed
            .split(
                input("https://shop.example"),
                true,
                &ExternalFields::new(),
                Destinations::hosts(&hosts)
            )
            .is_err()
    );
    assert!(
        fixed.granted(Destinations::hosts(&hosts))
            && !fixed.granted(Destinations::hosts(&["b.example".into()]))
    );

    // hosts_from_credentials: any public https origin, still exact and normalized.
    let open = Destinations {
        hosts: &[],
        from_credentials: true,
    };
    assert!(d.granted(open));
    let (public, secrets) = d
        .split(
            input("https://Any-Shop.example.net/"),
            true,
            &ExternalFields::new(),
            open,
        )
        .unwrap();
    assert_eq!(
        public.get("origin").map(String::as_str),
        Some("https://any-shop.example.net")
    );
    for bad in [
        "http://any.example",
        "https://any.example:8443",
        "https://any.example/x",
        "https://u@any.example",
    ] {
        assert!(
            d.split(input(bad), true, &ExternalFields::new(), open)
                .is_err(),
            "{bad}"
        );
    }
    let resolved = Resolved {
        kind: "plugin:x".into(),
        public,
        secrets,
    };
    assert_eq!(
        d.http(&resolved, open)
            .unwrap()
            .public
            .get("origin")
            .map(String::as_str),
        Some("https://any-shop.example.net")
    );
    assert!(
        d.http(&resolved, Destinations::hosts(&[])).is_err(),
        "grant withdrawn"
    );
    assert!(!fixed.granted(open), "fixed origins still need their host");
}
