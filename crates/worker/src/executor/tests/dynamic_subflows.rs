use super::*;

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn selects_published_targets_and_resumes_the_recorded_child(pool: PgPool) {
    let child = FlowDefinition {
        nodes: vec![node(
            "accept",
            "trigger.subflow",
            json!({"inputSchema":{"properties":{"value":{"type":"integer"}},"required":["value"]}}),
        )],
        edges: vec![],
    };
    let first = save_subflow_test(&pool, &child).await;
    let second = save_subflow_test(&pool, &child).await;
    let owner = wormation_db::users::create(
        &pool,
        DEFAULT_TENANT_ID,
        "dynamic@example.test",
        "Operator",
        "fixture",
    )
    .await
    .unwrap()
    .id;
    let other_tenant =
        wormation_db::team::create_tenant(&pool, owner, "other-calls", "Other calls")
            .await
            .unwrap()
            .unwrap();
    let mut ids = Vec::new();
    for (tenant, enabled) in [(DEFAULT_TENANT_ID, false), (other_tenant, true)] {
        let target = flows::save(
            &pool,
            tenant,
            flows::Save {
                id: None,
                name: "Other",
                definition: &child,
                enabled,
                settings: None,
                credentials: &[],
                registrations: &[],
            },
        )
        .await
        .unwrap()
        .unwrap();
        ids.push(target.id);
    }

    // The manual caller must use the published schema, even when the draft changed.
    let mut draft = child;
    draft.nodes[0].config["inputSchema"]["properties"]["value"]["type"] = json!("string");
    flows::save(
        &pool,
        DEFAULT_TENANT_ID,
        flows::Save {
            id: Some(first),
            name: "Edited draft",
            definition: &draft,
            enabled: true,
            settings: None,
            credentials: &[],
            registrations: &[],
        },
    )
    .await
    .unwrap()
    .unwrap();

    let mut definition = call_definition(first, true);
    definition.nodes[1].config = json!({
        "mode": "dynamic",
        "selector": "{{ $json.route }}",
        "targets": [
            {"name":"first", "value":first}, {"name":"second", "value":second},
            {"name":"draft", "value":ids[0]}, {"name":"foreign", "value":ids[1]}
        ],
        "mapping": [{"name": "value", "value": "{{ $json.number }}"}]
    });

    for (alias, target) in [("first", first), ("second", second)] {
        let run = start(
            &pool,
            definition.clone(),
            json!([
                {"route":alias,"number":1}, {"route":"ignored","number":2}
            ]),
        )
        .await;
        let parent = run.id;
        assert_eq!(execute(&pool, run).await, Outcome::Suspended);
        let run = queue::claim_next(&pool, "child-worker")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(run.flow_id, target);
        let claim = run.claim();
        if target == first {
            sqlx::query(
                "UPDATE flows SET published_version = NULL WHERE tenant_id = $1 AND id = $2",
            )
            .bind(DEFAULT_TENANT_ID)
            .bind(first)
            .execute(&pool)
            .await
            .unwrap();
        }
        assert_eq!(execute(&pool, run).await, Outcome::Succeeded);
        queue::finish(&pool, claim, RunStatus::Succeeded, None)
            .await
            .unwrap();
        let mut resumed = queue::claim_next(&pool, "replacement-worker")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(resumed.id, parent);
        // Simulate a selector that would evaluate differently on the next worker.
        resumed.definition.0.nodes[1].config["selector"] = json!("unknown");
        let parent_claim = resumed.claim();
        assert_eq!(execute(&pool, resumed).await, Outcome::Succeeded);
        assert_eq!(
            queue::port_items(&pool, DEFAULT_TENANT_ID, parent, "call", "main")
                .await
                .unwrap(),
            [json!({"value":1}), json!({"value":2})]
        );
        let (children, count) =
            wormation_db::runs::children(&pool, DEFAULT_TENANT_ID, parent, "call", 10, 0)
                .await
                .unwrap();
        assert_eq!(count, 1);
        assert_eq!(children[0].id, claim.id);
        queue::finish(&pool, parent_claim, RunStatus::Succeeded, None)
            .await
            .unwrap();
    }

    for (alias, value, message) in [
        (
            "unknown",
            json!(1),
            "did not match an allowed sub-flow alias",
        ),
        ("second", json!("bad"), "must have type Integer"),
        ("draft", json!(1), "select a saved flow in this tenant"),
        ("foreign", json!(1), "select a saved flow in this tenant"),
    ] {
        let run = start(
            &pool,
            definition.clone(),
            json!({"route":alias,"number":value}),
        )
        .await;
        let claim = run.claim();
        let outcome = execute(&pool, run).await;
        assert!(
            matches!(outcome, Outcome::Failed(ref error) if error.contains(message)),
            "{outcome:?}"
        );
        let (_, count) =
            wormation_db::runs::children(&pool, DEFAULT_TENANT_ID, claim.id, "call", 10, 0)
                .await
                .unwrap();
        assert_eq!(count, 0);
        queue::finish(&pool, claim, RunStatus::Failed, None)
            .await
            .unwrap();
    }
}
