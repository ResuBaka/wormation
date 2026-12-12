use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;
use wormation_engine::workflow_git::{Operation, Request, Target, repository, validate_branch};
use wormation_expr::render_string;

use super::descriptor;
use crate::{
    CredentialField, Node, NodeContext, NodeDescriptor, NodeError, NodeResult,
    util::{config, schema},
};

const MESSAGE: &str = "Publish workflow files";
const CREDENTIALS: &[CredentialField] = &[CredentialField {
    field: "credential",
    types: &["httpBasic"],
    required: true,
}];

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Action {
    #[default]
    Clone,
    Pull,
    Commit,
    Push,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Config {
    #[serde(default)]
    operation: Action,
    repository_url: String,
    branch: Option<String>,
    credential: Uuid,
    message: Option<String>,
}

impl Config {
    fn target(&self) -> Result<Target, &'static str> {
        let url = repository(&self.repository_url)?;
        let branch = self.branch.as_deref().unwrap_or("main");
        validate_branch(branch)?;
        Ok(Target {
            repository: url.into(),
            branch: branch.into(),
            credential: self.credential,
        })
    }
}

pub struct WorkflowGit;

#[async_trait]
impl Node for WorkflowGit {
    fn descriptor(&self) -> NodeDescriptor {
        NodeDescriptor {
            credentials: CREDENTIALS,
            ..descriptor(
                "core.workflowGit",
                "Workflow Git",
                "Data",
                "Clone, pull, commit, or push a Git branch through the current run's workspace.",
                "git-branch",
                schema::form(vec![
                    schema::select(
                        "operation",
                        "Operation",
                        &[
                            ("clone", "Clone"),
                            ("pull", "Pull"),
                            ("commit", "Commit"),
                            ("push", "Push"),
                        ],
                        "clone",
                    ),
                    schema::field("repositoryUrl", "Repository URL", "string"),
                    schema::with(
                        schema::field("branch", "Branch", "string"),
                        "default",
                        json!("main"),
                    ),
                    schema::field("credential", "HTTP Basic credential", "credential"),
                    schema::show_if(
                        schema::with(
                            schema::with(
                                schema::field("message", "Commit message", "text"),
                                "expression",
                                json!(true),
                            ),
                            "default",
                            json!(MESSAGE),
                        ),
                        "operation",
                        &["commit"],
                    ),
                ]),
            )
        }
    }

    fn check_config(&self, value: &Value) -> Result<(), String> {
        let config: Config = config(value).map_err(|error| error.to_string())?;
        config.target().map(drop).map_err(str::to_owned)
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let config: Config = config(ctx.config)?;
        let target = config
            .target()
            .map_err(|error| NodeError::Config(error.into()))?;
        let items = ctx.take_main();
        let [item] = items.as_slice() else {
            return Err(NodeError::Execution(
                "Workflow Git requires exactly one input item".into(),
            ));
        };
        let operation = match config.operation {
            Action::Clone => Operation::Clone,
            Action::Pull => Operation::Pull,
            Action::Commit => {
                let scope = ctx.scope();
                let raw = render_string(
                    config.message.as_deref().unwrap_or(MESSAGE),
                    &scope.item(item, &items, 0),
                )?;
                let message = raw.trim();
                if message.is_empty() || message.len() > 2048 || message.contains('\0') {
                    return Err(NodeError::Config(
                        "provide a commit message of 1–2,048 bytes".into(),
                    ));
                }
                Operation::Commit(message.into())
            }
            Action::Push => Operation::Push,
        };
        Ok(NodeResult::WorkflowGit(Request { target, operation }))
    }
}
