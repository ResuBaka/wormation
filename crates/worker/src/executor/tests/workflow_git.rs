use std::{path::Path, process::Command, sync::Arc};

use futures_util::TryStreamExt;
use wormation_app::git::{IndexEntry, Repository};
use wormation_credentials::{ResolveError, Resolved};
use wormation_db::{binary, workflow_git as git};

use super::*;

const TOKEN: &str = "worktree-test-token";
const KIND: &str = "core.workflowGit";
const TENANT: Uuid = DEFAULT_TENANT_ID;

struct FixtureCredential(String);

#[async_trait::async_trait]
impl CredentialResolver for FixtureCredential {
    async fn resolve(&self, _: Uuid) -> Result<Resolved, ResolveError> {
        let (public, secrets) = wormation_credentials::descriptor::by_id("httpBasic")
            .unwrap()
            .split(
                [
                    ("origin".into(), self.0.clone()),
                    ("username".into(), "fixture".into()),
                    ("password".into(), TOKEN.into()),
                ]
                .into(),
                true,
            )
            .unwrap();
        Ok(Resolved {
            kind: "httpBasic".into(),
            public,
            secrets,
        })
    }
}

fn remote(repo: &Path, args: &[&str]) -> String {
    let result = Command::new("git")
        .arg("--git-dir")
        .arg(repo)
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "fixture Git failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap().trim_end().into()
}

fn definition(url: &str, branch: &str) -> FlowDefinition {
    let credential = Uuid::from_u128(42);
    let git_step = |operation| {
        node(
            operation,
            KIND,
            json!({
                "operation":operation, "repositoryUrl":url, "branch":branch, "credential":credential,
                "message":"Publish fixture"
            }),
        )
    };
    let wait = |name| node(name, "core.wait", json!({"amount":5,"unit":"minutes"}));
    FlowDefinition {
        nodes: vec![
            node("start", "trigger.start", Value::Null),
            git_step("clone"),
            wait("before-pull"),
            git_step("pull"),
            node(
                "file",
                "core.textFile",
                json!({"operation":"write","text":"workflow payload"}),
            ),
            node(
                "write",
                "core.workspaceFiles",
                json!({"operation":"write","path":"docs/generated.txt"}),
            ),
            git_step("commit"),
            wait("before-push"),
            git_step("push"),
        ],
        edges: [
            "start",
            "clone",
            "before-pull",
            "pull",
            "file",
            "write",
            "commit",
            "before-push",
            "push",
        ]
        .windows(2)
        .map(|pair| Edge::new(pair[0], pair[1]))
        .collect(),
    }
}

async fn resume(pool: &PgPool, id: Uuid) -> queue::ClaimedRun {
    sqlx::query("UPDATE runs SET run_after = now() WHERE tenant_id = $1 AND id = $2")
        .bind(TENANT)
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    let run = queue::claim_next(pool, "replacement-git-worker")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(run.id, id);
    run
}

