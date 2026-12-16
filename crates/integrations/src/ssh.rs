use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::sync::OnceCell;
use wormation_db::{PgPool, Uuid};
use wormation_expr::render_string;
use wormation_nodes::{
    CredentialField, MAIN, Node, NodeContext, NodeDescriptor, NodeError, NodeResult, PortItems,
    Registry,
};

use super::{TIMEOUT, credential_of, sftp, ssh_command};

#[cfg(test)]
mod tests;

const TYPES: &[&str] = &["sshPassword", "sshPrivateKey"];

struct Ssh(PgPool);

pub(super) fn register(registry: &mut Registry, pool: PgPool) {
    registry.register(Arc::new(Ssh(pool)));
}

fn text<'a>(config: &'a Value, name: &str, default: &'a str) -> &'a str {
    config[name].as_str().unwrap_or(default)
}

fn validate(value: &str, name: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.len() > 4096 || value.contains('\0') {
        return Err(format!("{name} must contain 1–4096 bytes without a NUL"));
    }
    Ok(())
}

fn command(source: &str, directory: &str) -> Result<String, String> {
    validate(source, "Command")?;
    if directory.is_empty() {
        return Ok(source.to_owned());
    }
    validate(directory, "Working directory")?;
    // Avoid CDPATH, option parsing and the special directory "-".
    let prefix = if directory.starts_with('/') { "" } else { "./" };
    let quoted = directory.replace('\'', "'\\''");
    Ok(format!(
        "CDPATH='' cd '{prefix}{quoted}' || exit $?\n{source}"
    ))
}

fn filename<'a>(override_name: &'a str, fallback: Option<&'a str>) -> Result<&'a str, String> {
    let name = if override_name.is_empty() {
        fallback.ok_or("Set File Name because the binary field has no filename")?
    } else {
        override_name
    };
    if name.trim().is_empty()
        || matches!(name, "." | "..")
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
        || name.len() > 255
    {
        return Err("File Name must be a single filename of at most 255 bytes".into());
    }
    Ok(name)
}

#[async_trait]
impl Node for Ssh {
    fn descriptor(&self) -> NodeDescriptor {
        NodeDescriptor {
            kind: "integration.ssh".into(),
            display_name: "SSH".into(),
            category: "Integrations".into(),
            description: "Run a command or transfer a file on a pinned SSH host. SSH credentials grant remote command access.".into(),
            icon: "terminal".into(),
            inputs: vec![MAIN.into()],
            outputs: vec![MAIN.into()],
            dynamic_outputs: false,
            trigger: false,
            config_schema: json!({"fields":[
                {"name":"credential","label":"SSH credential","type":"credential","required":true},
                {"name":"jumpCredential","label":"Jump host","type":"credential"},
                {"name":"operation","label":"Operation","type":"select","runtimeExpression":false,"default":"execute","options":[
                    {"value":"execute","label":"Execute Command"},{"value":"download","label":"Download File"},{"value":"upload","label":"Upload File"}]},
                {"name":"command","label":"Command","type":"text","runtimeExpression":false,"required":true,"maxBytes":4096,"showIf":{"field":"operation","values":["execute"]}},
                {"name":"workingDirectory","label":"Working Directory","type":"string","expression":true,"showIf":{"field":"operation","values":["execute"]}},
                {"name":"path","label":"Path","type":"string","required":true,"expression":true,"showIf":{"field":"operation","values":["download"]}},
                {"name":"fileProperty","label":"File Property","type":"string","required":true,"default":"binary","showIf":{"field":"operation","values":["download"]}},
                {"name":"inputBinaryField","label":"Input Binary Field","type":"string","required":true,"default":"binary","showIf":{"field":"operation","values":["upload"]}},
                {"name":"targetDirectory","label":"Target Directory","type":"string","required":true,"expression":true,"showIf":{"field":"operation","values":["upload"]}},
                {"name":"fileName","label":"File Name","type":"string","expression":true,"showIf":{"field":"operation","values":["download","upload"]}}
            ]}),
            credentials: &[
                CredentialField {field:"credential",types:TYPES,required:true},
                CredentialField {field:"jumpCredential",types:TYPES,required:false},
            ],
        }
    }

    fn allows_automatic_retry(&self) -> bool {
        false
    }

