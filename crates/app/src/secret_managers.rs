//! Validation shared by manager writes, probes and inline field drafts.
use wormation_credentials::external::vault_path;

pub fn origin(value: &str) -> Result<String, &'static str> {
    let invalid = "Use an HTTPS server URL without credentials, path, query or fragment";
    let url = reqwest::Url::parse(value).map_err(|_| invalid)?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || value.len() > 2048
        || value
            .trim_end_matches('/')
            .split_once("://")
            .is_none_or(|(_, host)| host.contains(['/', '@', '\\']))
    {
        return Err(invalid);
    }
    Ok(url.origin().ascii_serialization())
}
pub fn validate_path(path: &str, key: &str) -> Result<(), &'static str> {
    if !vault_path(path) || key.trim().is_empty() || key.len() > 200 || key.contains('\0') {
        return Err("Enter a relative KV path and a key up to 200 bytes");
    }
    Ok(())
}
