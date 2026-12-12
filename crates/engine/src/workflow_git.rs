use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub repository: String,
    pub branch: String,
    pub credential: Uuid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub target: Target,
    pub operation: Operation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    Clone,
    Pull,
    Commit(String),
    Push,
}

pub fn repository(value: &str) -> Result<Url, &'static str> {
    let url = Url::parse(value).map_err(|_| "provide a Git repository HTTPS URL")?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() == "/"
        || value.len() > 2048
    {
        return Err("provide an HTTPS repository URL without credentials, query or fragment");
    }
    Ok(url)
}

pub fn validate_branch(branch: &str) -> Result<(), &'static str> {
    if branch.len() > 128
        || branch.is_empty()
        || branch.starts_with('-')
        || branch.contains("..")
        || !branch
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte))
        || branch.split('/').any(|part| {
            part.is_empty()
                || part.starts_with('.')
                || part.ends_with('.')
                || part.ends_with(".lock")
        })
    {
        return Err("provide a valid Git branch name, such as main");
    }
    Ok(())
}