    fn check_config(&self, config: &Value) -> Result<(), String> {
        if let Some(value) = config.get("jumpCredential") {
            let jump = value
                .as_str()
                .and_then(|s| s.parse::<Uuid>().ok())
                .filter(|id| !id.is_nil())
                .ok_or("Select a valid jump host credential")?;
            if text(config, "credential", "").parse::<Uuid>().ok() == Some(jump) {
                return Err("Select different target and jump host credentials".into());
            }
        }
        match text(config, "operation", "execute") {
            "execute" => validate(text(config, "command", ""), "Command"),
            "download" => {
                validate(text(config, "path", ""), "Path")?;
                let property = text(config, "fileProperty", "binary");
                if matches!(property, "__proto__" | "constructor" | "prototype") {
                    return Err("Choose a different file property".into());
                }
                validate(property, "File Property")
            }
            "upload" => {
                validate(text(config, "targetDirectory", ""), "Target Directory")?;
                validate(
                    text(config, "inputBinaryField", "binary"),
                    "Input Binary Field",
                )
            }
            _ => Err("Select an SSH operation".into()),
        }
    }

    async fn execute(&self, mut ctx: NodeContext<'_>) -> Result<NodeResult, NodeError> {
        let config = ctx.config;
        self.check_config(config).map_err(NodeError::Config)?;
        let tenant = ctx
            .run
            .tenant_id
            .ok_or_else(|| NodeError::Execution("tenant required".into()))?;
        let operation = text(config, "operation", "execute");
        let credential = credential_of(&ctx, "credential", TYPES).await?;
        let jump = if config.get("jumpCredential").is_some() {
            Some(credential_of(&ctx, "jumpCredential", TYPES).await?)
        } else {
            None
        };
        let items = ctx.take_main();
        let scope = ctx.scope();
        let mut output = Vec::new();
        let mut errors = Vec::new();
        // Keep the outer transport alive until the target session closes.
        let bastion = OnceCell::new();
        let target = OnceCell::new();
        let files = OnceCell::new();
        for (index, item) in items.iter().enumerate() {
            let scope = scope.item(item, &items, index);
            let render =
                |name| render_string(text(config, name, ""), &scope).map_err(|e| e.to_string());
            let work = async {
                let ssh = target
                    .get_or_try_init(|| async {
                        let via = match &jump {
                            Some(login) => Some(
                                bastion
                                    .get_or_try_init(|| sftp::authenticate_pinned(login))
                                    .await
                                    .map_err(|error| {
                                        format!("Jump host: {}", login.secrets.redact(&error))
                                    })?,
                            ),
                            None => None,
                        };
                        sftp::authenticate_via(&credential, via).await
                    })
                    .await?;
                if operation == "execute" {
                    let source =
                        command(text(config, "command", ""), &render("workingDirectory")?)?;
                    return ssh_command::execute_on(ssh, &credential, &source).await;
                }
                let override_name = render("fileName")?;
                if operation == "download" {
                    let path = render("path")?;
                    validate(&path, "Path")?;
                    let name = filename(&override_name, path.rsplit('/').next())?;
                    let run = ctx
                        .run
                        .run_id
                        .parse()
                        .map_err(|_| "execution ID required")?;
                    let mut result = item
                        .as_object()
                        .ok_or("Download requires an object item")?
                        .clone();
                    let session = files.get_or_try_init(|| sftp::subsystem(ssh)).await?;
                    let saved = sftp::download(&self.0, session, tenant, run, &path).await?;
                    result.insert(
                        text(config, "fileProperty", "binary").into(),
                        json!({"id":saved.id,"size":saved.size,"fileName":name}),
                    );
                    return Ok(Value::Object(result));
                }
                let field = &item[text(config, "inputBinaryField", "binary")];
                let id: Uuid = text(field, "id", "")
                    .parse()
                    .map_err(|_| "Input Binary Field must contain a binary reference")?;
                let name = filename(
                    &override_name,
                    field["fileName"]
                        .as_str()
                        .or_else(|| field["filename"].as_str()),
                )?;
                let directory = render("targetDirectory")?;
                validate(&directory, "Target Directory")?;
                let path = format!("{}/{name}", directory.trim_end_matches('/'));
                validate(&path, "Upload path")?;
                let session = files.get_or_try_init(|| sftp::subsystem(ssh)).await?;
                let size = sftp::upload(&self.0, session, tenant, id, &path).await?;
                Ok(json!({"path":path,"size":size}))
            };
            let result = tokio::select! {
                biased;
                _ = ctx.cancellation.cancelled() => return Err(NodeError::Execution("SSH cancelled; remote result unknown".into())),
                result = tokio::time::timeout(TIMEOUT,work) => result.unwrap_or_else(|_|Err("SSH timed out; remote result unknown".into())),
            };
            match result {
                Ok(value) => output.push(value),
                Err(error) => {
                    ctx.item_error(&mut errors, index, item, credential.secrets.redact(&error))?
                }
            }
        }
        Ok(NodeResult::with_errors(
            PortItems::from([(MAIN.into(), output)]),
            errors,
        ))
    }
}
