use std::collections::{BTreeMap, btree_map::Entry};

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{descriptor, transform::field};
use crate::{Node, NodeContext, NodeDescriptor, NodeError, NodeResult, util::schema};

const MAX_GROUPS: usize = 1_000;
const MAX_KEY_BYTES: usize = 1024;
const DEFAULT_GROUPS: usize = 100;

pub struct ComputeMetrics;

#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Config {
    value_field: String,
    group_by: String,
    max_groups: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            value_field: String::new(),
            group_by: String::new(),
            max_groups: DEFAULT_GROUPS,
        }
    }
}

impl Config {
    fn parse(value: &Value) -> Result<Self, String> {
        let config: Self = if value.is_null() {
            Self::default()
        } else {
            serde_json::from_value(value.clone()).map_err(|error| error.to_string())?
        };
        if !(1..=MAX_GROUPS).contains(&config.max_groups) {
            return Err(format!("maximum groups must be from 1 to {MAX_GROUPS}"));
        }
        Ok(config)
    }
}

#[derive(Default)]
struct Metrics {
    count: u64,
    numeric_count: u64,
    sum: f64,
    correction: f64,
    min: Option<f64>,
    max: Option<f64>,
}

impl Metrics {
    fn add(&mut self, value: Option<f64>) -> Result<(), NodeError> {
        self.count += 1;
        let Some(value) = value else { return Ok(()) };
        self.numeric_count += 1;
        self.min = Some(self.min.map_or(value, |current| current.min(value)));
        self.max = Some(self.max.map_or(value, |current| current.max(value)));
        // Compensated summation keeps small contributions between large values.
        let sum = self.sum + value;
        self.correction += if self.sum.abs() >= value.abs() {
            (self.sum - sum) + value
        } else {
            (value - sum) + self.sum
        };
        self.sum = sum;
        if !self.sum.is_finite() || !self.correction.is_finite() {
            return Err(NodeError::Execution(
                "Compute Metrics sum exceeds the numeric range".into(),
            ));
        }
        Ok(())
    }

    fn output(self, include_numeric: bool) -> Result<Value, NodeError> {
        if !include_numeric {
            return Ok(json!({"count": self.count}));
        }
        let sum = self.sum + self.correction;
        if !sum.is_finite() {
            return Err(NodeError::Execution(
                "Compute Metrics sum exceeds the numeric range".into(),
            ));
        }
        Ok(json!({
            "count": self.count,
            "numericCount": self.numeric_count,
            "sum": sum,
            "average": (self.numeric_count != 0).then(|| sum / self.numeric_count as f64),
            "min": self.min, "max": self.max,
        }))
    }
}

fn group_key(value: &Value) -> Result<String, NodeError> {
    if value.is_object() || value.is_array() {
        return Err(NodeError::Execution(
            "group values must be strings, numbers, booleans, or null".into(),
        ));
    }
    if value
        .as_str()
        .is_some_and(|text| text.len() > MAX_KEY_BYTES)
    {
        return Err(NodeError::Execution(
            "serialized group key exceeds 1024 bytes".into(),
        ));
    }
    let key = value.to_string();
    if key.len() > MAX_KEY_BYTES {
        return Err(NodeError::Execution(
            "serialized group key exceeds 1024 bytes".into(),
        ));
    }
    Ok(key)
}

#[async_trait]
impl Node for ComputeMetrics {
    fn descriptor(&self) -> NodeDescriptor {
        descriptor(
            "core.computeMetrics",
            "Compute Metrics",
            "Data",
            "Count input items and summarize a numeric field, with optional grouping.",
            "calculator",
            schema::form(vec![
                schema::field("valueField", "Numeric field (optional)", "string"),
                schema::field("groupBy", "Group by field (optional)", "string"),
                schema::with(
                    schema::field("maxGroups", "Maximum groups (1–1,000)", "number"),
                    "default",
                    json!(DEFAULT_GROUPS),
                ),
            ]),
        )
    }

