use regex::Regex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MAX_FILES: usize = 256;
pub const MAX_FILE_BYTES: i64 = 8 * 1024 * 1024;
pub const MAX_WORKSPACE_BYTES: i64 = 64 * 1024 * 1024;
const MAX_PATH_BYTES: usize = 512;
const MAX_SEGMENTS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Path(String);

impl Path {
    pub fn parse(path: &str) -> Result<Self, &'static str> {
        validate(path, false)?;
        Ok(Self(path.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Path {
    type Error = &'static str;

    fn try_from(path: String) -> Result<Self, Self::Error> {
        validate(&path, false)?;
        Ok(Self(path))
    }
}

impl From<Path> for String {
    fn from(path: Path) -> Self {
        path.0
    }
}

#[derive(Clone, Debug)]
pub struct Glob(Regex);

impl Glob {
    pub fn parse(glob: &str) -> Result<Self, &'static str> {
        validate(glob, true)?;
        let mut pattern = String::from(r"\A");
        let mut segments = glob.split('/').peekable();
        while let Some(segment) = segments.next() {
            if segment == "**" {
                pattern.push_str("(?:[^/]+/)*");
                if segments.peek().is_none() {
                    pattern.push_str("[^/]+");
                }
                continue;
            }
            if segment.contains("**") {
                return Err("** must be a complete path segment");
            }
            for literal in segment.split_inclusive(['*', '?']) {
                if let Some(prefix) = literal.strip_suffix('*') {
                    pattern.push_str(&regex::escape(prefix));
                    pattern.push_str("[^/]*");
                } else if let Some(prefix) = literal.strip_suffix('?') {
                    pattern.push_str(&regex::escape(prefix));
                    pattern.push_str("[^/]");
                } else {
                    pattern.push_str(&regex::escape(literal));
                }
            }
            if segments.peek().is_some() {
                pattern.push('/');
            }
        }
        pattern.push_str(r"\z");
        Regex::new(&pattern)
            .map(Self)
            .map_err(|_| "invalid workspace glob")
    }

    pub fn matches(&self, path: &str) -> bool {
        self.0.is_match(path)
    }
}

impl PartialEq for Glob {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_str() == other.0.as_str()
    }
}

fn validate(path: &str, glob: bool) -> Result<(), &'static str> {
    if path.len() > MAX_PATH_BYTES || path.split('/').count() > MAX_SEGMENTS {
        return Err("workspace paths allow up to 512 bytes and 32 segments");
    }
    if path.split('/').any(|segment| {
        matches!(segment, "" | "." | "..")
            || segment.eq_ignore_ascii_case(".git")
            || segment.chars().any(|c| {
                c.is_control()
                    || matches!(c, '\\' | ':' | '<' | '>' | '"' | '|')
                    || (!glob && matches!(c, '?' | '*'))
            })
    }) {
        return Err("use a relative workspace path without traversal or reserved components");
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Glob(Vec<Glob>),
    Read(Vec<Path>),
    Write(Vec<WriteFile>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct WriteFile {
    pub path: Path,
    pub object: Uuid,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_relative_and_globs_match_only_their_intended_segments() {
        for path in [
            "",
            "/",
            "../other",
            "reports/../other",
            "reports//x",
            "C:/host",
            "a\\b",
            ".git/config",
            "a/*",
            "x\nz",
        ] {
            assert!(Path::parse(path).is_err(), "{path:?}");
        }
        assert!(Path::parse("reports/März.txt").is_ok());
        assert!(Glob::parse("../**").is_err());
        assert!(Glob::parse("a**b").is_err());
        let glob = Glob::parse("reports/**/item?.txt").unwrap();
        assert!(glob.matches("reports/item1.txt"));
        assert!(glob.matches("reports/daily/raw/item猫.txt"));
        assert!(!glob.matches("reports/daily/raw/item10.txt"));
        assert!(!glob.matches("other/reports/item1.txt"));
        assert!(
            !Glob::parse("reports/*.txt")
                .unwrap()
                .matches("reports/daily/one.txt")
        );
        assert!(
            Glob::parse("reports/**")
                .unwrap()
                .matches("reports/daily/one.txt")
        );
    }
}
