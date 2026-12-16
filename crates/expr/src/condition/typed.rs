use super::{Condition, is_empty};
use crate::{ExprError, Scope, is_template, render};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{cmp::Ordering, sync::LazyLock};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Typed(usize);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    String,
    Number,
    DateTime,
    Boolean,
    Array,
    Object,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Test {
    Exists,
    NotExists,
    IsEmpty,
    IsNotEmpty,
    Equals,
    NotEquals,
    Gt,
    Lt,
    Gte,
    Lte,
    Contains,
    NotContains,
    StartsWith,
    NotStartsWith,
    EndsWith,
    NotEndsWith,
    Regex,
    NotRegex,
    IsTrue,
    IsFalse,
}

struct Entry {
    id: String,
    kind: Kind,
    category: &'static str,
    label: &'static str,
    operand: &'static str,
    test: Test,
}

static CATALOGUE: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    use Test::*;
    let mut entries = Vec::new();
    for (kind, prefix, category, operand) in [
        (Kind::String, "string", "String", "text"),
        (Kind::Number, "number", "Number", "number"),
        (Kind::DateTime, "dateTime", "Date & Time", "timestamp"),
        (Kind::Boolean, "boolean", "Boolean", "boolean"),
        (Kind::Array, "array", "Array", "json"),
        (Kind::Object, "object", "Object", "none"),
    ] {
        let mut add = |suffix: &str, label, test, operand| {
            entries.push(Entry {
                id: format!("{prefix}{suffix}"),
                kind,
                category,
                label,
                operand,
                test,
            })
        };
        add("Exists", "exists", Exists, "none");
        add("NotExists", "does not exist", NotExists, "none");
        add("IsEmpty", "is empty", IsEmpty, "none");
        add("IsNotEmpty", "is not empty", IsNotEmpty, "none");
        if kind == Kind::Object {
            continue;
        }
        if kind == Kind::Boolean {
            add("IsTrue", "is true", IsTrue, "none");
            add("IsFalse", "is false", IsFalse, "none");
        }
        if kind != Kind::Array {
            add("Equals", "is equal to", Equals, operand);
            add("NotEquals", "is not equal to", NotEquals, operand);
        }
        if matches!(kind, Kind::Array | Kind::String) {
            add("Contains", "contains", Contains, operand);
            add("NotContains", "does not contain", NotContains, operand);
        }
        match kind {
            Kind::String => {
                add("StartsWith", "starts with", StartsWith, operand);
                add(
                    "NotStartsWith",
                    "does not start with",
                    NotStartsWith,
                    operand,
                );
                add("EndsWith", "ends with", EndsWith, operand);
                add("NotEndsWith", "does not end with", NotEndsWith, operand);
                add("Regex", "matches regex", Regex, "regex");
                add("NotRegex", "does not match regex", NotRegex, "regex");
            }
            Kind::Number => {
                add("Gt", "is greater than", Gt, operand);
                add("Lt", "is less than", Lt, operand);
                add("Gte", "is greater than or equal to", Gte, operand);
                add("Lte", "is less than or equal to", Lte, operand);
            }
            Kind::DateTime => {
                add("After", "is after", Gt, operand);
                add("Before", "is before", Lt, operand);
                add("AfterOrEqual", "is after or equal to", Gte, operand);
                add("BeforeOrEqual", "is before or equal to", Lte, operand);
            }
            Kind::Array => {
                add("LengthEquals", "length equal to", Equals, "length");
                add(
                    "LengthNotEquals",
                    "length not equal to",
                    NotEquals,
                    "length",
                );
                add("LengthGt", "length greater than", Gt, "length");
                add("LengthLt", "length less than", Lt, "length");
                add(
                    "LengthGte",
                    "length greater than or equal to",
                    Gte,
                    "length",
                );
                add("LengthLte", "length less than or equal to", Lte, "length");
            }
            _ => {}
        }
    }
    entries
});

