use super::*;
use wormation_app::bundles;

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn limit_keeps_original_links_for_identical_rows(pool: PgPool) {
    let mut definition = FlowDefinition {
        nodes: vec![
            node("start", "trigger.start", Value::Null),
            node(
                "same",
                "core.set",
                json!({"keepOnlySet":true,"assignments":[{"name":"size","type":"number","value":"2"}]}),
            ),
        ],
        edges: vec![Edge::new("start", "same")],
    };
    for (name, config) in [
        (
            "first",
            json!({"$expressions":{"count":"{{ $json.size }}"}}),
        ),
        ("last", json!({"count":2,"keepLast":true})),
        ("none", json!({"count":0})),
    ] {
        let check = format!("check-{name}");
        definition.nodes.push(node(name, "core.limit", config));
        definition.nodes.push(node(
            &check,
            "core.set",
            json!({"assignments":[{"name":"origin","value":"{{ $('start').linked().id }}"}]}),
        ));
        definition.edges.push(Edge::new("same", name));
        definition.edges.push(Edge::new(name, &check));
    }
    let input = json!([{"id":"A"},{"id":"B"},{"id":"C"},{"id":"D"}]);
    let run = start(&pool, definition, input).await;
    let saved = flows::get(&pool, DEFAULT_TENANT_ID, run.flow_id)
        .await
        .unwrap()
        .unwrap();
    let last = saved
        .definition
        .nodes
        .iter()
        .find(|n| n.id == "last")
        .unwrap();
    assert_eq!(last.config, json!({"count":2,"keepLast":true}));
    let id = run.id;
    assert_eq!(execute(&pool, run).await, Outcome::Succeeded);
    for (check, a, b) in [("check-first", "A", "B"), ("check-last", "C", "D")] {
        assert_eq!(
            queue::port_items(&pool, DEFAULT_TENANT_ID, id, check, MAIN)
                .await
                .unwrap(),
            [
                json!({"size":2.0,"origin":a}),
                json!({"size":2.0,"origin":b})
            ]
        );
    }
    assert_eq!(
        states(&pool, id).await["check-none"].status,
        RunStatus::Skipped
    );
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn limit_smoke_flow_aggregates_the_two_smallest_scores(pool: PgPool) {
    let bundle = bundles::decode(include_str!(
        "../../../../../examples/node-smoke-tests/02-split-sort-deduplicate-limit-and-aggregate.json"
    ))
    .unwrap();
    let registry = Registry::with_builtins(&BuiltinOptions::default());
    let imports = bundles::prepare_draft_import(bundle.flows, None, &[], &registry).unwrap();
    let mut tx = pool.begin().await.unwrap();
    let rows = bundles::write(
        &mut tx,
        DEFAULT_TENANT_ID,
        &imports,
        None,
        "Import smoke flow",
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let flow = flows::get(&pool, DEFAULT_TENANT_ID, rows[0].1)
        .await
        .unwrap()
        .unwrap();
    let run = start(&pool, flow.definition.0, json!({})).await;
    let id = run.id;
    assert_eq!(execute(&pool, run).await, Outcome::Succeeded);
    assert_eq!(
        queue::port_items(&pool, DEFAULT_TENANT_ID, id, "aggregate", MAIN)
            .await
            .unwrap(),
        [json!({"scores":[{"score":1},{"score":2}]})]
    );
}
