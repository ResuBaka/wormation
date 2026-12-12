use anyhow::{Context, bail, ensure};
use wormation_engine::workspace::{MAX_FILES, Path};

use super::{Blob, Repository, object_id};

const HISTORY_DEPTH: u8 = 32;

pub struct TreeEntry {
    pub path: Path,
    pub blob: Blob,
    pub executable: bool,
}

pub struct IndexEntry {
    pub path: Path,
    pub oid: String,
    pub executable: bool,
}

impl Repository {
    pub async fn fetch_workspace(&self) -> anyhow::Result<Option<String>> {
        self.fetch_depth(HISTORY_DEPTH).await
    }

    pub async fn ancestor(&self, ancestor: &str, head: &str) -> anyhow::Result<bool> {
        ensure!(
            object_id(ancestor) && object_id(head),
            "invalid Git revision"
        );
        if ancestor == head {
            return Ok(true);
        }
        let (status, _) = self
            .command(&["merge-base", "--is-ancestor", ancestor, head], &[], 1024)
            .await?;
        // A missing commit outside the shallow history cannot prove ancestry.
        Ok(status == 0)
    }

    pub async fn tree_entries(&self, head: &str) -> anyhow::Result<Vec<TreeEntry>> {
        ensure!(object_id(head), "invalid Git revision");
        let listing = self
            .git(
                &["ls-tree", "-r", "-l", "-z", "--full-tree", head],
                &[],
                256 * 1024,
            )
            .await?;
        let listing = std::str::from_utf8(&listing).context("Git workspace paths must be UTF-8")?;
        let mut files = Vec::new();
        for line in listing.split_terminator('\0') {
            ensure!(files.len() < MAX_FILES, "Git checkout exceeds 256 files");
            let (entry, path) = line.split_once('\t').context("invalid Git tree entry")?;
            let mut fields = entry.split_ascii_whitespace();
            let (mode, kind, id, size) =
                (fields.next(), fields.next(), fields.next(), fields.next());
            let (Some(mode @ ("100644" | "100755")), Some("blob"), Some(id), Some(size)) =
                (mode, kind, id, size)
            else {
                bail!(
                    "Git checkout accepts regular files only; symlinks and submodules are unsupported"
                );
            };
            ensure!(
                fields.next().is_none() && object_id(id),
                "invalid Git tree entry"
            );
            let path = Path::parse(path).map_err(anyhow::Error::msg)?;
            files.push(TreeEntry {
                path,
                blob: Blob {
                    oid: id.into(),
                    size: size.parse()?,
                },
                executable: mode == "100755",
            });
        }
        files.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        Ok(files)
    }

    pub async fn hash_blob(&self, bytes: &[u8]) -> anyhow::Result<String> {
        self.oid(&["hash-object", "-w", "--stdin"], bytes).await
    }

    /// The exact commit bytes are reproducible from the staged file snapshot.
    pub async fn workspace_commit(
        &self,
        parent: Option<&str>,
        files: &[IndexEntry],
        message: &str,
        timestamp: i64,
    ) -> anyhow::Result<String> {
        let mut index = String::new();
        for file in files {
            ensure!(object_id(&file.oid), "invalid Git blob ID");
            let mode = if file.executable { "100755" } else { "100644" };
            use std::fmt::Write as _;
            write!(index, "{mode} {}\t{}\0", file.oid, file.path.as_str())?;
        }
        self.git(&["read-tree", "--empty"], &[], 1024).await?;
        self.git(
            &["update-index", "-z", "--index-info"],
            index.as_bytes(),
            1024,
        )
        .await?;
        let tree = self.oid(&["write-tree"], &[]).await?;
        let mut raw = format!("tree {tree}\n");
        if let Some(parent) = parent {
            ensure!(object_id(parent), "invalid Git parent");
            raw.push_str(&format!("parent {parent}\n"));
        }
        let identity = format!("Wormation <workflow-git@wormation.invalid> {timestamp} +0000");
        raw.push_str(&format!(
            "author {identity}\ncommitter {identity}\n\n{message}\n"
        ));
        self.oid(
            &["hash-object", "-t", "commit", "-w", "--stdin"],
            raw.as_bytes(),
        )
        .await
    }

    pub async fn push_workspace(&self, head: Option<&str>, revision: &str) -> anyhow::Result<()> {
        ensure!(object_id(revision), "invalid Git commit");
        if let Some(head) = head {
            ensure!(
                self.ancestor(head, revision).await?,
                "Git commit is not a fast-forward"
            );
        }
        let lease = format!(
            "--force-with-lease={}:{}",
            self.branch,
            head.unwrap_or_default()
        );
        self.git(
            &[
                "push",
                "--quiet",
                &lease,
                &self.url,
                &format!("{revision}:{}", self.branch),
            ],
            &[],
            1024,
        )
        .await
        .context("Git branch moved or the credential cannot push; review the branch and retry")?;
        Ok(())
    }
}