/// Simulate the remote accepting a Push before the worker records its checkpoint.
async fn publish_before_checkpoint(
    pool: &PgPool,
    id: Uuid,
    resolver: &FixtureCredential,
) -> String {
    let mut tx = pool.begin().await.unwrap();
    let checkout = git::checkout(&mut tx, TENANT, id).await.unwrap().unwrap();
    tx.commit().await.unwrap();
    let staged = checkout.staged.unwrap();
    let credential = resolver.resolve(checkout.target.credential).await.unwrap();
    let repo = Repository::open_workspace(&checkout.target, &credential)
        .await
        .unwrap();
    assert_eq!(repo.fetch_workspace().await.unwrap(), checkout.head);
    let mut entries = Vec::new();
    for entry in staged.files {
        let chunks: Vec<_> = binary::chunks(pool, TENANT, entry.file.id)
            .try_collect()
            .await
            .unwrap();
        let oid = repo.hash_blob(&chunks.concat()).await.unwrap();
        assert_eq!(oid, entry.oid);
        entries.push(IndexEntry {
            path: wormation_engine::workspace::Path::parse(&entry.file.path).unwrap(),
            oid,
            executable: entry.executable,
        });
    }
    let revision = repo
        .workspace_commit(
            checkout.head.as_deref(),
            &entries,
            &staged.message,
            staged.timestamp,
        )
        .await
        .unwrap();
    assert_eq!(revision, staged.revision);
    repo.push_workspace(checkout.head.as_deref(), &revision)
        .await
        .unwrap();
    revision
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres and an isolated HTTPS Git fixture with main, upstream, recovery and conflict branches"]
async fn workflow_git_publishes_and_recovers_without_overwriting_a_branch(pool: PgPool) {
    let Ok(url) = std::env::var("WORMATION_TEST_WORKFLOW_GIT_URL") else {
        return;
    };
    let repo =
        std::env::var_os("WORMATION_TEST_WORKFLOW_GIT_REPO").expect("fixture bare repository");
    let repo = Path::new(&repo);
    let origin = reqwest::Url::parse(&url)
        .unwrap()
        .origin()
        .ascii_serialization();
    let resolver = FixtureCredential(origin);
    let registry = Registry::with_builtins(&BuiltinOptions {
        binary_store: Some(Arc::new(wormation_integrations::PostgresBinaryStore(
            pool.clone(),
        ))),
        ..Default::default()
    });
    let upstream = remote(repo, &["rev-parse", "refs/heads/upstream"]);
    for branch in ["main", "recovery", "conflict"] {
        let run = start(&pool, definition(&url, branch), json!({})).await;
        let id = run.id;
        let reference = format!("refs/heads/{branch}");
        let original = remote(repo, &["rev-parse", &reference]);
        assert_eq!(
            super::super::run(&pool, &registry, LIMITS, run, &resolver)
                .await
                .unwrap(),
            Outcome::Suspended
        );
        if branch == "main" {
            remote(repo, &["update-ref", &reference, &upstream, &original]);
        }
        let run = resume(&pool, id).await;
        assert_eq!(
            super::super::run(&pool, &registry, LIMITS, run, &resolver)
                .await
                .unwrap(),
            Outcome::Suspended
        );
        let pull = queue::port_items(&pool, TENANT, id, "pull", MAIN)
            .await
            .unwrap();
        assert_eq!(
            pull[0]["status"],
            if branch == "main" {
                "pulled"
            } else {
                "unchanged"
            }
        );
        if branch == "conflict" {
            remote(repo, &["update-ref", &reference, &upstream, &original]);
        }
        let accepted = if branch == "recovery" {
            Some(publish_before_checkpoint(&pool, id, &resolver).await)
        } else {
            None
        };
        let run = resume(&pool, id).await;
        let outcome = super::super::run(&pool, &registry, LIMITS, run, &resolver)
            .await
            .unwrap();
        if branch == "conflict" {
            let Outcome::Failed(error) = outcome else {
                panic!("expected Git conflict, got {outcome:?}")
            };
            assert!(error.contains("Git branch advanced"));
            assert!(!error.contains(TOKEN));
            assert_eq!(remote(repo, &["rev-parse", &reference]), upstream);
            continue;
        }
        assert_eq!(outcome, Outcome::Succeeded);
        let pushed = queue::port_items(&pool, TENANT, id, "push", MAIN)
            .await
            .unwrap();
        assert!(!pushed[0].to_string().contains(TOKEN));
        let published = remote(repo, &["rev-parse", &reference]);
        assert_eq!(pushed[0]["revision"], published);
        assert_eq!(
            remote(repo, &["show", &format!("{reference}:docs/generated.txt")]),
            "workflow payload"
        );
        assert!(remote(repo, &["ls-tree", &reference, "run.sh"]).starts_with("100755"));
        if let Some(accepted) = accepted {
            assert_eq!(pushed[0]["status"], "alreadyPublished");
            assert_eq!(published, accepted);
            assert_eq!(
                remote(repo, &["rev-parse", &format!("{reference}^")]),
                original
            );
        } else {
            assert_eq!(pushed[0]["status"], "pushed");
            assert_eq!(
                remote(repo, &["show", &format!("{reference}:docs/upstream.txt")]),
                "upstream"
            );
        }
    }
}
