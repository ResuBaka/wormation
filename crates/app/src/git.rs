use crate::{Error, Result};

use std::{collections::BTreeMap, process::Stdio, time::Duration};

use anyhow::{Context, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    time::timeout,
};
use wormation_credentials::Resolved;
use wormation_db::Uuid;
use wormation_engine::workflow_git as contract;
use zeroize::Zeroizing;

pub mod plugin;
mod worktree;
pub use worktree::{IndexEntry, TreeEntry};

const DIRECTORY: &str = "rustmation/flows";

pub struct Blob {
    pub oid: String,
    pub size: usize,
}

pub struct Repository {
    dir: tempfile::TempDir,
    url: String,
    branch: String,
    auth: Zeroizing<String>,
    bounded: bool,
}

fn object_id(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn repository(value: &str) -> Result<reqwest::Url> {
    contract::repository(value).map_err(|error| Error::Invalid(error.into()))
}

pub fn validate_branch(branch: &str) -> Result<()> {
    contract::validate_branch(branch).map_err(|error| Error::Invalid(error.into()))
}

impl Repository {
    pub async fn open(url: &str, branch: &str, credential: &Resolved) -> anyhow::Result<Self> {
        Self::connect(url, branch, credential, false).await
    }

    pub async fn open_workspace(
        target: &contract::Target,
        credential: &Resolved,
    ) -> anyhow::Result<Self> {
        Self::connect(&target.repository, &target.branch, credential, true).await
    }

    async fn connect(
        url: &str,
        branch: &str,
        credential: &Resolved,
        bounded: bool,
    ) -> anyhow::Result<Self> {
        let url = repository(url)?;
        validate_branch(branch)?;
        let origin = credential
            .public
            .get("origin")
            .and_then(|value| reqwest::Url::parse(value).ok());
        ensure!(
            credential.kind == "httpBasic"
                && origin.is_some_and(|origin| origin.origin() == url.origin()),
            "Git credential must match the repository origin"
        );
        let username = credential
            .public
            .get("username")
            .context("Git username is missing")?;
        let token = credential
            .secrets
            .get("password")
            .context("Git token is missing")?;
        ensure!(
            !username.contains(':') && !token.is_empty(),
            "invalid Git username or token"
        );
        let pair = Zeroizing::new(format!("{username}:{token}"));
        let encoded = Zeroizing::new(STANDARD.encode(pair.as_bytes()));
        let repo = Self {
            dir: tempfile::tempdir().context("could not create isolated Git directory")?,
            url: url.into(),
            branch: format!("refs/heads/{branch}"),
            auth: Zeroizing::new(format!("Authorization: Basic {}", encoded.as_str())),
            bounded,
        };
        repo.git(&["init", "--quiet", "--bare", "--template="], &[], 1024)
            .await?;
        Ok(repo)
    }

    async fn command(
        &self,
        args: &[&str],
        input: &[u8],
        max_bytes: usize,
    ) -> anyhow::Result<(i32, Vec<u8>)> {
        let mut command = if self.bounded {
            let mut command = Command::new("/bin/sh");
            // The script is fixed; every Git argument stays a separate argv entry.
            command.args([
                "-c",
                "ulimit -f 131072 || exit 1; exec git \"$@\"",
                "wormation-git",
            ]);
            command.args([
                "-c",
                "fetch.unpackLimit=1",
                "-c",
                "push.recurseSubmodules=no",
            ]);
            command
        } else {
            Command::new("git")
        };
        command
            .env_clear()
            .current_dir(self.dir.path())
            .env(
                "PATH",
                std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into()),
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_AUTHOR_NAME", "Wormation")
            .env("GIT_AUTHOR_EMAIL", "git-sync@wormation.invalid")
            .env("GIT_COMMITTER_NAME", "Wormation")
            .env("GIT_COMMITTER_EMAIL", "git-sync@wormation.invalid")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "http.extraHeader")
            .env("GIT_CONFIG_VALUE_0", self.auth.as_str())
            .args([
                "-c",
                "protocol.allow=never",
                "-c",
                "protocol.https.allow=always",
                "-c",
                "http.followRedirects=false",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "fetch.fsckObjects=true",
                "-c",
                "http.lowSpeedLimit=1024",
                "-c",
                "http.lowSpeedTime=30",
            ])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if let Some(ca_file) = std::env::var_os("WORMATION_GIT_CA_FILE") {
            command.env("GIT_SSL_CAINFO", ca_file);
        }
        let mut child = command
            .spawn()
            .context("Git is unavailable on the worker")?;
        let mut stdin = child.stdin.take().expect("piped stdin");
        let mut stdout = child
            .stdout
            .take()
            .expect("piped stdout")
            .take(max_bytes as u64 + 1);
        let operation = async {
            let mut output = Vec::new();
            tokio::try_join!(
                async {
                    stdin.write_all(input).await?;
                    drop(stdin);
                    Ok::<_, std::io::Error>(())
                },
                stdout.read_to_end(&mut output)
            )?;
            ensure!(
                output.len() <= max_bytes,
                "Git response exceeds the operation limit"
            );
            let status = child.wait().await?;
            Ok((status.code().unwrap_or(-1), output))
        };
        timeout(Duration::from_secs(40), operation)
            .await
            .context("Git request timed out")?
    }

    async fn git(&self, args: &[&str], input: &[u8], max_bytes: usize) -> anyhow::Result<Vec<u8>> {
        let (status, data) = self.command(args, input, max_bytes).await?;
        ensure!(status == 0, "Git {} failed (status {status})", args[0]);
        Ok(data)
    }

    async fn oid(&self, args: &[&str], input: &[u8]) -> anyhow::Result<String> {
        let output = self.git(args, input, 128).await?;
        let id = String::from_utf8(output)?.trim().to_owned();
        ensure!(object_id(&id), "Git returned an invalid object ID");
        Ok(id)
    }

    pub async fn fetch(&self) -> anyhow::Result<Option<String>> {
        self.fetch_depth(1).await
    }

    async fn fetch_depth(&self, depth: u8) -> anyhow::Result<Option<String>> {
        let (status, _) = self
            .command(
                &[
                    "ls-remote",
                    "--exit-code",
                    "--refs",
                    &self.url,
                    &self.branch,
                ],
                &[],
                1024,
            )
            .await?;
        match status {
            2 => return Ok(None),
            0 => {}
            _ => bail!("could not read Git branch; check the repository URL and credential"),
        }
        self.git(
            &[
                "fetch",
                "--quiet",
                &format!("--depth={depth}"),
                "--no-tags",
                "--no-recurse-submodules",
                "--no-auto-maintenance",
                &self.url,
                &self.branch,
            ],
            &[],
            1024,
        )
        .await?;
        self.oid(&["rev-parse", "FETCH_HEAD"], &[]).await.map(Some)
    }

    pub async fn blobs(&self, head: &str) -> anyhow::Result<BTreeMap<Uuid, Blob>> {
        let data = self
            .git(
                &["ls-tree", "-r", "-l", "-z", head, "--", DIRECTORY],
                &[],
                64 * 1024,
            )
            .await?;
        let listing = std::str::from_utf8(&data)?;
        let mut files = BTreeMap::new();
        let mut size_sum = 0usize;
        for line in listing.split('\0').filter(|line| !line.is_empty()) {
            let (entry, path) = line.split_once('\t').context("invalid Git tree entry")?;
            let key = path
                .strip_prefix(DIRECTORY)
                .and_then(|path| path.strip_prefix('/'))
                .and_then(|name| name.strip_suffix(".json"))
                .and_then(|name| name.parse::<Uuid>().ok())
                .context("Git flow filenames must be <flow-key>.json")?;
            let fields: Vec<_> = entry.split_ascii_whitespace().collect();
            let ["100644", "blob", id, size] = fields.as_slice() else {
                bail!("Git flows must be ordinary JSON files");
            };
            ensure!(object_id(id), "Git returned an invalid blob ID");
            let size = size.parse::<usize>()?;
            size_sum = size_sum.saturating_add(size);
            ensure!(
                files.len() < crate::bundles::MAX_FLOWS && size_sum <= crate::bundles::MAX_BYTES,
                "Git flows exceed 50 files or 2 MiB"
            );
            ensure!(
                files
                    .insert(
                        key,
                        Blob {
                            oid: (*id).into(),
                            size
                        }
                    )
                    .is_none(),
                "duplicate Git flow key"
            );
        }
        Ok(files)
    }

    pub async fn read(&self, blob: &Blob) -> anyhow::Result<Vec<u8>> {
        self.git(&["cat-file", "blob", &blob.oid], &[], blob.size)
            .await
    }

    pub async fn push(
        &self,
        head: Option<&str>,
        updates: BTreeMap<Uuid, Vec<u8>>,
    ) -> anyhow::Result<()> {
        if updates.is_empty() {
            return Ok(());
        }
        if let Some(head) = head {
            self.git(&["read-tree", head], &[], 1024).await?;
        }
        for (key, bytes) in updates {
            let blob = self.oid(&["hash-object", "-w", "--stdin"], &bytes).await?;
            let entry = format!("100644,{blob},{DIRECTORY}/{key}.json");
            self.git(&["update-index", "--add", "--cacheinfo", &entry], &[], 1024)
                .await?;
        }
        let tree = self.oid(&["write-tree"], &[]).await?;
        let mut args = vec!["commit-tree", &tree, "-m", "Publish Wormation flows"];
        if let Some(head) = head {
            args.extend(["-p", head]);
        }
        let commit = self.oid(&args, &[]).await?;
        let expected = format!(
            "--force-with-lease={}:{}",
            self.branch,
            head.unwrap_or_default()
        );
        self.git(
            &[
                "push",
                "--quiet",
                &expected,
                &self.url,
                &format!("{commit}:{}", self.branch),
            ],
            &[],
            1024,
        )
        .await
        .context("Git branch moved or the credential cannot push; pull and retry")?;
        Ok(())
    }
}
