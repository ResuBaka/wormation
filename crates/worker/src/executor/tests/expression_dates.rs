use super::*;

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn date_condition_and_template_match_preview(pool: PgPool) {
    let template = "Cutoff: {{ $json.date.add(-15, 'minutes') }}";
    let input = json!({"date":"2026-01-01T00:05:00Z"});
    let preview = wormation_expr::render(
        template,
        &wormation_expr::Scope::bare("", &input).item(&input, std::slice::from_ref(&input), 0),
    )
    .unwrap();
    assert_eq!(preview, "Cutoff: 2025-12-31T23:50:00+00:00");
    let definition = FlowDefinition {
        nodes: vec![
            node("start", "trigger.start", Value::Null),
            node(
                "filter",
                "core.filter",
                json!({"conditions":{"conditions":[{"left":"{{ $json.date.startOf('day').toUnix() }}","operator":"gt","right":"0"}]}}),
            ),
            node(
                "message",
                "core.set",
                json!({"assignments":[{"name":"label","value":template}]}),
            ),
        ],
        edges: vec![Edge::new("start", "filter"), Edge::new("filter", "message")],
    };
    let run = start(&pool, definition, input).await;
    let id = run.id;
    assert_eq!(execute(&pool, run).await, Outcome::Succeeded);
    let rows = queue::port_items(&pool, DEFAULT_TENANT_ID, id, "message", MAIN)
        .await
        .unwrap();
    assert_eq!(rows[0]["label"], preview);
}
