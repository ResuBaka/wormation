use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use wormation_engine::workspace::{Action, Glob, MAX_FILES, Path, WriteFile};
use wormation_expr::render_string;

use super::descriptor;
use crate::{
    Node, NodeContext, NodeDescriptor, NodeError, NodeResult,
    util::{config, schema},
};

const PATH: &str = "{{ $json.path }}";
const BINARY: &str = "{{ $json.binary.id }}";

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Operation {
    #[default]
    Glob,
    Read,
    Write,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Config {
    operation: Operation,
    path: Option<String>,
    pattern: Option<String>,
    binary_id: Option<String>,
}

pub struct WorkspaceFiles;

#[async_trait]
impl Node for WorkspaceFiles {
    fn descriptor(&self) -> NodeDescriptor {
        let field = |key, label, default, operations| {
            schema::show_if(
                schema::with(
                    schema::with(
                        schema::field(key, label, "string"),
                        "expression",
                        json!(true),
                    ),
                    "default",
                    json!(default),
                ),
                "operation",
                operations,
            )
        };
        descriptor(
            "core.workspaceFiles",
            "Workspace Files",
            "Data",
            "List, read, and write files in the current run's isolated workspace.",
            "folder-open",
            schema::form(vec![
                schema::select(
                    "operation",
                    "Operation",
                    &[("glob", "Glob"), ("read", "Read"), ("write", "Write")],
                    "glob",
                ),
                field("pattern", "Glob pattern", "**", &["glob"]),
                field("path", "Relative path", PATH, &["read", "write"]),
                field("binaryId", "Binary object ID", BINARY, &["write"]),
            ]),
        )
    }

    fn check_config(&self, value: &Value) -> Result<(), String> {
        let config: Config = config(value).map_err(|error| error.to_string())?;
        if matches!(config.operation, Operation::Glob) {
            let pattern = config.pattern.as_deref().unwrap_or("**");
            if !wormation_expr::is_template(pattern) {
                Glob::parse(pattern)?;
            }
        } else if let Some(path) = config.path.as_deref()
            && !wormation_expr::is_template(path)
        {
            Path::parse(path)?;
        }
        Ok(())
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let config: Config = config(ctx.config)?;
        let items = ctx.take_main();
        if items.len() > MAX_FILES {
            return Err(NodeError::Execution(
                "workspace batches allow at most 256 requests".into(),
            ));
        }
        let scope = ctx.scope();
        let path = |index, item| {
            let value = render_string(
                config.path.as_deref().unwrap_or(PATH),
                &scope.item(item, &items, index),
            )?;
            Path::parse(&value).map_err(|error| NodeError::item(index, error))
        };
        let action = match config.operation {
            Operation::Glob => {
                let pattern = config.pattern.as_deref().unwrap_or("**");
                let globs = if wormation_expr::is_template(pattern) {
                    items
                        .iter()
                        .enumerate()
                        .map(|(index, item)| {
                            let value = render_string(pattern, &scope.item(item, &items, index))?;
                            Glob::parse(&value).map_err(|error| NodeError::item(index, error))
                        })
                        .collect::<Result<_, _>>()?
                } else {
                    vec![
                        Glob::parse(pattern).map_err(|error| NodeError::Config(error.into()))?;
                        items.len()
                    ]
                };
                Action::Glob(globs)
            }
            Operation::Read => Action::Read(
                items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| path(index, item))
                    .collect::<Result<_, _>>()?,
            ),
            Operation::Write => {
                let writes = items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        let path = path(index, item)?;
                        let value = render_string(
                            config.binary_id.as_deref().unwrap_or(BINARY),
                            &scope.item(item, &items, index),
                        )?;
                        let object = value
                            .parse()
                            .map_err(|_| NodeError::item(index, "invalid binary object ID"))?;
                        Ok::<_, NodeError>(WriteFile { path, object })
                    })
                    .collect::<Result<_, _>>()?;
                Action::Write(writes)
            }
        };
        Ok(NodeResult::Workspace(action))
    }
}
