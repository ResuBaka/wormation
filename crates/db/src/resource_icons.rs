use std::sync::LazyLock;

use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum IconEdit {
    Set { id: String },
    Clear,
}

#[derive(Deserialize)]
struct Catalog {
    choices: Vec<String>,
    aliases: Vec<String>,
}

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("resource_icons.json")).expect("generated icon catalog")
});

pub fn choices() -> &'static [String] {
    &CATALOG.choices
}

pub fn contains(id: &str) -> bool {
    let matches = |key: &String| key.as_str().cmp(id);
    CATALOG.choices.binary_search_by(matches).is_ok()
        || CATALOG.aliases.binary_search_by(matches).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_exact_choices_and_preserves_known_aliases() {
        assert!(choices().len() >= 2241);
        assert!(choices().iter().all(|id| contains(id)));
        assert!(
            crate::internal_tables::TABLE_ICONS
                .iter()
                .all(|id| contains(id))
        );
        assert!(contains("emoji:👩‍💻"));
        assert!(contains("bar-chart-horizontal"));
        assert!(!choices().iter().any(|id| id == "bar-chart-horizontal"));
        assert!(!contains("emoji:👩‍💻📊"));
        assert!(!contains(" <svg> "));
    }
}
