use crate::functions::Function;

impl Function {
    pub fn parameters(&self) -> impl Iterator<Item = (&'static str, &'static [&'static str])> {
        let (_, args) = self.signature.split_once('(').expect("catalog signature");
        args.trim_end_matches(')')
            .split(", ")
            .filter(|s| !s.is_empty())
            .map(|label| {
                let choices: &'static [&'static str] =
                    match (self.name, label.trim_end_matches('?')) {
                        ("add" | "sub" | "plus" | "minus", "unit") => &[
                            "milliseconds",
                            "seconds",
                            "minutes",
                            "hours",
                            "days",
                            "weeks",
                            "months",
                            "years",
                            "millisecond",
                            "second",
                            "minute",
                            "hour",
                            "day",
                            "week",
                            "month",
                            "year",
                        ],
                        ("startOf", "unit") => &[
                            "day", "week", "month", "year", "days", "weeks", "months", "years",
                        ],
                        ("diff", "unit") => &["seconds", "minutes", "hours", "days"],
                        ("toUnix" | "fromUnix", "unit") => &["seconds", "milliseconds"],
                        ("hash", "algorithm") => &["sha256", "md5"],
                        _ => &[],
                    };
                (label, choices)
            })
    }

    pub fn result_type(&self) -> &'static str {
        match self.name {
            "contains" | "startsWith" | "endsWith" | "includes" | "isEmpty" | "isNumber" => {
                "boolean"
            }
            "length" | "sum" | "toUnix" | "diff" => "number",
            "avg" => "number or null",
            "keys" | "values" | "split" => "array",
            "first" | "last" | "findBy" | "defaultIfEmpty" | "parseJson" => "JSON",
            "slice" => "text or array",
            "format" | "join" => "text",
            _ => match self.group {
                "Numbers" => "number",
                "Arrays" => "array",
                "Objects" => "object",
                _ => "text",
            },
        }
    }

    pub fn example(&self) -> String {
        let args = match self.name {
            "now" | "uuid" => "",
            "today" => "\"Europe/Berlin\"",
            "add" | "plus" | "sub" | "minus" => "$now, 15, \"minutes\"",
            "startOf" => "$now, \"week\", \"Europe/Berlin\"",
            "fromUnix" => "-1, \"milliseconds\"",
            "toUnix" | "toIso" | "parseDate" => "\"2024-02-29\"",
            "formatDate" => "$now, \"%Y-%m-%d\"",
            "addDays" => "$now, 1",
            "diff" => "$now, $now.sub(2, \"hours\"), \"minutes\"",
            "compact" => "[null, false, 0, null]",
            "chunk" => "[1, 2, 3], 2",
            "defaultIfEmpty" => "\"\", \"guest\"",
            "endsWith" => "\"report.csv\", \".csv\"",
            "clamp" => "15, 0, 10",
            "split" => "\"a,b\", \",\"",
            "replace" => "\"hello\", \"h\", \"H\"",
            "contains" | "startsWith" => "\"hello\", \"he\"",
            "slice" => "\"hello\", 1, 3",
            "padStart" => "\"7\", 3, \"0\"",
            "toNumber" => "\"42\"",
            "min" | "max" => "2, 4",
            "map" | "sort" => "[{\"id\":1}], \"id\"",
            "filter" => "[{\"id\":1}], \"id\", 1",
            "mapBy" => "[1, 2], $value * 2",
            "filterBy" | "findBy" => "[1, 2], $value > 1",
            "includes" => "[1, 2], 2",
            "flatten" => "[[1], [2]]",
            "pick" | "omit" => "{\"a\":1}, [\"a\"]",
            "merge" => "{\"a\":1}, {\"b\":2}",
            "parseJson" => "\"[1,2]\"",
            "isNumber" => "42",
            _ => match self.group {
                "Numbers" => "3.5",
                "Arrays" => "[1, 2, 2]",
                "Objects" => "{\"a\":1}",
                _ => "\" Hello \"",
            },
        };
        format!("{}({args})", self.name)
    }

    pub fn example_result(&self) -> String {
        use crate::{Scope, evaluate_at};
        let now = chrono::DateTime::from_timestamp(1767225900, 0).unwrap();
        evaluate_at(
            &self.example(),
            &Scope::bare("", &serde_json::Value::Null),
            now,
        )
        .map(|v| v.to_string())
        .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use crate::{CompiledExpression, FUNCTIONS, Scope, evaluate, render_at};
    use serde_json::{Value, json};

    #[test]
    fn date_shift_aliases() {
        let scope = Scope::bare("", &Value::Null);
        let now = "2026-01-01T00:05:00Z".parse().unwrap();
        let eval = |s: &str| crate::evaluate_at(s, &scope, now);
        for name in ["sub", "minus"] {
            assert_eq!(
                eval(&format!("$now.{name}(15,'minutes')")).unwrap(),
                "2025-12-31T23:50:00+00:00"
            );
            assert_eq!(
                eval(&format!("{name}('2024-03-31',1,'month')")).unwrap(),
                "2024-02-29T00:00:00+00:00"
            );
            for args in [
                "1.5,'days'",
                "1,'bad'",
                "1,'day','Bad/Zone'",
                "9007199254740991,'years'",
            ] {
                assert!(eval(&format!("$now.{name}({args})")).is_err());
            }
            assert!(
                eval(&format!(
                    "{name}('2026-03-30T02:30:00',1,'day','Europe/Berlin')"
                ))
                .is_err()
            );
        }
        for unit in [
            "milliseconds",
            "seconds",
            "minutes",
            "hours",
            "days",
            "weeks",
            "months",
            "years",
        ] {
            for n in [-1, 0, 1] {
                let expected = eval(&format!("add($now,{},'{unit}')", -n)).unwrap();
                for (name, amount) in [("sub", n), ("minus", n), ("plus", -n)] {
                    assert_eq!(
                        eval(&format!("{name}($now,{amount},'{unit}')")).unwrap(),
                        expected
                    );
                    assert_eq!(
                        eval(&format!("$now.{name}({amount},'{unit}')")).unwrap(),
                        expected
                    );
                }
            }
        }
        assert_eq!(
            eval("$now.minus(1,'day').startOf('day').plus(1,'hour')").unwrap(),
            "2025-12-31T01:00:00+00:00"
        );
    }

    #[test]
    fn examples_and_clock() {
        for f in FUNCTIONS {
            assert!(!f.example_result().is_empty(), "{}", f.example());
        }
        let now = "2026-01-01T00:05:00Z".parse().unwrap();
        let scope = Scope::bare("", &Value::Null);
        let compiled = CompiledExpression::parse("$now.add(-15, 'minutes')").unwrap();
        assert_eq!(
            compiled.evaluate_at(&scope, now).unwrap(),
            "2025-12-31T23:50:00+00:00"
        );
        assert_ne!(
            compiled
                .evaluate_at(&scope, now + chrono::Duration::days(1))
                .unwrap(),
            compiled.evaluate_at(&scope, now).unwrap()
        );
        assert_eq!(render_at("{{ $now }} {{ now() }} {{ today() }} {{ diff($now, now()) }} {{ add($now,-15,'minutes') }}",&scope,now).unwrap(),"2026-01-01T00:05:00+00:00 2026-01-01T00:05:00+00:00 2026-01-01 0 2025-12-31T23:50:00+00:00");
        assert_eq!(
            render_at("{{ mapBy([1,2], diff($now, now())) }}", &scope, now).unwrap(),
            json!([0, 0])
        );
    }

    #[test]
    fn chunk_accounts_for_added_wrappers_before_copying() {
        // 10,000 strings of 100 bytes fit; wrapping each in an array would exceed 1 MiB.
        let rows = Value::Array(vec![Value::String("x".repeat(100)); 10_000]);
        let args = [rows, json!(1)];
        assert!(crate::value_size(&args[0]).is_ok());
        assert_eq!(
            crate::functions::call("chunk", &args, chrono::Utc::now()).unwrap_err(),
            crate::ExprError::Limit("chunk output size")
        );
    }

    #[test]
    fn date_and_helper_edges() {
        let scope = Scope::bare("", &Value::Null);
        for (expr, expected) in [
            (
                "add('2026-03-28T12:00:00+01:00',1,'day','Europe/Berlin')",
                "2026-03-29T12:00:00+02:00",
            ),
            (
                "add('2026-03-28T12:00:00+01:00',24,'hours','Europe/Berlin')",
                "2026-03-29T13:00:00+02:00",
            ),
            ("add('2024-01-31',1,'month')", "2024-02-29T00:00:00+00:00"),
            ("add('2024-02-29',-1,'years')", "2023-02-28T00:00:00+00:00"),
            ("startOf('2026-01-01','week')", "2025-12-29T00:00:00+00:00"),
        ] {
            assert_eq!(evaluate(expr, &scope).unwrap(), expected);
        }
        assert_eq!(
            evaluate("fromUnix(-1,'milliseconds').toUnix()", &scope).unwrap(),
            -1
        );
        assert_eq!(
            evaluate("compact([null,false,0,'',0]).chunk(3)", &scope).unwrap(),
            json!([[false, 0, ""], [0]])
        );
        assert_eq!(
            evaluate(
                "mapBy([false,0,' ',null,[],{}], defaultIfEmpty($value,1))",
                &scope
            )
            .unwrap(),
            json!([false, 0, " ", 1, 1, 1])
        );
        assert_eq!(
            evaluate("['A'.endsWith('a'),clamp(4,1,3),chunk([],1)]", &scope).unwrap(),
            json!([false, 3, []])
        );
        for expr in [
            "add('2026-03-28T02:30:00',1,'day','Europe/Berlin')",
            "add('2026-10-24T02:30:00',1,'day','Europe/Berlin')",
            "startOf($now,'minute')",
            "add($now,9007199254740991,'hours')",
            "fromUnix(9007199254740992)",
            "chunk([],0)",
            "chunk([],1.1)",
            "clamp(1,2,1)",
            "endsWith(1,'x')",
        ] {
            assert!(evaluate(expr, &scope).is_err(), "{expr}");
        }
    }
}