    fn check_config(&self, value: &Value) -> Result<(), String> {
        Config::parse(value).map(|_| ())
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let cfg = Config::parse(ctx.config).map_err(NodeError::Config)?;
        let numeric = cfg.value_field.trim();
        let group = cfg.group_by.trim();
        let mut groups = BTreeMap::<String, Metrics>::new();
        for item in ctx.take_main() {
            let key = if group.is_empty() {
                String::new()
            } else {
                group_key(field(&item, group))?
            };
            let at_limit = groups.len() >= cfg.max_groups;
            let metrics = match groups.entry(key) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(_) if at_limit => {
                    return Err(NodeError::Execution(format!(
                        "Compute Metrics exceeded its maximum of {} groups",
                        cfg.max_groups,
                    )));
                }
                Entry::Vacant(entry) => entry.insert(Metrics::default()),
            };
            let value = (!numeric.is_empty())
                .then(|| field(&item, numeric).as_f64())
                .flatten();
            metrics.add(value)?;
        }
        let mut items = Vec::with_capacity(groups.len());
        for (key, metrics) in groups {
            let mut item = metrics.output(!numeric.is_empty())?;
            if !group.is_empty() {
                item["group"] = serde_json::from_str(&key).expect("group key serialized from JSON");
            }
            items.push(item);
        }
        Ok(NodeResult::main(items))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        BuiltinOptions, MAIN, Registry,
        builtin::test_support::{ctx, port},
    };

    #[tokio::test]
    async fn calculates_stable_grouped_and_ungrouped_metrics() {
        let registry = Registry::with_builtins(&BuiltinOptions::default());
        let node = registry.get("core.computeMetrics").unwrap();
        let config = json!({"valueField":"data.amount", "groupBy":"category"});
        let rows = vec![
            json!({"category":"B","data":{"amount":7}}),
            json!({"category":"A","data":{"amount":0}}),
            json!({"category":"A","data":{"amount":10}}),
            json!({"category":"A","data":{"amount":"100"}}),
            json!({"category":"A","data":{"amount":null}}),
            json!({"category":null}),
            json!({}),
        ];
        let output = port(
            node.execute(ctx(&config, rows.clone())).await.unwrap(),
            MAIN,
        );
        assert_eq!(
            output,
            [
                json!({"group":"A","count":4,"numericCount":2,"sum":10.0,"average":5.0,"min":0.0,"max":10.0}),
                json!({"group":"B","count":1,"numericCount":1,"sum":7.0,"average":7.0,"min":7.0,"max":7.0}),
                json!({"group":null,"count":2,"numericCount":0,"sum":0.0,"average":null,"min":null,"max":null}),
            ]
        );
        let config = json!({"valueField":"data.amount"});
        let output = port(
            node.execute(ctx(&config, rows.clone())).await.unwrap(),
            MAIN,
        );
        assert_eq!(
            output,
            [
                json!({"count":7,"numericCount":3,"sum":17.0,"average":17.0/3.0,"min":0.0,"max":10.0})
            ]
        );
        let output = port(node.execute(ctx(&Value::Null, rows)).await.unwrap(), MAIN);
        assert_eq!(output, [json!({"count":7})]);
        assert!(port(node.execute(ctx(&config, vec![])).await.unwrap(), MAIN).is_empty());
    }

    #[tokio::test]
    async fn bounds_group_count_and_key_size_without_limiting_rows_in_a_group() {
        let config = json!({"valueField":"amount", "groupBy":"group", "maxGroups":1});
        let rows = vec![json!({"group":false, "amount":3}); 100_000];
        let output = port(
            ComputeMetrics.execute(ctx(&config, rows)).await.unwrap(),
            MAIN,
        );
        assert_eq!(
            output,
            [
                json!({"group":false,"count":100000,"numericCount":100000,"sum":300000.0,"average":3.0,"min":3.0,"max":3.0})
            ]
        );
        let error = ComputeMetrics
            .execute(ctx(
                &config,
                vec![json!({"group":"A"}), json!({"group":"B"})],
            ))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("maximum of 1 groups"));
        let oversized = json!({"group": "\n".repeat(513)});
        let error = ComputeMetrics
            .execute(ctx(&config, vec![oversized]))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("serialized group key exceeds"));
        let error = ComputeMetrics
            .execute(ctx(&config, vec![json!({"group":[]})]))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("group values must be"));
        let config = json!({"valueField":"amount"});
        let overflow = vec![json!({"amount":1.0e308}); 2];
        let error = ComputeMetrics
            .execute(ctx(&config, overflow))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("sum exceeds"));
        let rows = vec![
            json!({"amount":1.0e16}),
            json!({"amount":1}),
            json!({"amount":-1.0e16}),
        ];
        let output = port(
            ComputeMetrics.execute(ctx(&config, rows)).await.unwrap(),
            MAIN,
        );
        assert_eq!(output[0]["sum"], 1.0);
    }
}
