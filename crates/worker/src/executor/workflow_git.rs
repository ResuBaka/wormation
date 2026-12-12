use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};

use anyhow::{Context, bail, ensure};
use axum::body::Bytes;
use chrono::{DateTime, Utc};
use futures_util::{TryStreamExt, stream};
use serde_json::json;
use sqlx::{Postgres, Transaction};
use wormation_app::git::{IndexEntry, Repository};
use wormation_db::{
    Uuid, binary, queue,
    workflow_git::{self as git, Checkout, GitFile, Staged},
    workspace::{self, File},
};
use wormation_engine::{
    Node, NodeCatalog,
    workflow_git::{Operation, Request},
    workspace::Path,
};
use wormation_nodes::{ItemParents, MAIN, PortItems, PortParents};

use super::{Execution, Outcome, RUN_TIMEOUT, Step, expired, lineage, trace, wait_until};

struct Change {
    checkout: Checkout,
    status: &'static str,
    observed: Option<Vec<File>>,
    replace_files: bool,
}

impl Execution<'_> {
    pub(super) async fn execute_workflow_git(
        &self,
        node: &Node,
        request: Request,
        inputs_lineage: &lineage::InputLineage,
        deadline: Option<DateTime<Utc>>,
        trace: &mut trace::Capture<'_>,
    ) -> anyhow::Result<Step> {
        let timeout = || {
            Step::Failed(
                if expired(self.deadline) {
                    RUN_TIMEOUT
                } else {
                    "node exceeded its timeout"
                }
                .into(),
            )
        };
        let start = trace.begin();
        let mut tx = self.pool.begin().await?;
        let result = tokio::select! {
            biased;
            result = self.wait_for_cancel() => {
                result?;
                trace.interrupt(start);
                return Ok(Step::Halt(Outcome::Cancelled));
            }
            _ = wait_until(deadline) => {
                trace.interrupt(start);
                return Ok(timeout());
            }
            _ = tokio::time::sleep(Duration::from_secs(90)) => {
                trace.interrupt(start);
                return Ok(Step::Failed("Git operation exceeded 90 seconds".into()));
            }
            result = self.git_change(&mut tx, request) => result
        };
        trace.end("workflow_git", start);
        let change = match result {
            Ok(change) => change,
            Err(error) => return Ok(Step::Failed(error.to_string())),
        };
        if !workspace::lock(&mut tx, self.tenant, self.claim).await? {
            return Ok(Step::Halt(Outcome::Cancelled));
        }
        if let Some(observed) = change.observed
            && workspace::files(&mut *tx, self.tenant, self.claim.id).await? != observed
        {
            return Ok(Step::Failed(
                "workspace changed during the Git operation; run the steps in order".into(),
            ));
        }
        let checkout = change.checkout;
        if change.replace_files {
            let files: Vec<_> = checkout
                .files
                .iter()
                .map(|entry| entry.file.clone())
                .collect();
            workspace::replace(&mut tx, self.tenant, self.claim.id, &files).await?;
        }
        git::save(&mut tx, self.tenant, self.claim.id, &checkout).await?;

        let (revision, count) = checkout
            .staged
            .as_ref()
            .map_or((checkout.head.as_deref(), checkout.files.len()), |staged| {
                (Some(&staged.revision), staged.files.len())
            });
        let output = PortItems::from([(
            MAIN.into(),
            vec![json!({
                "status": change.status, "revision": revision, "fileCount": count
            })],
        )]);
        let parents = if inputs_lineage.is_empty() {
            PortParents::new()
        } else {
            PortParents::from([(MAIN.into(), vec![ItemParents::One((0, 0))])])
        };
        let ancestry = match lineage::serialize(
            inputs_lineage,
            &self.registry.input_ports(node),
            &output,
            parents,
            self.limits.max_node_output_bytes,
        ) {
            Ok(ancestry) => ancestry,
            Err(error) => return Ok(Step::Failed(error.to_string())),
        };
        if expired(deadline) {
            return Ok(timeout());
        }
        self.store_output(
            node,
            output,
            ancestry,
            queue::NodeCompletion::default(),
            trace,
            Some(tx),
        )
        .await
    }

    async fn git_change(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        request: Request,
    ) -> anyhow::Result<Change> {
        let checkout = git::checkout(tx, self.tenant, self.claim.id).await?;
        if let Some(checkout) = &checkout {
            ensure!(
                checkout.target == request.target,
                "use the repository, branch and credential selected by Clone"
            );
        }
        let credential = self.credentials.resolve(request.target.credential).await?;
        let repo = Repository::open_workspace(&request.target, &credential).await?;
        drop(credential);
        if matches!(request.operation, Operation::Clone) {
            ensure!(checkout.is_none(), "this run already has a Git checkout");
            let observed = workspace::files(&mut **tx, self.tenant, self.claim.id).await?;
            ensure!(observed.is_empty(), "Clone needs an empty workspace");
            let head = repo.fetch().await?;
            let files = self.read_checkout(tx, &repo, head.as_deref(), &[]).await?;
            return Ok(Change {
                checkout: Checkout {
                    target: request.target,
                    head,
                    files,
                    staged: None,
                },
                status: "cloned",
                observed: Some(observed),
                replace_files: true,
            });
        }
        let mut checkout = checkout.context("clone a Git branch before using this operation")?;
        let mut observed = None;
        let mut replace_files = false;
        let status = match request.operation {
            Operation::Clone => unreachable!("Clone is handled before loading the checkout"),
            Operation::Pull => {
                let files = workspace::files(&mut **tx, self.tenant, self.claim.id).await?;
                ensure!(
                    checkout.staged.is_none()
                        && files
                            .iter()
                            .eq(checkout.files.iter().map(|entry| &entry.file)),
                    "Pull needs a clean workspace; commit and push local changes first"
                );
                let remote = repo.fetch_workspace().await?;
                if remote == checkout.head {
                    "unchanged"
                } else {
                    let head = remote.context("the Git branch was removed; clone it again")?;
                    if let Some(previous) = &checkout.head {
                        ensure!(
                            repo.ancestor(previous, &head).await?,
                            "the branch cannot fast-forward within the fetched history; clone it again"
                        );
                    }
                    checkout.files = self
                        .read_checkout(tx, &repo, Some(&head), &checkout.files)
                        .await?;
                    checkout.head = Some(head);
                    observed = Some(files);
                    replace_files = true;
                    "pulled"
                }
            }
            Operation::Commit(message) => {
                ensure!(
                    checkout.staged.is_none(),
                    "push the staged Git commit before creating another one"
                );
                let files = workspace::files(&mut **tx, self.tenant, self.claim.id).await?;
                let git_files = self
                    .hash_workspace(tx, &repo, &files, &checkout.files)
                    .await?;
                let changed = !git_files
                    .iter()
                    .map(content)
                    .eq(checkout.files.iter().map(content));
                observed = Some(files);
                if changed {
                    let timestamp = Utc::now().timestamp();
                    let revision = commit(
                        &repo,
                        checkout.head.as_deref(),
                        &git_files,
                        &message,
                        timestamp,
                    )
                    .await?;
                    checkout.staged = Some(Staged {
                        revision,
                        files: git_files,
                        message,
                        timestamp,
                    });
                    "committed"
                } else {
                    checkout.files = git_files;
                    "unchanged"
                }
            }
            Operation::Push => {
                if let Some(staged) = checkout.staged.take() {
                    let status = self
                        .push_checkout(tx, &repo, checkout.head.as_deref(), &staged)
                        .await?;
                    checkout.head = Some(staged.revision);
                    checkout.files = staged.files;
                    status
                } else {
                    "unchanged"
                }
            }
        };
        Ok(Change {
            checkout,
            status,
            observed,
            replace_files,
        })
    }

    async fn read_checkout(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        repo: &Repository,
        head: Option<&str>,
        previous: &[GitFile],
    ) -> anyhow::Result<Vec<GitFile>> {
        let Some(head) = head else {
            return Ok(Vec::new());
        };
        let entries = repo.tree_entries(head).await?;
        let manifest = entries
            .iter()
            .map(|entry| Ok((entry.path.as_str(), i64::try_from(entry.blob.size)?)))
            .collect::<anyhow::Result<BTreeMap<_, _>>>()?;
        workspace::check_manifest(&manifest)?;
        let previous: HashMap<_, _> = previous
            .iter()
            .map(|file| (file.file.path.as_str(), file))
            .collect();
        let mut result = Vec::with_capacity(entries.len());
        for entry in entries {
            let path = entry.path.as_str();
            let file =
                if let Some(file) = previous.get(path).filter(|file| file.oid == entry.blob.oid) {
                    file.file.clone()
                } else {
                    let bytes = repo.read(&entry.blob).await?;
                    ensure!(
                        bytes.len() == entry.blob.size,
                        "Git file size changed during checkout"
                    );
                    let reference = binary::write_in(
                        tx,
                        self.tenant,
                        self.claim.id,
                        stream::iter([Ok(Bytes::from(bytes))]),
                    )
                    .await?;
                    File {
                        path: path.into(),
                        id: reference.id,
                        size: reference.size,
                    }
                };
            result.push(GitFile {
                file,
                oid: entry.blob.oid,
                executable: entry.executable,
            });
        }
        Ok(result)
    }

    async fn hash_workspace(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        repo: &Repository,
        files: &[File],
        previous: &[GitFile],
    ) -> anyhow::Result<Vec<GitFile>> {
        let modes: HashMap<_, _> = previous
            .iter()
            .map(|entry| (entry.file.path.as_str(), entry.executable))
            .collect();
        let mut result = Vec::with_capacity(files.len());
        for file in files {
            let oid = hash_file(tx, self.tenant, repo, file).await?;
            result.push(GitFile {
                file: file.clone(),
                oid,
                executable: modes.get(file.path.as_str()).copied().unwrap_or(false),
            });
        }
        Ok(result)
    }

    async fn push_checkout(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        repo: &Repository,
        parent: Option<&str>,
        staged: &Staged,
    ) -> anyhow::Result<&'static str> {
        let remote = repo.fetch_workspace().await?;
        if let Some(head) = &remote
            && repo.ancestor(&staged.revision, head).await?
        {
            return Ok("alreadyPublished");
        }
        if remote.as_deref() != parent {
            bail!("Git branch advanced since checkout; start again from the current branch");
        }
        for file in &staged.files {
            let oid = hash_file(tx, self.tenant, repo, &file.file).await?;
            ensure!(
                oid == file.oid,
                "staged Git file no longer matches its content"
            );
        }
        let revision = commit(
            repo,
            parent,
            &staged.files,
            &staged.message,
            staged.timestamp,
        )
        .await?;
        ensure!(
            revision == staged.revision,
            "could not reproduce the staged Git commit"
        );
        ensure!(
            !queue::cancel_requested(self.pool, self.claim).await?,
            "execution is no longer active"
        );
        repo.push_workspace(parent, &revision).await?;
        Ok("pushed")
    }
}

