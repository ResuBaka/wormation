use crate::api::pb;
use std::sync::OnceLock;
use wormation_app::changelog::{Availability, parse};

const TEXT: &str = include_str!(concat!(env!("OUT_DIR"), "/CHANGELOG.md"));
const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn response() -> &'static pb::GetChangelogResponse {
    static RESPONSE: OnceLock<pb::GetChangelogResponse> = OnceLock::new();
    RESPONSE.get_or_init(|| {
        let history = parse(TEXT, VERSION);
        let availability = match history.availability {
            Availability::Available => pb::ChangelogAvailability::Available,
            Availability::Partial => pb::ChangelogAvailability::Partial,
            Availability::Unavailable => pb::ChangelogAvailability::Unavailable,
        };
        pb::GetChangelogResponse {
            installed_version: VERSION.into(),
            build_commit: option_env!("WORMATION_COMPILED_COMMIT").map(str::to_owned),
            availability: availability.into(),
            releases: history
                .releases
                .into_iter()
                .map(|r| pb::ChangelogRelease {
                    version: r.version.to_string(),
                    release_date: r.release_date,
                    is_current: r.is_current,
                    yanked: r.yanked,
                    summary: r.summary,
                    compare_url: r.compare_url,
                    sections: r
                        .sections
                        .into_iter()
                        .map(|s| pb::ChangelogSection {
                            title: s.title,
                            items: s.items,
                        })
                        .collect(),
                })
                .collect(),
        }
    })
}

pub fn verify() -> anyhow::Result<()> {
    use sha2::{Digest, Sha256};
    anyhow::ensure!(
        response().availability() == pb::ChangelogAvailability::Available,
        "missing release for {VERSION}"
    );
    println!("{VERSION} {}", hex::encode(Sha256::digest(TEXT)));
    Ok(())
}
