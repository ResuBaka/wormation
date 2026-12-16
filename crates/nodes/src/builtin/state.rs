use super::descriptor;
use crate::{Node, NodeContext, NodeDescriptor, NodeError, NodeResult};
use async_trait::async_trait;
use serde_json::{Value, json};
use wormation_engine::state::{
    Batch, Condition, Operation, SAFE, Stack, VALUE_LIMIT, Variable, valid_name,
};
use wormation_expr::{Scope, render_bounded_value};

pub enum StateNode {
    Variable,
    Stack,
}

impl StateNode {
    fn prepare(&self, c: &Value, scope: Option<&Scope<'_>>) -> Result<Batch, String> {
        let stack = matches!(self, Self::Stack);
        let text = |key: &str, default: &str| -> Result<String, String> {
            match c.get(key) {
                None => Ok(default.to_owned()),
                Some(Value::String(s)) => Ok(s.clone()),
                _ => Err(format!("state.invalid: invalid {key}")),
            }
        };
        let name = text("name", if stack { "main" } else { "" })?;
        let field = text("resultField", if stack { "stack" } else { "variable" })?;
        if !valid_name(&name) || !valid_name(&field) {
            return Err("state.invalid: enter a literal name and result field using letters, digits and underscores (1–64, no leading digit)".into());
        }
        let render = |value: &Value| -> Result<Value, String> {
            let result = if let Some(scope) = scope {
                render_bounded_value(value, scope, VALUE_LIMIT)
                    .map_err(|_| "state.invalid: expression failed or exceeds 16 KiB")?
            } else {
                value.clone()
            };
            if serde_json::to_vec(&result)
                .map_err(|_| "state.invalid")?
                .len()
                > VALUE_LIMIT
            {
                return Err("state.quota: value exceeds 16 KiB".into());
            }
            Ok(result)
        };
        let value = || {
            let raw = c.get("value").ok_or("state.invalid: enter a JSON value")?;
            if let Some(s) = raw.as_str() {
                if s.trim_start().starts_with("{{") {
                    return render(raw);
                }
                let parsed = serde_json::from_str(s)
                    .map_err(|_| "state.invalid: expected JSON or an expression")?;
                render(&parsed)
            } else {
                render(raw)
            }
        };
        let condition = |set: bool| match text("condition", "always")?.as_str() {
            "always" => Ok(Condition::Always),
            "absent" if set => Ok(Condition::Absent),
            "revision" => render(&c["revision"])?
                .as_str()
                .filter(|s| !s.is_empty())
                .map(|s| Condition::Revision(s.into()))
                .ok_or_else(|| "state.invalid: supply a revision".to_string()),
            _ => Err("state.invalid: invalid condition".into()),
        };
        let op = text("operation", if stack { "push" } else { "get" })?;
        let operation = if stack {
            Operation::Stack(match op.as_str() {
                "push" => Stack::Push(value()?),
                "peek" => Stack::Peek,
                "pop" => Stack::Pop,
                "size" => Stack::Size,
                "clear" => Stack::Clear,
                _ => return Err("state.invalid: invalid stack operation".into()),
            })
        } else {
            let tenant = match text("scope", "flow")?.as_str() {
                "flow" => false,
                "tenant" => true,
                _ => return Err("state.invalid: choose Flow or Tenant".into()),
            };
            let action = match op.as_str() {
                "get" => Variable::Get,
                "set" => Variable::Set(value()?, condition(true)?),
                "delete" => Variable::Delete(condition(false)?),
                "increment" => {
                    let delta = render(c.get("delta").unwrap_or(&json!(1)))?;
                    let n = if scope.is_none()
                        && delta.as_str().is_some_and(wormation_expr::is_template)
                    {
                        1
                    } else {
                        delta
                            .as_i64()
                            .or_else(|| delta.as_str()?.parse().ok())
                            .filter(|n| (-SAFE..=SAFE).contains(n))
                            .ok_or("state.type: enter a safe integer")?
                    };
                    Variable::Increment(n)
                }
                _ => return Err("state.invalid: invalid variable operation".into()),
            };
            Operation::Variable { tenant, action }
        };
        Ok(Batch {
            name,
            field,
            operation,
            items: vec![],
        })
    }
}

#[async_trait]
impl Node for StateNode {
    fn descriptor(&self) -> NodeDescriptor {
        let stack = matches!(self, Self::Stack);
        let mut fields = if stack {
            vec![]
        } else {
            vec![
                json!({"name":"scope","type":"select","label":"Scope","default":"flow","options":[{"value":"flow","label":"This flow"},{"value":"tenant","label":"Tenant (shared with every workflow)"}]}),
            ]
        };
        let ops = if stack {
            vec!["Push", "Peek", "Pop", "Size", "Clear"]
        } else {
            vec!["Get", "Set", "Increment", "Delete"]
        };
        let options: Vec<_> = ops
            .iter()
            .map(|label| json!({"label":label,"value":label.to_lowercase()}))
            .collect();
        let mut name = json!({"name":"name","label":"Name","type":"string","required":true});
        if stack {
            name["default"] = json!("main");
        }
        fields.extend([name,json!({"name":"operation","type":"select","label":"Operation","options":options,"default":ops[0].to_lowercase()}),
            json!({"name":"value","label":"JSON value or expression (first item)","type":"code","required":true,"expression":true,"placeholder":"{{ $json.id }}","showIf":{"operation":["set","push"]}})]);
        if !stack {
            fields.extend([
                json!({"name":"delta","type":"string","label":"Amount (first item)","default":"1","expression":true,"showIf":{"operation":["increment"]}}),
                json!({"name":"condition","type":"select","label":"Write condition","default":"always","options":[{"label":"Always","value":"always"},{"label":"If absent (Set only)","value":"absent"},{"label":"If revision matches","value":"revision"}],"showIf":{"operation":["set","delete"]}}),
                json!({"name":"revision","label":"Expected revision","type":"string","expression":true,"required":true,"showIf":{"operation":["set","delete"],"condition":["revision"]}})
            ]);
        }
        fields.push(json!({"name":"resultField","label":"Result field","type":"string","default":if stack{"stack"}else{"variable"}}));
        for field in &mut fields {
            field["runtimeExpression"] = json!(false);
        }
        let schema = json!({"fields":fields,"examples":if stack{json!([{"name":"orders","operation":"push","value":"{{ $json.orderId }}"}])}else{json!([{"name":"cursor","operation":"get"}])}});
        if stack {
            descriptor(
                "core.stack",
                "Stack",
                "Data",
                "Store temporary JSON in a last-in-first-out stack for this run.",
                "layers-plus",
                schema,
            )
        } else {
            descriptor(
                "core.variable",
                "Variable",
                "Data",
                "Read or change small non-secret values shared across runs.",
                "variable",
                schema,
            )
        }
    }
    fn check_config(&self, c: &Value) -> Result<(), String> {
        self.prepare(c, None).map(drop)
    }
    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let items = ctx.take_main();
        let Some(first) = items.first() else {
            return Ok(NodeResult::main(items));
        };
        let mut batch = self
            .prepare(ctx.config, Some(&ctx.scope().item(first, &items, 0)))
            .map_err(NodeError::Config)?;
        if items
            .iter()
            .any(|v| !v.is_object() || v.get(&batch.field).is_some())
        {
            return Err(NodeError::Config(
                "state.collision: choose an unused result field".into(),
            ));
        }
        batch.items = items;
        Ok(NodeResult::State(batch))
    }
}
