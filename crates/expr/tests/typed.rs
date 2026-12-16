use serde_json::{Value, json};
use wormation_expr::{ConditionGroup, ConditionPatterns, Scope, condition_operators};

fn evaluate(id: &str, left: Value, right: &str, convert: bool) -> Result<bool, String> {
    let raw = json!({"convertTypes":convert,"conditions":[{"left":"{{ $json.x }}","operator":id,"right":right}]});
    let mut patterns = ConditionPatterns::new();
    ConditionGroup::prepare(&raw, "conditions", &mut patterns)?;
    let group: ConditionGroup = serde_json::from_value(raw).unwrap();
    assert_eq!(
        serde_json::to_value(&group).unwrap()["conditions"][0]["operator"],
        id
    );
    let items = [json!({"x":left,"y":"4"})];
    let scope = Scope::bare("r", &Value::Null).item(&items[0], &items, 0);
    group
        .evaluate_prepared(&scope, &patterns)
        .map_err(|e| e.to_string())
}

#[test]
fn all_advertised_operators_are_executable() {
    let catalogue = condition_operators();
    let ops = catalogue.as_array().unwrap();
    assert_eq!(ops.len(), 58);
    for (kind, total) in [
        ("String", 14),
        ("Number", 10),
        ("Date & Time", 10),
        ("Boolean", 8),
        ("Array", 12),
        ("Object", 4),
    ] {
        let rows: Vec<_> = ops.iter().filter(|o| o["type"] == kind).collect();
        assert_eq!(rows.len(), total);
        for (row, label) in
            rows.iter()
                .zip(["exists", "does not exist", "is empty", "is not empty"])
        {
            assert_eq!(row["label"], label)
        }
        for row in rows {
            let id = row["value"].as_str().unwrap();
            let (left, right) = match kind {
                "String" => (json!("ab"), "ab"),
                "Number" => (json!(2), "2"),
                "Date & Time" => (json!("2026-04-01T10:00:00+02:00"), "2026-04-01T08:00:00Z"),
                "Boolean" => (json!(true), "true"),
                "Array" => (json!([2, null]), "2"),
                _ => (json!({"email":null}), ""),
            };
            let expected = matches!(
                row["label"].as_str().unwrap(),
                "exists"
                    | "is not empty"
                    | "is equal to"
                    | "contains"
                    | "starts with"
                    | "ends with"
                    | "matches regex"
                    | "is greater than or equal to"
                    | "is less than or equal to"
                    | "is after or equal to"
                    | "is before or equal to"
                    | "is true"
                    | "length equal to"
                    | "length greater than or equal to"
                    | "length less than or equal to"
            );
            assert_eq!(evaluate(id, left, right, false), Ok(expected), "{id}");
            if row["arity"] == 2 {
                for bad in [Value::Null, json!({"unexpected":1})] {
                    assert_eq!(
                        evaluate(id, bad, "{{ $unknown.fail }}", false),
                        Ok(false),
                        "{id}"
                    );
                }
            }
        }
    }
}

#[test]
fn conversion_and_boundaries() {
    for (op, left, right, convert, want) in [
        ("numberGt", json!(" 5 "), "4", false, false),
        ("numberGt", json!(" 5 "), "4", true, true),
        ("numberGt", json!("4x"), "4", true, false),
        ("numberGt", json!(5), "{{ $json.y }}", true, true),
        ("booleanIsFalse", json!(" FALSE "), "", true, true),
        ("booleanIsFalse", json!(false), "", false, true),
        ("booleanIsNotEmpty", json!(false), "", false, true),
        ("numberIsEmpty", json!(0), "", false, false),
        ("stringEquals", json!(5), "5", true, true),
        ("stringContains", json!([]), "[", true, false),
        ("stringNotEndsWith", json!(null), "x", true, false),
        ("stringIsEmpty", json!(" "), "", true, false),
        ("arrayContains", json!([1]), "\"1\"", true, false),
        (
            "arrayContains",
            json!([{"x":[1]}]),
            r#"{"x":[1]}"#,
            false,
            true,
        ),
        ("arrayLengthGte", json!([[], null]), "2", false, true),
        ("arrayLengthGt", json!([[], null]), "2", false, false),
        (
            "dateTimeBefore",
            json!("2026-04-01T10:00:00+02:00"),
            "2026-04-01T08:30:00Z",
            false,
            true,
        ),
        (
            "dateTimeNotEquals",
            json!("invalid"),
            "2026-04-01T08:30:00Z",
            true,
            false,
        ),
        (
            "objectIsEmpty",
            json!({}),
            "{{ $unknown.fail }}",
            false,
            true,
        ),
        ("objectIsEmpty", json!({"email":null}), "", false, false),
    ] {
        assert_eq!(evaluate(op, left, right, convert), Ok(want), "{op}")
    }
    for (op, right) in [
        ("numberGt", "{{ $json.y }}"),
        ("numberGt", "1e500"),
        ("arrayLengthGt", "-1"),
        ("arrayLengthGte", "1.5"),
        ("dateTimeEquals", "2026-04-01"),
        ("stringRegex", "["),
        ("stringRegex", &"é".repeat(2049)),
        ("stringRegex", "(?:\\w{1000}){1000}"),
    ] {
        assert!(
            evaluate(op, json!(5), right, false).is_err(),
            "{op} {right}"
        )
    }
}
