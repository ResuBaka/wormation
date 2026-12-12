use axum::body::Bytes;
use futures_util::{TryStreamExt, stream};
use wormation_db::{binary, workspace as store};
use wormation_engine::workspace::{Action, MAX_FILE_BYTES, Path, WriteFile};

use super::*;

const TENANT: Uuid = DEFAULT_TENANT_ID;
const KIND: &str = "core.workspaceFiles";

async fn file(pool: &PgPool, run: Uuid, bytes: Vec<u8>) -> binary::Reference {
    binary::write(pool, TENANT, run, stream::iter([Ok(Bytes::from(bytes))]))
        .await
        .unwrap()
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn workspace_globs_and_reads_the_same_bytes_after_a_worker_handoff(pool: PgPool) {
    let definition = FlowDefinition {
        nodes: vec![
            node("start", "trigger.start", Value::Null),
            node("write", KIND, json!({"operation":"write"})),
            node("wait", "core.wait", json!({"amount":5,"unit":"minutes"})),
            node("limit", "core.limit", json!({"count":1})),
            node(
                "glob",
                KIND,
                json!({"operation":"glob","pattern":"reports/**/*.bin"}),
            ),
            node("read", KIND, json!({"operation":"read"})),
        ],
        edges: ["start", "write", "wait", "limit", "glob", "read"]
            .windows(2)
            .map(|pair| Edge::new(pair[0], pair[1]))
            .collect(),
    };
    let mut run = start(&pool, definition, json!({})).await;
    let id = run.id;
    let a = file(&pool, id, vec![0, 0xff, 0x80]).await;
    let b = file(&pool, id, b"report contents".to_vec()).await;
    run.input.0 = json!([
        {"path": "reports/raw/b.bin", "binary":b},
        {"path": "reports/a.bin", "binary":a},
    ]);
    let registry = Registry::with_builtins(&BuiltinOptions::default());
    assert_eq!(
        run_once(&pool, &registry, LIMITS, run).await,
        Outcome::Suspended
    );
    sqlx::query("UPDATE runs SET run_after = now() WHERE tenant_id = $1 AND id = $2")
        .bind(TENANT)
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let resumed = queue::claim_next(&pool, "replacement-worker")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(resumed.id, id);
    let claim = resumed.claim();
    assert_eq!(
        run_once(&pool, &registry, LIMITS, resumed).await,
        Outcome::Succeeded
    );
    assert_eq!(states(&pool, id).await["write"].attempts, 1);
    assert_eq!(
        queue::port_items(&pool, TENANT, id, "glob", MAIN)
            .await
            .unwrap(),
        [
            json!({"path":"reports/a.bin","size":a.size}),
            json!({"path":"reports/raw/b.bin","size":b.size})
        ]
    );
    let output = queue::port_items(&pool, TENANT, id, "read", MAIN)
        .await
        .unwrap();
    for (row, expected) in output
        .iter()
        .zip([&[0, 0xff, 0x80][..], &b"report contents"[..]])
    {
        let object = row["binary"]["id"].as_str().unwrap().parse().unwrap();
        let chunks: Vec<_> = binary::chunks(&pool, TENANT, object)
            .try_collect()
            .await
            .unwrap();
        assert_eq!(chunks.concat(), expected);
    }

    queue::finish(&pool, claim, RunStatus::Succeeded, None)
        .await
        .unwrap();
    assert_eq!(store::files(&pool, TENANT, id).await.unwrap().len(), 2);
    assert!(wormation_db::runs::delete(&pool, TENANT, id).await.unwrap());
    assert!(store::files(&pool, TENANT, id).await.unwrap().is_empty());
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn workspace_replacements_are_atomic_and_reject_foreign_or_oversized_files(pool: PgPool) {
    let definition = || FlowDefinition {
        nodes: vec![node("start", "trigger.start", Value::Null)],
        edges: vec![],
    };
    let own = start(&pool, definition(), json!({})).await;
    let other = start(&pool, definition(), json!({})).await;
    let original = file(&pool, own.id, b"original".to_vec()).await;
    let replacement = file(&pool, own.id, b"replacement".to_vec()).await;
    let oversized = file(&pool, own.id, vec![0; MAX_FILE_BYTES as usize + 1]).await;
    let foreign = file(&pool, other.id, b"foreign".to_vec()).await;
    let put = |path, object| WriteFile {
        path: Path::parse(path).unwrap(),
        object,
    };

    let mut tx = pool.begin().await.unwrap();
    store::apply(
        &mut tx,
        TENANT,
        own.claim(),
        Action::Write(vec![put("a", original.id)]),
    )
    .await
    .unwrap()
    .unwrap();
    tx.commit().await.unwrap();
    for (bad, message) in [
        (put("b", foreign.id), "not found in this execution"),
        (put("b", oversized.id), "8 MiB"),
        (put("a/link", replacement.id), "both a file and a directory"),
        (put("a", replacement.id), "duplicate paths"),
    ] {
        let mut tx = pool.begin().await.unwrap();
        let error = store::apply(
            &mut tx,
            TENANT,
            own.claim(),
            Action::Write(vec![put("a", replacement.id), bad]),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains(message));
        tx.rollback().await.unwrap();
        let stayed = store::files(&pool, TENANT, own.id).await.unwrap();
        assert_eq!(stayed.len(), 1);
        assert_eq!(stayed[0].id, original.id);
    }
    let mut tx = pool.begin().await.unwrap();
    assert!(
        store::apply(
            &mut tx,
            Uuid::new_v4(),
            own.claim(),
            Action::Read(vec![Path::parse("a").unwrap()])
        )
        .await
        .unwrap()
        .is_none()
    );
    assert!(
        store::apply(
            &mut tx,
            TENANT,
            other.claim(),
            Action::Read(vec![Path::parse("a").unwrap()])
        )
        .await
        .unwrap_err()
        .to_string()
        .contains("not found")
    );
    store::apply(
        &mut tx,
        TENANT,
        own.claim(),
        Action::Write(vec![put("a", replacement.id)]),
    )
    .await
    .unwrap()
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        store::files(&pool, TENANT, own.id).await.unwrap()[0].id,
        replacement.id
    );
    sqlx::query("UPDATE runs SET data_policy = 'none' WHERE tenant_id = $1 AND id = $2")
        .bind(TENANT)
        .bind(own.id)
        .execute(&pool)
        .await
        .unwrap();
    queue::finish(
        &pool,
        own.claim(),
        RunStatus::Failed,
        Some("fixture failure"),
    )
    .await
    .unwrap();
    assert!(
        store::files(&pool, TENANT, own.id)
            .await
            .unwrap()
            .is_empty()
    );
}
