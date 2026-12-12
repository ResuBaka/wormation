use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use wormation_expr::{Scope, render, render_string};

use super::{MAX_OUTPUT_BYTES, MAX_TEXT_BYTES, PARSE_SLOTS, ParseResult, serialized_size};
use crate::{
    MAIN, Node, NodeContext, NodeDescriptor, NodeError, NodeResult, PortItems,
    binary::{BinaryStore, read_bounded},
    builtin::descriptor,
    util::{config, schema},
};

mod syntax;
#[cfg(test)]
mod tests;

const TEXT: &str = "{{ $json.text }}";
const FILE: &str = "{{ $json.binary.id }}";
const MAX_EVENTS: usize = 1_000;
const FILE_LIMIT: &str = "calendar file exceeds 1 MiB";
const EVENT_LIMIT: &str = "calendar output exceeds 1,000 events";

pub(in crate::builtin) struct ParseCalendar(pub Option<Arc<dyn BinaryStore>>);

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Source {
    #[default]
    Text,
    File,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Config {
    source: Source,
    text: Option<String>,
    binary_id: Option<String>,
}

#[async_trait]
impl Node for ParseCalendar {
    fn descriptor(&self) -> NodeDescriptor {
        let input = |key, label, kind, value, source| {
            schema::show_if(
                schema::with(
                    schema::with(schema::field(key, label, kind), "expression", json!(true)),
                    "default",
                    json!(value),
                ),
                "source",
                &[source],
            )
        };
        descriptor(
            "core.parseICalendar",
            "Parse iCalendar",
            "Data",
            "Extract events from iCalendar text or a run-scoped .ics file.",
            "calendar-range",
            schema::form(vec![
                schema::select(
                    "source",
                    "Source",
                    &[("text", "Text"), ("file", "File")],
                    "text",
                ),
                input("text", "Text", "text", TEXT, "text"),
                input("binaryId", "Binary object ID", "string", FILE, "file"),
            ]),
        )
    }

    fn check_config(&self, value: &Value) -> Result<(), String> {
        config::<Config>(value)
            .map(drop)
            .map_err(|error| error.to_string())
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let config: Config = config(ctx.config)?;
        let items = ctx.take_main();
        let scope = ctx.scope();
        let mut output = Vec::new();
        let mut errors = Vec::new();
        let mut sources = ctx.output_sources();
        let mut output_bytes = 2;
        for (index, item) in items.iter().enumerate() {
            let item_scope = scope.item(item, &items, index);
            let result = tokio::select! {
                biased;
                _ = ctx.cancellation.cancelled() => return Err(NodeError::Execution("calendar parse cancelled".into())),
                result = async {
                    let permit = PARSE_SLOTS.acquire().await.expect("parse semaphore is never closed");
                    let input = self.input(&config, &ctx, &item_scope).await?;
                    tokio::task::spawn_blocking(move || {
                        let _permit = permit;
                        syntax::parse(&input)
                    })
                    .await
                    .map_err(|_| "calendar parser failed")?
                } => result,
            };
            match result {
                Ok(events) => {
                    if output.len() + events.len() > MAX_EVENTS {
                        return Err(NodeError::Execution(EVENT_LIMIT.into()));
                    }
                    for event in events {
                        output_bytes += serialized_size(&event).map_err(|_| {
                            NodeError::Execution("could not encode calendar event".into())
                        })? + usize::from(!output.is_empty());
                        if output_bytes > MAX_OUTPUT_BYTES {
                            return Err(NodeError::Execution(
                                "calendar output exceeds 16 MiB".into(),
                            ));
                        }
                        sources.record(MAIN, (0, index), None);
                        output.push(event);
                    }
                }
                Err(error) => {
                    ctx.item_error(&mut errors, index, item, format!("iCalendar: {error}"))?
                }
            }
        }
        ctx.record_sources(sources);
        Ok(NodeResult::with_errors(
            PortItems::from([(MAIN.into(), output)]),
            errors,
        ))
    }
}

impl ParseCalendar {
    async fn input(
        &self,
        config: &Config,
        ctx: &NodeContext<'_>,
        scope: &Scope<'_>,
    ) -> ParseResult<Vec<u8>> {
        match config.source {
            Source::Text => {
                let template = config.text.as_deref().unwrap_or(TEXT);
                super::check_text_size(template)?;
                let Value::String(text) =
                    render(template, scope).map_err(|_| "could not evaluate Text expression")?
                else {
                    return Err("Text expression must resolve to a string".into());
                };
                super::check_text_size(&text)?;
                Ok(text.into_bytes())
            }
            Source::File => {
                let store = self.0.as_deref().ok_or("binary storage is unavailable")?;
                let tenant = ctx.run.tenant_id.ok_or("tenant is unavailable")?;
                let run = ctx.run.run_id.parse().map_err(|_| "invalid execution ID")?;
                let id = render_string(config.binary_id.as_deref().unwrap_or(FILE), scope)
                    .map_err(|_| "could not evaluate Binary object ID")?
                    .parse()
                    .map_err(|_| "invalid binary object ID")?;
                let (size, chunks) = store.read_in_run(tenant, run, id).await?;
                read_bounded(size, chunks, MAX_TEXT_BYTES, FILE_LIMIT).await
            }
        }
    }
}
