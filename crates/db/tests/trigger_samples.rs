use serde_json::json;
use wormation_db::{
    DEFAULT_TENANT_ID as TENANT, PgPool, Uuid, flows,
    trigger_samples::{self, Acquisition, Outcome, Selection},
    triggers,
};
use wormation_triggers::Webhook;

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn capture_is_caller_scoped_single_use_and_never_queues_a_run(pool: PgPool) {
    let node = "web";
    let draft = serde_json::from_value(json!({
        "nodes": [{"id":node, "type":"trigger.webhook", "config":{"path":"capture"}}]
    }))
    .unwrap();
    let flow = flows::save(
        &pool,
        TENANT,
        flows::Save {
            id: None,
            name: "Trigger sample fixture",
            definition: &draft,
            enabled: false,
            settings: None,
            credentials: &[],
            registrations: &[],
        },
    )
    .await
    .unwrap()
    .unwrap();
    let actor = Uuid::new_v4();
    let selection = || Selection {
        tenant: TENANT,
        actor,
        flow: flow.id,
        node,
        draft_key: &[1; 32],
    };
    let config = Webhook::parse(&json!({"path":"capture"})).unwrap();
    let acquisition = |token_hash| Acquisition::Webhook {
        config: &config,
        token_hash,
    };
    let first = trigger_samples::create(&pool, selection(), acquisition(b"first"))
        .await
        .unwrap()
        .unwrap();
    assert!(
        trigger_samples::create(&pool, selection(), acquisition(b"duplicate"))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        trigger_samples::get(&pool, Uuid::new_v4(), actor, first.id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        trigger_samples::get(&pool, TENANT, Uuid::new_v4(), first.id)
            .await
            .unwrap()
            .is_none()
    );
    trigger_samples::note_oversized(&pool, TENANT, first.id)
        .await
        .unwrap();
    assert_eq!(
        triggers::lookup_listener(&pool, "default", "capture", b"first")
            .await
            .unwrap()
            .unwrap()
            .sample_id,
        Some(first.id),
    );
    let (a, b) = tokio::join!(
        trigger_samples::webhook(&pool, TENANT, first.id, Outcome::Ready(json!({"body":1}))),
        trigger_samples::webhook(&pool, TENANT, first.id, Outcome::Ready(json!({"body":2}))),
    );
    assert_ne!(a.unwrap(), b.unwrap());
    let ready = trigger_samples::get(&pool, TENANT, actor, first.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ready.status, "ready");
    assert!(ready.input.unwrap().0["body"].is_number());
    assert!(
        triggers::lookup_listener(&pool, "default", "capture", b"first")
            .await
            .unwrap()
            .is_none()
    );

    let expired = trigger_samples::create(&pool, selection(), acquisition(b"expired"))
        .await
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE trigger_samples SET wait_until = now() WHERE tenant_id = $1 AND id = $2")
        .bind(TENANT)
        .bind(expired.id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        trigger_samples::get(&pool, TENANT, actor, expired.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "expired"
    );
    assert!(
        !trigger_samples::webhook(&pool, TENANT, expired.id, Outcome::Ready(json!({})))
            .await
            .unwrap()
    );
    assert!(
        triggers::lookup_listener(&pool, "default", "capture", b"expired")
            .await
            .unwrap()
            .is_none()
    );

    let source = wormation_triggers::event::Source::File {
        directory: "incoming".into(),
    };
    let sample = trigger_samples::create(&pool, selection(), Acquisition::Read(&source))
        .await
        .unwrap()
        .unwrap();
    let (a, b) = tokio::join!(trigger_samples::claim(&pool), trigger_samples::claim(&pool));
    let job = a
        .unwrap()
        .xor(b.unwrap())
        .expect("one worker owns the sample read");
    assert_eq!(job.id, sample.id);
    trigger_samples::cancel(&pool, TENANT, actor, sample.id)
        .await
        .unwrap();
    trigger_samples::finish(&pool, job, Outcome::Ready(json!({"name":"example.txt"})))
        .await
        .unwrap();
    assert!(
        trigger_samples::get(&pool, TENANT, actor, sample.id)
            .await
            .unwrap()
            .is_none()
    );

    let run_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM runs WHERE tenant_id = $1 AND flow_id = $2")
            .bind(TENANT)
            .bind(flow.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(run_count, 0);
}
