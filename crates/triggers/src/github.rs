use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, valid_path};

pub const KIND: &str = "trigger.githubIssues";
pub const REGISTRATION: &str = "github_issues";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issues {
    pub path: String,
    #[serde(deserialize_with = "list")]
    pub repositories: Vec<String>,
    #[serde(deserialize_with = "list")]
    pub actions: Vec<String>,
}

fn list<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Input {
        List(Vec<String>),
        Text(String),
    }
    let values = match Input::deserialize(input)? {
        Input::List(values) => values,
        Input::Text(text) => text.split(',').map(str::to_owned).collect(),
    };
    Ok(values
        .into_iter()
        .map(|value| value.trim().to_ascii_lowercase())
        .collect())
}

impl Issues {
    pub fn parse(config: &Value) -> Result<Self, Error> {
        let mut config: Self = serde_json::from_value(config.clone())?;
        if !valid_path(&config.path) {
            return Err(Error::Path);
        }
        if config.repositories.is_empty()
            || config.repositories.len() > 100
            || config.repositories.iter().any(|repo| {
                repo.len() > 150
                    || !repo.contains('/')
                    || repo.matches('/').count() != 1
                    || !valid_path(repo)
            })
        {
            return Err(Error::GitHub("enter 1 to 100 repositories as owner/repo"));
        }
        if config.actions.is_empty()
            || config.actions.len() > 32
            || config.actions.iter().any(|action| {
                action.is_empty()
                    || action.len() > 40
                    || !action
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
            })
        {
            return Err(Error::GitHub(
                "enter 1 to 32 issue actions, such as opened or closed",
            ));
        }
        config.repositories.sort_unstable();
        config.repositories.dedup();
        config.actions.sort_unstable();
        config.actions.dedup();
        Ok(config)
    }

    pub fn matches(&self, repository: &str, action: &str) -> bool {
        self.repositories
            .iter()
            .any(|value| value.eq_ignore_ascii_case(repository))
            && self.actions.iter().any(|value| value == action)
    }
}
