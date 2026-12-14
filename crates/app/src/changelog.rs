use semver::Version;
use std::collections::HashMap;

#[derive(Debug, PartialEq)]
pub enum Availability {
    Available,
    Partial,
    Unavailable,
}

pub struct History {
    pub availability: Availability,
    pub releases: Vec<Release>,
}

pub struct Release {
    pub version: Version,
    pub release_date: Option<String>,
    pub yanked: bool,
    pub is_current: bool,
    pub summary: Option<String>,
    pub compare_url: Option<String>,
    pub sections: Vec<Section>,
}

pub struct Section {
    pub title: String,
    pub items: Vec<String>,
}

fn version(text: &str) -> Option<Version> {
    Version::parse(text.strip_prefix('v').unwrap_or(text)).ok()
}

fn heading(line: &str, installed: &Version) -> Option<Release> {
    let mut parts = line.split_whitespace();
    let label = parts.next()?;
    let version = version(
        label
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(label),
    )?;
    let order = version.cmp_precedence(installed);
    if order.is_gt() {
        return None;
    }
    let mut release_date = None;
    let mut yanked = false;
    while let Some(word) = parts.next() {
        match word {
            "[YANKED]" => yanked = true,
            "-" => {
                let date = parts.next()?;
                chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
                release_date = Some(date.to_string());
            }
            _ => return None,
        }
    }
    Some(Release {
        version,
        release_date,
        yanked,
        is_current: order.is_eq(),
        summary: None,
        compare_url: None,
        sections: vec![],
    })
}

fn append(text: &mut String, line: &str) {
    if !text.is_empty() {
        text.push(' ');
    }
    text.push_str(line.trim());
}

pub fn parse(input: &str, installed: &str) -> History {
    let mut history = History {
        availability: Availability::Unavailable,
        releases: vec![],
    };
    let Some(installed) = version(installed) else {
        return history;
    };
    let mut links = HashMap::new();
    let mut active = None;
    for line in input.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            // Every heading closes the previous release, even if malformed or excluded.
            active = if let Some(release) = heading(title, &installed) {
                history.releases.push(release);
                history.releases.last_mut()
            } else {
                None
            };
            continue;
        }
        if let Some((label, target)) = line.strip_prefix('[').and_then(|s| s.split_once("]:")) {
            let url = target.trim();
            if let Some(key) = version(label)
                && url.starts_with("https://")
                && !url.contains(char::is_whitespace)
                && reqwest::Url::parse(url).is_ok()
            {
                links.insert(key, url.to_owned());
            }
            continue;
        }
        let Some(release) = active.as_deref_mut() else {
            continue;
        };
        if let Some(title) = line.strip_prefix("### ") {
            release.sections.push(Section {
                title: title.trim().to_owned(),
                items: vec![],
            });
        } else if let Some(section) = release.sections.last_mut() {
            if let Some(item) = line
                .strip_prefix(['-', '*', '+'])
                .and_then(|s| s.strip_prefix(' '))
            {
                section.items.push(item.trim().to_owned());
            } else if line.starts_with(char::is_whitespace)
                && !line.trim().is_empty()
                && let Some(item) = section.items.last_mut()
            {
                append(item, line);
            }
        } else if !line.trim().is_empty() {
            append(release.summary.get_or_insert_default(), line);
        }
    }
    for release in &mut history.releases {
        release.compare_url = links.remove(&release.version);
    }
    history
        .releases
        .sort_by(|a, b| b.version.cmp_precedence(&a.version));
    if let Some(first) = history.releases.first() {
        history.availability = if first.is_current {
            Availability::Available
        } else {
            Availability::Partial
        };
    }
    history
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "## [Unreleased]\nfuture\n## v1.2.0\nInitial release.\n## [1.10.0] - 2026-01-02 [YANKED]\n### Added\n- one\n  two\n### Other\n* three\n## [1.11.0]\nnew\n## [v1.11.0-rc.1]\nrc\n[1.10.0]: https://example.org/diff\n[1.2.0]: javascript:bad";

    #[test]
    fn filters_and_preserves_structure() {
        let h = parse(SAMPLE, "v1.10.0");
        assert_eq!(h.availability, Availability::Available);
        assert_eq!(h.releases.len(), 2);
        let r = &h.releases[0];
        assert!(r.is_current && r.yanked);
        assert_eq!(r.release_date.as_deref(), Some("2026-01-02"));
        assert_eq!(r.compare_url.as_deref(), Some("https://example.org/diff"));
        assert_eq!(r.sections[0].items, ["one two"]);
        assert_eq!(r.sections[1].title, "Other");
        assert_eq!(r.sections[1].items, ["three"]);
        let old = &h.releases[1];
        assert_eq!(old.summary.as_deref(), Some("Initial release."));
        assert!(old.release_date.is_none() && old.compare_url.is_none() && !old.is_current);
    }

    #[test]
    fn respects_prerelease_precedence_and_missing_versions() {
        let h = parse(SAMPLE, "1.11.0-rc.1");
        assert_eq!(h.releases.len(), 3);
        assert!(h.releases[0].is_current);
        let partial = parse(SAMPLE, "1.11.0-beta.2");
        assert_eq!(partial.availability, Availability::Partial);
        assert_eq!(partial.releases.len(), 2);
        for (text, installed) in [
            ("", "1.0.0"),
            ("## [broken]", "1.0.0"),
            (SAMPLE, "bad"),
            (SAMPLE, "0.1.0"),
        ] {
            let h = parse(text, installed);
            assert_eq!(h.availability, Availability::Unavailable);
            assert!(h.releases.is_empty());
        }
    }

    #[test]
    fn workspace_release_is_documented() {
        let h = parse(
            include_str!("../../../CHANGELOG.md"),
            env!("CARGO_PKG_VERSION"),
        );
        assert_eq!(h.availability, Availability::Available);
        assert!(h.releases[0].is_current);
    }
}