pub fn catalogue() -> Value {
    Value::Array(
        CATALOGUE
            .iter()
            .map(|e| {
                json!({
                    "value":e.id, "type":e.category, "label":e.label,
                    "arity": if e.operand=="none" {1} else {2}, "operand":e.operand
                })
            })
            .collect(),
    )
}

impl Serialize for Typed {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&CATALOGUE[self.0].id)
    }
}
impl<'de> Deserialize<'de> for Typed {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let id = String::deserialize(deserializer)?;
        CATALOGUE
            .iter()
            .position(|e| e.id == id)
            .map(Self)
            .ok_or_else(|| serde::de::Error::custom("unknown typed operator"))
    }
}

fn pattern(text: &str) -> Result<regex::Regex, ExprError> {
    if text.len() > 4096 {
        return Err(ExprError::Limit("regex exceeds 4 KiB"));
    }
    regex::RegexBuilder::new(text)
        .size_limit(1024 * 1024)
        .build()
        .map_err(|e| ExprError::Regex(e.to_string()))
}

fn number(v: &Value, convert: bool) -> Option<f64> {
    let n = if let Some(n) = v.as_f64() {
        n
    } else if convert {
        serde_json::from_str::<serde_json::Number>(v.as_str()?.trim())
            .ok()?
            .as_f64()?
    } else {
        return None;
    };
    n.is_finite().then_some(n)
}

fn boolean(v: &Value, convert: bool) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::String(s) if convert && s.trim().eq_ignore_ascii_case("true") => Some(true),
        Value::String(s) if convert && s.trim().eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

fn timestamp(v: &Value) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    let s = v.as_str()?;
    if !matches!(s.as_bytes().get(10), Some(b'T' | b't')) {
        return None;
    }
    chrono::DateTime::parse_from_rfc3339(s).ok()
}

fn string(v: Value, convert: bool) -> Option<String> {
    match v {
        Value::String(s) => Some(s),
        Value::Bool(_) | Value::Number(_) if convert => Some(v.to_string()),
        _ => None,
    }
}

fn compare(test: Test, order: Ordering) -> bool {
    match test {
        Test::Equals => order.is_eq(),
        Test::NotEquals => order.is_ne(),
        Test::Gt => order.is_gt(),
        Test::Lt => order.is_lt(),
        Test::Gte => order.is_ge(),
        Test::Lte => order.is_le(),
        _ => unreachable!("not an ordering operator"),
    }
}

fn invalid(expected: &str) -> ExprError {
    ExprError::Evaluation(format!("expected {expected}"))
}

pub type Patterns = std::collections::HashMap<String, regex::Regex>;

