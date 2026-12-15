//! Read-only smart HTTP v0. Only the vetted HTTP client sees the remote or
//! password. Git runs offline in an isolated bare repository on a bounded pack.
use super::{Repository, object_id, repository};
use crate::marketplace::{self, BUDGET, BUNDLE, Listing, Release};
use anyhow::{Context, Result, ensure};
use reqwest::{Client, RequestBuilder};
use std::collections::BTreeMap;
use wormation_credentials::Resolved;

pub struct Remote<'a> {
    client: Client,
    url: String,
    credential: Option<&'a Resolved>,
    budget: usize,
}

fn refs(bytes: &[u8]) -> Result<BTreeMap<String, String>> {
    let mut remaining = bytes;
    let mut tags = BTreeMap::new();
    let mut peeled = BTreeMap::new();
    while !remaining.is_empty() {
        let len = usize::from_str_radix(
            std::str::from_utf8(remaining.get(..4).context("short packet")?)?,
            16,
        )?;
        remaining = &remaining[4..];
        if len == 0 {
            continue;
        }
        ensure!(len >= 4 && len - 4 <= remaining.len(), "invalid Git packet");
        let (packet, rest) = remaining.split_at(len - 4);
        remaining = rest;
        let line =
            std::str::from_utf8(packet.split(|b| *b == 0).next().unwrap_or_default())?.trim_end();
        let Some((oid, reference)) = line.split_once(" refs/tags/") else {
            continue;
        };
        let name = reference.strip_suffix("^{}").unwrap_or(reference);
        if marketplace::version(name).is_none() {
            continue;
        }
        ensure!(object_id(oid) && oid.len() == 40, "invalid Git object");
        let target = if reference == name {
            &mut tags
        } else {
            &mut peeled
        };
        ensure!(
            target.insert(name.to_owned(), oid.to_owned()).is_none(),
            "duplicate Git tag"
        );
    }
    for (tag, sha) in peeled {
        if let Some(value) = tags.get_mut(&tag) {
            *value = sha;
        }
    }
    Ok(tags)
}

impl<'a> Remote<'a> {
    pub async fn open(raw: &str, credential: Option<&'a Resolved>) -> Result<Self> {
        let url = repository(raw)?;
        if let Some(c) = credential {
            ensure!(
                c.kind == "httpBasic"
                    && c.public
                        .get("origin")
                        .and_then(|s| reqwest::Url::parse(s).ok())
                        .is_some_and(|origin| origin.origin() == url.origin())
                    && c.public.get("username").is_some_and(|u| !u.contains(':'))
                    && c.secrets.get("password").is_some_and(|v| !v.is_empty()),
                "Use an HTTP Basic credential bound to the exact Git origin"
            );
        }
        Ok(Self {
            client: marketplace::client(&url, true).await?,
            url: url.as_str().trim_end_matches('/').into(),
            credential,
            budget: BUDGET,
        })
    }

    fn authenticated(&self, request: RequestBuilder) -> RequestBuilder {
        if let Some(c) = self.credential {
            request.basic_auth(&c.public["username"], c.secrets.get("password"))
        } else {
            request
        }
    }

    async fn tags(&mut self) -> Result<BTreeMap<String, String>> {
        let response = self
            .authenticated(
                self.client
                    .get(format!("{}/info/refs?service=git-upload-pack", self.url)),
            )
            .send()
            .await?;
        let bytes = marketplace::limited(response, 4 * 1024 * 1024, &mut self.budget).await?;
        ensure!(
            bytes.starts_with(b"001e# service=git-upload-pack"),
            "Expected a smart HTTPS Git remote"
        );
        refs(&bytes)
    }

    pub async fn list(&mut self, package: &str, include: bool, index: u32) -> Result<Listing> {
        let tags = self.tags().await?;
        let items = tags
            .into_iter()
            .map(|(tag, commit)| Release {
                asset_path: None,
                prerelease: marketplace::version(&tag).is_some_and(|v| !v.pre.is_empty()),
                tag,
                commit,
                package: package.into(),
                repository: self.url.clone(),
                repository_id: 0,
                release_id: 0,
                asset_id: 0,
                size: 0,
                digest: None,
            })
            .collect();
        Ok(marketplace::page(items, vec![], include, index))
    }

    pub async fn bundle(&mut self, selected: &Release) -> Result<Vec<u8>> {
        let tags = self.tags().await?;
        ensure!(
            tags.get(&selected.tag) == Some(&selected.commit) && self.url == selected.repository,
            "Tag moved or disappeared"
        );
        let want = format!("want {} ofs-delta\n", selected.commit);
        let body = format!("{:04x}{want}000ddeepen 1\n00000009done\n", want.len() + 4);
        let response = self
            .authenticated(self.client.post(format!("{}/git-upload-pack", self.url)))
            .header("Content-Type", "application/x-git-upload-pack-request")
            .header("Accept", "application/x-git-upload-pack-result")
            .body(body)
            .send()
            .await?;
        let bytes = marketplace::limited(response, BUDGET, &mut self.budget).await?;
        let start = bytes
            .windows(12)
            .position(|w| w == b"0008NAK\nPACK")
            .context("Missing shallow Git pack")?
            + 8;
        let repo = Repository {
            dir: tempfile::tempdir()?,
            url: String::new(),
            branch: String::new(),
            auth: Default::default(),
            bounded: true,
        };
        repo.git(&["init", "--quiet", "--bare", "--template="], &[], 1024)
            .await?;
        repo.git(
            &["index-pack", "--stdin", "--max-input-size=67108864"],
            &bytes[start..],
            256,
        )
        .await?;
        ensure!(
            repo.git(&["cat-file", "-t", &selected.commit], &[], 32)
                .await?
                == b"commit\n",
            "Expected commit"
        );
        let entry = repo
            .git(
                &[
                    "ls-tree",
                    "-l",
                    &selected.commit,
                    "--",
                    "dist/plugin.wormation-plugin",
                ],
                &[],
                512,
            )
            .await?;
        let fields: Vec<_> = std::str::from_utf8(&entry)?.split_whitespace().collect();
        ensure!(
            fields.len() == 5
                && matches!(fields[0], "100644" | "100755")
                && fields[1] == "blob"
                && object_id(fields[2])
                && fields[4] == "dist/plugin.wormation-plugin",
            "Publish dist/plugin.wormation-plugin as a regular file"
        );
        let size = fields[3].parse::<usize>()?;
        ensure!((1..=BUNDLE).contains(&size), "Git bundle exceeds 33 MiB");
        repo.read(&super::Blob {
            oid: fields[2].into(),
            size,
        })
        .await
    }
}

#[test]
fn tags_ignore_branches_and_peel_annotated_refs() {
    let mut bytes = String::new();
    for (reference, c) in [
        ("heads/v2.0.0", '0'),
        ("tags/v1.0.0", '1'),
        ("tags/v1.1.0", '2'),
        ("tags/v1.1.0^{}", '3'),
    ] {
        let line = format!("{} refs/{reference}\n", c.to_string().repeat(40));
        bytes.push_str(&format!("{:04x}{line}", line.len() + 4));
    }
    let tags = refs(bytes.as_bytes()).unwrap();
    assert_eq!(tags.len(), 2);
    assert_eq!(tags["v1.1.0"], "3".repeat(40));
}
