use super::*;
use std::time::Instant;

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn document_conversion(pool: PgPool) {
    let repeats = std::env::var("DOCUMENT_REPEATS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1)
        .max(1);
    for (format, input) in [
        (
            "yaml",
            Value::Array(vec![json!({"body":"id: \"007\"\nactive: true"}); 1000]),
        ),
        (
            "xml",
            json!([{"body":format!("<r>{}</r>","x".repeat(512*1024-7))}]),
        ),
    ] {
        let mut baseline = None;
        for fused in [false, true] {
            let mode = if fused { "fused" } else { "split" };
            if std::env::var("DOCUMENT_CASE").is_ok_and(|case| case != format!("{format}-{mode}")) {
                continue;
            }
            let mut definition = FlowDefinition {
                nodes: vec![
                    node("start", "trigger.start", Value::Null),
                    node(
                        "parse",
                        "core.parseDocument",
                        json!({"format":format,"text":"{{ $json.body }}","outputFormat":"tree","targetFormat":if fused {"json"} else {"value"}}),
                    ),
                ],
                edges: vec![Edge::new("start", "parse")],
            };
            if !fused {
                definition.nodes.push(node(
                    "write",
                    "core.writeDocument",
                    json!({"format":"json"}),
                ));
                definition.edges.push(Edge::new("parse", "write"));
            }
            let mut times = Vec::new();
            let mut bytes = 0;
            for _ in 0..repeats {
                let run = start(&pool, definition.clone(), input.clone()).await;
                let id = run.id;
                let now = Instant::now();
                assert_eq!(execute(&pool, run).await, Outcome::Succeeded);
                times.push(now.elapsed().as_secs_f64() * 1000.);
                let (count,size):(i64,i64) = sqlx::query_as("SELECT count(*),sum(size_bytes)::bigint FROM node_run_outputs WHERE tenant_id=$1 AND run_id=$2").bind(DEFAULT_TENANT_ID).bind(id).fetch_one(&pool).await.unwrap();
                assert_eq!(count, if fused { 2 } else { 3 });
                bytes = size;
                let rows = queue::port_items(
                    &pool,
                    DEFAULT_TENANT_ID,
                    id,
                    if fused { "parse" } else { "write" },
                    MAIN,
                )
                .await
                .unwrap();
                assert_eq!(rows.len(), input.as_array().unwrap().len());
                assert_eq!(baseline.get_or_insert_with(|| rows.clone()), &rows);
            }
            times.sort_by(f64::total_cmp);
            println!(
                "{format}-{mode}: n={repeats} p50={:.2}ms p99={:.2}ms {:.2} runs/s {bytes} bytes",
                times[repeats / 2],
                times[repeats * 99 / 100],
                1000. * repeats as f64 / times.iter().sum::<f64>()
            );
        }
    }
}
