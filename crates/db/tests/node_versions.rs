use serde_json::json;
use wormation_db::{DEFAULT_TENANT_ID as TENANT, PgPool, flows, queue};
use wormation_engine::FlowDefinition;

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn cutover_fences_legacy_claims_on_both_transports(pool: PgPool) {
    let flow = flows::save(
        &pool,
        TENANT,
        flows::Save {
            id: None,
            name: "legacy",
            definition: &FlowDefinition::default(),
            enabled: true,
            settings: None,
            credentials: &[],
            registrations: &[],
        },
    )
    .await
    .unwrap()
    .unwrap();
    let run = queue::enqueue(
        &pool,
        TENANT,
        flow.id,
        queue::Start::new("test", queue::RunMode::Trigger),
        &json!({}),
        None,
    )
    .await
    .unwrap()
    .unwrap();
    let write = "UPDATE runs SET definition='{\"nodes\":[{\"id\":\"start\",\"type\":\"trigger.start\",\"behaviorVersion\":1}],\"edges\":[]}' WHERE tenant_id=$1 AND id=$2";
    assert!(
        sqlx::query(write)
            .bind(TENANT)
            .bind(run)
            .execute(&pool)
            .await
            .unwrap_err()
            .to_string()
            .contains("coordinated cutover")
    );
    sqlx::query("SELECT activate_node_behavior_versions()")
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        queue::claim_next(&pool, "old")
            .await
            .unwrap_err()
            .to_string()
            .contains("incompatible Wormation replica")
    );
    let mut tx = pool.begin().await.unwrap();
    assert!(
        queue::claim_by_id(&mut tx, "old", TENANT, run)
            .await
            .unwrap_err()
            .to_string()
            .contains("incompatible Wormation replica")
    );
    tx.rollback().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL wormation.behavior_epoch = '1'")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(write)
        .bind(TENANT)
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    let claimed = queue::claim_by_id(&mut tx, "new", TENANT, run)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(claimed.definition.0.nodes[0].behavior_version, Some(1));
    tx.commit().await.unwrap();
}
