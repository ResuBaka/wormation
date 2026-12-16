use super::*;
use select::Selection;

pub(super) struct Extended(pub Database);

#[async_trait]
impl Node for Extended {
    fn descriptor(&self) -> NodeDescriptor {
        let mut d = self.0.descriptor();
        let schema = &mut d.config_schema;
        for field in schema["fields"].as_array_mut().unwrap() {
            match field["name"].as_str() {
                Some("operation") => field["options"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"value":"exists","label":"Record Exists"})),
                Some("databaseTarget" | "databaseSelect") => field["showIf"]["operation"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!("exists")),
                _ => {}
            }
        }
        schema["examples"].as_array_mut().unwrap().push(json!({
            "operation":"exists","namespace":if matches!(self.0,Database::Postgres) {"public"} else {"shop"},
            "relation":"customers","filters":[{"column":"customer_id","operator":"eq","value":"{{ $json.id }}"}]
        }));
        d
    }

    fn output_ports(&self, config: &Value) -> Vec<String> {
        if operation(config) == "exists" {
            vec!["true".into(), "false".into()]
        } else {
            self.0.output_ports(config)
        }
    }

    fn check_config(&self, config: &Value) -> Result<(), String> {
        match operation(config) {
            "exists" => Selection::target(self.0, config).map(drop),
            "query" | "execute" | "select" | "insert" | "upsert" => self.0.check_config(config),
            _ => Err("select a database operation".into()),
        }
    }

    fn check_config_with_bindings(
        &self,
        config: &Value,
        bindings: &Map<String, Value>,
    ) -> Result<(), String> {
        if operation(config) != "exists" {
            return self.0.check_config_with_bindings(config, bindings);
        }
        let mut checked = config.clone();
        for name in ["namespace", "relation"] {
            if bindings.contains_key(name) {
                checked[name] = json!("bound");
            }
        }
        if bindings.contains_key("filters") {
            checked["filters"] = json!([]);
        }
        Selection::check_bound_filters(self.0, &checked, bindings)?;
        self.check_config(&checked)
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        if operation(ctx.config) != "exists" {
            return self.0.execute(ctx).await;
        }
        let target = Selection::target(self.0, ctx.config).map_err(NodeError::Config)?;
        let items = ctx.take_main();
        let mut yes = Vec::new();
        let mut no = Vec::new();
        if !items.is_empty() {
            let credential = crate::credential(&ctx, self.0.credential_kind()).await?;
            let scope = ctx.scope();
            let batch = async {
                let mut conn = self
                    .0
                    .connect(&credential)
                    .await
                    .map_err(NodeError::Execution)?;
                let redact = |e: sqlx::Error| {
                    NodeError::Execution(credential.secrets.redact(&e.to_string()))
                };
                let mut tx = conn.begin().await.map_err(redact)?;
                let mut output = Output::default();
                let mut decisions = Vec::with_capacity(items.len().min(MAX_ROWS));
                for (i, item) in items.iter().enumerate() {
                    let fail = |e: String| NodeError::item(i, credential.secrets.redact(&e));
                    output.account(item, i).map_err(fail)?;
                    let statement = target.probe(&scope.item(item, &items, i)).map_err(fail)?;
                    decisions.push(
                        tx.invoke(&statement, &mut output, Response::Probe)
                            .await
                            .map_err(fail)?,
                    );
                }
                tx.commit().await.map_err(redact)?;
                Ok::<_, NodeError>(decisions)
            };
            let decisions = tokio::time::timeout(crate::TIMEOUT, batch)
                .await
                .map_err(|_| NodeError::Execution("database operation timed out".into()))??;
            let mut sources = ctx.output_sources();
            for (index, (item, hit)) in items.into_iter().zip(decisions).enumerate() {
                sources.record(if hit { "true" } else { "false" }, (0, index), None);
                if hit { yes.push(item) } else { no.push(item) }
            }
            ctx.record_sources(sources);
        }
        Ok(NodeResult::Output(BTreeMap::from([
            ("true".into(), yes),
            ("false".into(), no),
        ])))
    }
}
