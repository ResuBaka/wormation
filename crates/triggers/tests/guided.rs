use wormation_triggers::Cron;

#[test]
fn picker_matches_pinned_timezone_database() {
    let names: std::collections::BTreeSet<_> =
        chrono_tz::TZ_VARIANTS.iter().map(|tz| tz.name()).collect();
    assert_eq!(
        include_str!("../../../admin-ui/src/lib/timezones.json").trim(),
        serde_json::to_string_pretty(&names).unwrap(),
        "regenerate with the timezones example"
    );
}

#[test]
fn guided_schedules_fire_at_the_expected_local_time() {
    let fixtures: Vec<[String; 4]> = serde_json::from_str(include_str!(
        "../../../admin-ui/src/flow/fields/schedule.fixtures.json"
    ))
    .unwrap();
    for [expression, timezone, after, next] in fixtures {
        let cron = Cron::parse(&serde_json::json!({"expression":expression, "timezone":timezone}))
            .unwrap();
        assert_eq!(
            cron.next_after(after.parse().unwrap()).unwrap(),
            Some(next.parse().unwrap()),
            "{expression}"
        );
    }
}