fn content(file: &GitFile) -> (&str, &str, bool) {
    (&file.file.path, &file.oid, file.executable)
}

async fn hash_file(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    repo: &Repository,
    file: &File,
) -> anyhow::Result<String> {
    let size = usize::try_from(file.size)?;
    ensure!(
        file.size <= wormation_engine::workspace::MAX_FILE_BYTES,
        "Git file exceeds the workspace limit"
    );
    let mut buffer = Vec::with_capacity(size);
    let mut chunks = binary::chunks_in(&mut **tx, tenant, file.id);
    while let Some(bytes) = chunks.try_next().await? {
        ensure!(
            bytes.len() <= size - buffer.len(),
            "Git file size changed while reading"
        );
        buffer.extend_from_slice(&bytes);
    }
    ensure!(buffer.len() == size, "staged Git file could not be read");
    repo.hash_blob(&buffer).await
}

async fn commit(
    repo: &Repository,
    head: Option<&str>,
    files: &[GitFile],
    message: &str,
    timestamp: i64,
) -> anyhow::Result<String> {
    let entries = files
        .iter()
        .map(|file| {
            Ok(IndexEntry {
                path: Path::parse(&file.file.path).map_err(anyhow::Error::msg)?,
                oid: file.oid.clone(),
                executable: file.executable,
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    repo.workspace_commit(head, &entries, message, timestamp)
        .await
}
