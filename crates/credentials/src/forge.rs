//! Shared destination and authentication contract for source-code hosts.
use crate::Resolved;
use reqwest::header::HeaderValue;
use url::Url;
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    GitHub,
    GitLab,
    Forgejo,
}

impl Provider {
    pub fn from_kind(kind: &str) -> Option<Self> {
        match kind {
            "githubApi" => Some(Self::GitHub),
            "gitlabApi" => Some(Self::GitLab),
            "forgejoApi" => Some(Self::Forgejo),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::GitHub => "github",
            Self::GitLab => "gitlab",
            Self::Forgejo => "forgejo",
        }
    }
    pub fn api_path(self) -> &'static str {
        match self {
            Self::GitHub => "/",
            Self::GitLab => "/api/v4/",
            Self::Forgejo => "/api/v1/",
        }
    }
    pub fn header(
        self,
        credential: &Resolved,
    ) -> Result<(&'static str, HeaderValue), &'static str> {
        if Self::from_kind(&credential.kind) != Some(self) {
            return Err("wrong API credential type");
        }
        let token = credential
            .secrets
            .get("token")
            .filter(|s| !s.is_empty())
            .ok_or("missing API token")?;
        let (key, prefix) = match self {
            Self::GitLab => ("PRIVATE-TOKEN", ""),
            Self::GitHub => ("Authorization", "Bearer "),
            Self::Forgejo => ("Authorization", "token "),
        };
        let raw = Zeroizing::new(format!("{prefix}{token}"));
        let mut header = HeaderValue::from_str(&raw).map_err(|_| "invalid API token")?;
        header.set_sensitive(true);
        Ok((key, header))
    }
    pub fn api_root(self, credential: &Resolved) -> Option<String> {
        let base = root(credential.public.get("baseUrl")?)?;
        Some(format!("{base}{}", self.api_path()))
    }
}

pub fn root(input: &str) -> Option<String> {
    let raw = input.trim().trim_end_matches('/');
    let (scheme, rest) = raw.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https")
        || raw.len() > 2048
        || raw.contains(['@', '?', '#', '\\', '%'])
        || raw.chars().any(char::is_whitespace)
        || rest.starts_with('/')
        || rest.split('/').skip(1).any(|s| {
            matches!(s, "" | "." | "..")
                || s.len() > 255
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
    {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    Some(url.as_str().trim_end_matches('/').into())
}
