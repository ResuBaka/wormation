// Regenerate: cargo run -q -p wormation-triggers --example timezones > admin-ui/src/lib/timezones.json
fn main() {
    let names: std::collections::BTreeSet<_> =
        chrono_tz::TZ_VARIANTS.iter().map(|tz| tz.name()).collect();
    println!("{}", serde_json::to_string_pretty(&names).unwrap());
}
