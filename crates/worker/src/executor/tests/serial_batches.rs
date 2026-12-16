use super::{Outcome, execute, node, save_subflow_test, start, states};
use serde_json::{Value, json};
use sqlx::PgPool;
use wormation_db::{DEFAULT_TENANT_ID, RunStatus, Uuid, flows, queue};
use wormation_engine::{Edge, FlowDefinition};

async fn claim(pool: &PgPool, worker: &str) -> queue::ClaimedRun {
    queue::claim_next(pool, worker).await.unwrap().unwrap()
}

fn parent_flow(child: Uuid, failure: &str, collect_results: bool) -> FlowDefinition {
    FlowDefinition {
        nodes: vec![
            node("start", "trigger.start", Value::Null),
            node(
                "batches",
                "core.executeFlow",
                json!({
                    "flowId": child,
                    "mode": "batches",
                    "batchSize": 2,
                    "batchFailure": failure,
                    "collectResults": collect_results,
                }),
            ),
        ],
        edges: vec![Edge::new("start", "batches")],
    }
}

async fn finish_child(pool: &PgPool, run: queue::ClaimedRun) {
    let claim = run.claim();
    let (status, error) = match execute(pool, run).await {
        Outcome::Succeeded => (RunStatus::Succeeded, None),
        Outcome::Failed(error) => (RunStatus::Failed, Some(error)),
        other => panic!("expected terminal child, got {other:?}"),
    };
    queue::finish(pool, claim, status, error.as_deref())
        .await
        .unwrap();
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn load_input_inside_loop_exposes_first_batch_without_running_target(pool: PgPool) {
    use wormation_app::runs::{self, Side, Start};
    use wormation_nodes::{BuiltinOptions, Registry};

    let registry = Registry::with_builtins(&BuiltinOptions::default());
    let tenant = DEFAULT_TENANT_ID;
    let graph = FlowDefinition {
        nodes: vec![
            node("start", "trigger.start", Value::Null),
            node(
                "outer",
                "core.loop",
                json!({"batchSize":2,"execution":"parallel","concurrency":3}),
            ),
            node("inner", "core.loop", json!({"batchSize":1})),
            node("first", "core.noop", Value::Null),
            node("target", "core.aggregate", Value::Null),
            node("after", "core.noop", Value::Null),
        ],
        edges: vec![
            Edge::new("start", "outer"),
            Edge::new("outer", "inner").ports("body", "main"),
            Edge::new("inner", "first").ports("body", "main"),
            Edge::new("first", "target"),
            Edge::new("target", "after"),
        ],
    };
    let saved = start(&pool, graph.clone(), json!({})).await;
    queue::finish(&pool, saved.claim(), RunStatus::Succeeded, None)
        .await
        .unwrap();
    let input = json!([{"sku":"A"},{"sku":"B"},{"sku":"C"}]);
    for (target, expected) in [("inner", 2), ("first", 1), ("target", 1)] {
        let request = Start {
            flow: saved.flow_id,
            draft: Some(&graph),
            trace_detail: false,
            trigger_node: Some("start"),
            target_node: Some(target),
            stop_before_target: true,
            pinned_input: false,
            reuse_run: None,
            historical: None,
            breakpoint_nodes: &[],
            settings: None,
            input: &input,
        };
        let id = runs::start(&pool, &registry, tenant, Start { ..request })
            .await
            .unwrap();
        let run = claim(&pool, "preview").await;
        assert_eq!(run.id, id);
        let fence = run.claim();
        assert_eq!(execute(&pool, run).await, Outcome::Succeeded);
        queue::finish(&pool, fence, RunStatus::Succeeded, None)
            .await
            .unwrap();
        let page = runs::node_data(
            &pool,
            &registry,
            tenant,
            runs::Page {
                run: id,
                node: target,
                side: Side::Input,
                source: "",
                port: "",
                offset: 0,
                limit: 10,
                max_item_bytes: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(page.items, json!(&input.as_array().unwrap()[..expected]));
        assert!(page.node_state.is_none());
        assert!(!states(&pool, id).await.contains_key("after"));
        let children: i64 =
            sqlx::query_scalar("SELECT count(*) FROM runs WHERE tenant_id=$1 AND parent_run_id=$2")
                .bind(tenant)
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(children, 0);
        if target == "target" {
            let test = runs::start(
                &pool,
                &registry,
                tenant,
                Start {
                    stop_before_target: false,
                    reuse_run: Some(id),
                    ..request
                },
            )
            .await
            .unwrap();
            let run = claim(&pool, "test").await;
            assert_eq!(run.id, test);
            assert_eq!(execute(&pool, run).await, Outcome::Succeeded);
            assert_eq!(
                queue::port_items(&pool, tenant, test, target, "main")
                    .await
                    .unwrap(),
                vec![json!({"items":[{"sku":"A"}]})]
            );
            assert!(!states(&pool, test).await.contains_key("after"));
        }
    }
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn inline_failure_in_first_parallel_child_stops_or_delays_next_wave(pool: PgPool) {
    for policy in ["stop", "continue"] {
        let mut body = Edge::new("loop", "number");
        body.from_port = "body".into();
        let graph = FlowDefinition {
            nodes: vec![
                node("start", "trigger.start", Value::Null),
                node(
                    "loop",
                    "core.loop",
                    json!({"execution":"parallel","concurrency":2,
                    "pauseMs":60000, "batchFailure":policy, "output":"summary"}),
                ),
                node(
                    "number",
                    "core.set",
                    json!({"assignments":[
                        {"name":"id","type":"number","value":"{{ $json.id }}"}
                    ]}),
                ),
            ],
            edges: vec![Edge::new("start", "loop"), body],
        };
        let parent = start(&pool, graph, json!([{"id":"bad"},{"id":2},{"id":3}])).await;
        let id = parent.id;
        assert_eq!(execute(&pool, parent).await, Outcome::Suspended);
        for _ in 0..2 {
            finish_child(&pool, claim(&pool, "wave").await).await;
        }
        let resumed = claim(&pool, "parent").await;
        let fence = resumed.claim();
        let outcome = execute(&pool, resumed).await;
        if policy == "stop" {
            assert!(
                matches!(outcome,Outcome::Failed(ref e) if e.contains("Batch 1 failed: node `number` failed"))
            );
            queue::finish(&pool, fence, RunStatus::Failed, None)
                .await
                .unwrap();
        } else {
            assert_eq!(outcome, Outcome::Suspended);
            assert!(queue::claim_next(&pool, "early").await.unwrap().is_none());
            wormation_db::runs::request_cancel(&pool, DEFAULT_TENANT_ID, id)
                .await
                .unwrap();
            let cancelled: i64 = sqlx::query_scalar("SELECT count(*) FROM runs WHERE tenant_id=$1 AND parent_run_id=$2 AND status='cancelled'")
                .bind(DEFAULT_TENANT_ID).bind(id).fetch_one(&pool).await.unwrap();
            assert_eq!(cancelled, 1);
        }
    }
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn inline_nested_waves_remain_ordered_and_resume_after_barrier(pool: PgPool) {
    let mut outer = Edge::new("outer", "inner");
    outer.from_port = "body".into();
    let mut inner = Edge::new("inner", "pack");
    inner.from_port = "body".into();
    let graph = FlowDefinition {
        nodes: vec![
            node("start", "trigger.start", Value::Null),
            node(
                "outer",
                "core.loop",
                json!({"batchSize":2,"execution":"parallel","concurrency":2}),
            ),
            node("inner", "core.loop", json!({"batchSize":1})),
            node("pack", "core.aggregate", Value::Null),
            node("done", "core.noop", Value::Null),
        ],
        edges: vec![
            Edge::new("start", "outer"),
            outer,
            inner,
            Edge::new("outer", "done"),
        ],
    };
    let parent = start(
        &pool,
        graph,
        json!([{"id":1},{"id":2},{"id":3},{"id":4},{"id":5}]),
    )
    .await;
    let root = parent.id;
    assert_eq!(execute(&pool, parent).await, Outcome::Suspended);
    let first = claim(&pool, "a").await;
    let second = claim(&pool, "b").await;
    assert!(queue::claim_next(&pool, "extra").await.unwrap().is_none());
    for iteration in [second, first] {
        let id = iteration.id;
        assert_eq!(execute(&pool, iteration).await, Outcome::Suspended);
        for i in 0..2 {
            finish_child(&pool, claim(&pool, "inner").await).await;
            let resumed = claim(&pool, "inner").await;
            assert_eq!(resumed.id, id);
            if i == 0 {
                assert_eq!(execute(&pool, resumed).await, Outcome::Suspended);
            } else {
                finish_child(&pool, resumed).await;
            }
        }
    }
    let resumed = claim(&pool, "c").await;
    assert_eq!(resumed.id, root);
    assert_eq!(execute(&pool, resumed).await, Outcome::Suspended);
    assert_eq!(
        execute(&pool, claim(&pool, "c").await).await,
        Outcome::Suspended
    );
    finish_child(&pool, claim(&pool, "c").await).await;
    finish_child(&pool, claim(&pool, "c").await).await;
    assert_eq!(
        execute(&pool, claim(&pool, "c").await).await,
        Outcome::Succeeded
    );
    assert_eq!(
        queue::port_items(&pool, DEFAULT_TENANT_ID, root, "done", "main")
            .await
            .unwrap(),
        (1..=5)
            .map(|id| json!({"items":[{"id":id}]}))
            .collect::<Vec<_>>()
    );
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn stops_dispatch_when_collected_batches_exceed_the_parent_budget(pool: PgPool) {
    use super::{BuiltinOptions, LIMITS, Limits, Registry, run_once};

    let child = save_subflow_test(
        &pool,
        &FlowDefinition {
            nodes: vec![
                node("accept", "trigger.subflow", Value::Null),
                node(
                    "expand",
                    "core.set",
                    json!({"assignments": [
                        {"name":"body", "type":"string", "value":"x".repeat(80)}
                    ]}),
                ),
            ],
            edges: vec![Edge::new("accept", "expand")],
        },
    )
    .await;
    let registry = Registry::with_builtins(&BuiltinOptions::default());
    let limits = Limits {
        max_node_output_bytes: 300,
        ..LIMITS
    };
    let mut parent = start(
        &pool,
        parent_flow(child, "stop", true),
        json!([{}, {}, {}, {}, {}]),
    )
    .await;
    for _ in 0..2 {
        assert_eq!(
            run_once(&pool, &registry, limits.clone(), parent).await,
            Outcome::Suspended
        );
        finish_child(&pool, claim(&pool, "worker").await).await;
        parent = claim(&pool, "worker").await;
    }
    let outcome = run_once(&pool, &registry, limits, parent).await;
    let Outcome::Failed(error) = outcome else {
        panic!("expected output budget failure")
    };
    assert!(error.contains("sub-flow outputs exceed the node byte limit"));
    assert!(queue::claim_next(&pool, "worker").await.unwrap().is_none());
}

async fn release_wait(pool: &PgPool, id: Uuid) {
    sqlx::query(
        "UPDATE runs SET run_after = now() WHERE tenant_id = $1 AND id = $2 AND status = 'waiting'",
    )
    .bind(DEFAULT_TENANT_ID)
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
}

async fn abandon_parent(pool: &PgPool, claim: queue::Claim, budget: i32) {
    sqlx::query("UPDATE runs SET heartbeat_at = now() - interval '2 minutes' WHERE tenant_id = $1 AND id = $2")
        .bind(DEFAULT_TENANT_ID)
        .bind(claim.id)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(queue::requeue_stale(pool, 60, budget).await.unwrap(), 1);
    assert!(queue::node_started(pool, claim, "batches").await.is_err());
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn reclaimed_batch_run_reuses_committed_children_and_keeps_input_order(pool: PgPool) {
    queue::set_tenant_concurrency(&pool, DEFAULT_TENANT_ID, Some(1))
        .await
        .unwrap();
    let child_definition = FlowDefinition {
        nodes: vec![
            node("accept", "trigger.subflow", Value::Null),
            node("pace", "core.wait", json!({"amount": 60})),
        ],
        edges: vec![Edge::new("accept", "pace")],
    };
    let child_flow = save_subflow_test(&pool, &child_definition).await;
    let mut definition = parent_flow(child_flow, "stop", true);
    definition.edges.clear();
    // The second batch spans two saved predecessor ports.
    for source in ["left", "right"] {
        definition.nodes.push(node(
            source,
            "core.splitOut",
            json!({"field": source, "outputField": "id"}),
        ));
        definition.edges.push(Edge::new("start", source));
        definition.edges.push(Edge::new(source, "batches"));
    }
    let first = start(
        &pool,
        definition,
        json!({"left": [1, 2, 3], "right": [4, 5]}),
    )
    .await;
    let parent = first.id;
    assert_eq!(execute(&pool, first).await, Outcome::Suspended);
    let mut children = Vec::new();

    for ids in [vec![1, 2], vec![3, 4], vec![5]] {
        let child = claim(&pool, "replacement").await;
        assert_eq!(child.flow_id, child_flow);
        assert_eq!(
            child.definition.0, child_definition,
            "child version changed"
        );
        let expected: Vec<_> = ids.iter().map(|id| json!({"id": id})).collect();
        assert_eq!(child.input.0, json!(expected));
        children.push(child.id);
        let id = child.id;
        assert_eq!(execute(&pool, child).await, Outcome::Suspended);
        assert!(
            queue::claim_next(&pool, "replacement")
                .await
                .unwrap()
                .is_none()
        );
        if children.len() == 1 {
            let unrelated = start(
                &pool,
                FlowDefinition {
                    nodes: vec![node("start", "trigger.start", Value::Null)],
                    edges: vec![],
                },
                json!({"unrelated": true}),
            )
            .await;
            assert_ne!(unrelated.id, parent);
            let unrelated_claim = unrelated.claim();
            assert_eq!(execute(&pool, unrelated).await, Outcome::Succeeded);
            queue::finish(&pool, unrelated_claim, RunStatus::Succeeded, None)
                .await
                .unwrap();
            // Change the saved draft while the original batch is waiting.
            flows::save(
                &pool,
                DEFAULT_TENANT_ID,
                flows::Save {
                    id: Some(child_flow),
                    name: "Changed after batch one",
                    definition: &FlowDefinition {
                        nodes: vec![node("accept", "trigger.subflow", Value::Null)],
                        edges: vec![],
                    },
                    enabled: true,
                    settings: None,
                    credentials: &[],
                    registrations: &[],
                },
            )
            .await
            .unwrap()
            .unwrap();
        }
        release_wait(&pool, id).await;
        let resumed = claim(&pool, "replacement").await;
        assert_eq!(resumed.id, id);
        finish_child(&pool, resumed).await;

        if children.len() == 1 {
            assert!(
                wormation_db::runs::delete(&pool, DEFAULT_TENANT_ID, id)
                    .await
                    .unwrap()
            );
            let abandoned = claim(&pool, "lost-worker").await;
            assert_eq!(abandoned.id, parent);
            let stale = abandoned.claim();
            assert_eq!(
                queue::node_started(&pool, stale, "batches").await.unwrap(),
                1
            );
            // Drop this claim after the first child commits, before batch two
            // is published. Exercise the same stale-heartbeat recovery as a killed worker.
            abandon_parent(&pool, stale, 2).await;
        }
        let caller = claim(&pool, "replacement").await;
        assert_eq!(caller.id, parent);
        let token = caller.claim();
        let result = execute(&pool, caller).await;
        assert_eq!(
            result,
            if children.len() == 3 {
                Outcome::Succeeded
            } else {
                Outcome::Suspended
            },
        );
        if children.len() == 3 {
            // Losing the worker after writing the summary but before settling
            // the run must also leave the completed batch node intact.
            abandon_parent(&pool, token, 3).await;
            let recovered = claim(&pool, "replacement").await;
            assert_eq!(recovered.id, parent);
            assert_eq!(execute(&pool, recovered).await, Outcome::Succeeded);
        }
    }

    let committed: Vec<(i32, Uuid, RunStatus)> = sqlx::query_as(
        "SELECT ordinal, child_run_id, status FROM subflow_calls
         WHERE tenant_id = $1 AND parent_run_id = $2 AND node_id = 'batches' ORDER BY ordinal",
    )
    .bind(DEFAULT_TENANT_ID)
    .bind(parent)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        committed,
        children
            .into_iter()
            .zip(1..)
            .map(|(id, ordinal)| (ordinal, id, RunStatus::Succeeded))
            .collect::<Vec<_>>(),
    );
    assert_eq!(states(&pool, parent).await["batches"].attempts, 1);
    assert_eq!(
        queue::port_items(&pool, DEFAULT_TENANT_ID, parent, "batches", "main")
            .await
            .unwrap(),
        [
            json!({"items": 5, "batches": 3, "succeeded": 3, "failed": 0,
                "results": [{"id": 1}, {"id": 2}, {"id": 3}, {"id": 4}, {"id": 5}]
            })
        ],
    );
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn failed_batches_follow_policy_without_collecting_outputs(pool: PgPool) {
    let child = save_subflow_test(
        &pool,
        &FlowDefinition {
            nodes: vec![
                node("accept", "trigger.subflow", Value::Null),
                node(
                    "write",
                    "core.set",
                    json!({"assignments": [
                        {"name":"id", "type":"number", "value":"{{ $json.id }}"}
                    ]}),
                ),
            ],
            edges: vec![Edge::new("accept", "write")],
        },
    )
    .await;
    for policy in ["stop", "continue"] {
        let caller = start(
            &pool,
            parent_flow(child, policy, false),
            json!([{"id": "bad"}, {"id": 2}, {"id": 3}]),
        )
        .await;
        let id = caller.id;
        assert_eq!(execute(&pool, caller).await, Outcome::Suspended);
        finish_child(&pool, claim(&pool, "worker").await).await;
        let resumed = claim(&pool, "worker").await;
        let parent_claim = resumed.claim();
        let outcome = execute(&pool, resumed).await;
        if policy == "stop" {
            let Outcome::Failed(error) = outcome else {
                panic!("expected stopped batch")
            };
            assert!(
                error.contains("batch 1") && error.contains("failed"),
                "{error}"
            );
            assert!(queue::claim_next(&pool, "worker").await.unwrap().is_none());
            queue::finish(&pool, parent_claim, RunStatus::Failed, Some(&error))
                .await
                .unwrap();
        } else {
            assert_eq!(outcome, Outcome::Suspended);
            finish_child(&pool, claim(&pool, "worker").await).await;
            assert_eq!(
                execute(&pool, claim(&pool, "worker").await).await,
                Outcome::Succeeded
            );
            assert_eq!(states(&pool, id).await["batches"].error_count, 1);
            assert_eq!(
                queue::port_items(&pool, DEFAULT_TENANT_ID, id, "batches", "main")
                    .await
                    .unwrap(),
                [json!({"items": 3, "batches": 2, "succeeded": 1, "failed": 1})],
            );
            let recorded: Vec<(bool, i32)> = sqlx::query_as(
                "SELECT wait, output_bytes FROM subflow_calls WHERE tenant_id = $1 AND parent_run_id = $2 ORDER BY ordinal",
            ).bind(DEFAULT_TENANT_ID).bind(id).fetch_all(&pool).await.unwrap();
            assert_eq!(recorded, [(false, 0), (false, 0)]);
        }
    }
}
