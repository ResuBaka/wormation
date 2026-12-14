#[path = "../build_commit.rs"]
mod build_commit;

fn main() {
    build_commit::emit();
    println!("cargo:rerun-if-changed=../../CHANGELOG.md");
    println!("cargo:rerun-if-env-changed=WORMATION_REQUIRE_CHANGELOG");
    let text = std::fs::read_to_string("../../CHANGELOG.md").unwrap_or_default();
    if text.trim().is_empty() {
        assert!(
            std::env::var("WORMATION_REQUIRE_CHANGELOG").as_deref() != Ok("true"),
            "release requires CHANGELOG.md"
        );
        println!("cargo:warning=CHANGELOG.md unavailable; release history disabled");
    }
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("CHANGELOG.md"), text).unwrap();
}