impl Typed {
    pub(super) fn validate(
        self,
        raw: &Value,
        condition: &Condition,
        patterns: &mut Patterns,
    ) -> Result<(), ExprError> {
        let e = &CATALOGUE[self.0];
        let left = raw["left"]
            .as_str()
            .ok_or_else(|| invalid("a left operand"))?;
        if !is_template(left)
            && !matches!(
                e.test,
                Test::Exists | Test::NotExists | Test::IsEmpty | Test::IsNotEmpty
            )
        {
            let value = Value::String(left.into());
            let valid = match e.kind {
                Kind::Array => serde_json::from_str::<Vec<Value>>(left).is_ok(),
                Kind::Boolean => boolean(&value, true).is_some(),
                Kind::Number => number(&value, true).is_some(),
                Kind::DateTime => timestamp(&value).is_some(),
                _ => true,
            };
            if !valid {
                return Err(invalid(&format!("{} on the left", e.category)));
            }
        }
        if e.operand == "none" {
            return Ok(());
        }
        let right = &condition.right;
        if !raw["right"].is_string() {
            return Err(invalid("a right operand"));
        }
        if is_template(right) {
            return Ok(());
        }
        let value = Value::String(right.clone());
        match e.operand {
            "number" if number(&value, true).is_none() => Err(invalid("a finite number")),
            "length" if !number(&value, true).is_some_and(|n| n >= 0.0 && n.fract() == 0.0) => {
                Err(invalid("a nonnegative integer"))
            }
            "boolean" if boolean(&value, true).is_none() => Err(invalid("true or false")),
            "timestamp" if timestamp(&value).is_none() => {
                Err(invalid("an RFC 3339 timestamp with offset"))
            }
            "json" if serde_json::from_str::<Value>(right).is_err() => Err(invalid("a JSON value")),
            "regex" if !patterns.contains_key(right) => {
                patterns.insert(right.clone(), pattern(right)?);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub(super) fn evaluate(
        self,
        c: &Condition,
        scope: &Scope,
        convert: bool,
        patterns: &Patterns,
    ) -> Result<bool, ExprError> {
        use Test::*;
        let e = &CATALOGUE[self.0];
        let left = render(&c.left, scope)?;
        match e.test {
            Exists => return Ok(!left.is_null()),
            NotExists => return Ok(left.is_null()),
            IsEmpty => return Ok(is_empty(&left)),
            IsNotEmpty => return Ok(!is_empty(&left)),
            _ => {}
        }
        let fixed_left = !is_template(&c.left);
        let fixed_right = !is_template(&c.right);
        let right = || render(&c.right, scope);
        Ok(match e.kind {
            Kind::Number => {
                let Some(l) = number(&left, convert || fixed_left) else {
                    return Ok(false);
                };
                let r = number(&right()?, convert || fixed_right)
                    .ok_or_else(|| invalid("a finite number"))?;
                compare(e.test, l.partial_cmp(&r).expect("finite"))
            }
            Kind::DateTime => {
                let Some(l) = timestamp(&left) else {
                    return Ok(false);
                };
                let r = timestamp(&right()?)
                    .ok_or_else(|| invalid("an RFC 3339 timestamp with offset"))?;
                compare(e.test, l.cmp(&r))
            }
            Kind::Boolean => {
                let Some(l) = boolean(&left, convert || fixed_left) else {
                    return Ok(false);
                };
                match e.test {
                    IsTrue => l,
                    IsFalse => !l,
                    _ => compare(
                        e.test,
                        l.cmp(
                            &boolean(&right()?, convert || fixed_right)
                                .ok_or_else(|| invalid("true or false"))?,
                        ),
                    ),
                }
            }
            Kind::Array => {
                let left = if fixed_left {
                    serde_json::from_str(&c.left).map_err(|_| invalid("an array"))?
                } else {
                    left
                };
                let Some(items) = left.as_array() else {
                    return Ok(false);
                };
                if e.operand == "json" {
                    let needle = if fixed_right {
                        serde_json::from_str(&c.right).map_err(|_| invalid("JSON"))?
                    } else {
                        right()?
                    };
                    items.contains(&needle) != (e.test == NotContains)
                } else {
                    let n = number(&right()?, convert || fixed_right)
                        .filter(|n| *n >= 0.0 && n.fract() == 0.0)
                        .ok_or_else(|| invalid("a nonnegative integer"))?;
                    compare(
                        e.test,
                        (items.len() as f64).partial_cmp(&n).expect("finite"),
                    )
                }
            }
            Kind::String => {
                let Some(l) = string(left, convert) else {
                    return Ok(false);
                };
                let r = string(right()?, convert).ok_or_else(|| invalid("a string"))?;
                match e.test {
                    Contains | NotContains => l.contains(&r) != (e.test == NotContains),
                    StartsWith | NotStartsWith => l.starts_with(&r) != (e.test == NotStartsWith),
                    EndsWith | NotEndsWith => l.ends_with(&r) != (e.test == NotEndsWith),
                    Regex | NotRegex => {
                        let matched = match patterns.get(&r) {
                            Some(re) => re.is_match(&l),
                            None => pattern(&r)?.is_match(&l),
                        };
                        matched != (e.test == NotRegex)
                    }
                    _ => compare(e.test, l.cmp(&r)),
                }
            }
            Kind::Object => unreachable!("only shared tests"),
        })
    }
}
