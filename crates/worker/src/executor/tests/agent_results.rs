use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use axum::{Json, Router, extract::State, routing::post};
use tokio::{net::TcpListener, sync::Notify};

use super::*;

#[derive(Clone, Default)]
struct Fixture {
    calls: Arc<Mutex<BTreeMap<String, usize>>>,
    tools: Arc<AtomicUsize>,
    repairing: Arc<Notify>,
}

fn result_schema() -> Value {
    json!({
        "type":"object", "required":["number","found"], "additionalProperties":false,
        "properties":{"number":{"type":"integer"},"found":{"type":"boolean"}}
    })
}

async fn mock_completion(State(fixture): State<Fixture>, Json(body): Json<Value>) -> Json<Value> {
    let mode = body["model"].as_str().unwrap();
    let count = {
        let mut calls = fixture.calls.lock().unwrap();
        let count = calls.entry(mode.to_owned()).or_default();
        *count += 1;
        *count
    };
    let messages = body["messages"].as_array().unwrap();
    let last = messages.last().unwrap();
    let message = match (mode, count) {
        ("skill", 1) => {
            let loader = &body["tools"][1]["function"];
            assert_eq!(loader["name"], "load_skill");
            let description = loader["description"].as_str().unwrap();
            assert!(!description.contains("private procedure"));
            let catalogue: Value =
                serde_json::from_str(description.split_once("Available skills: ").unwrap().1)
                    .unwrap();
            assert_eq!(catalogue[0]["revision"], 1);
            json!({"tool_calls":[{"id":"skill-1","type":"function",
                "function":{"name":"load_skill","arguments":json!({"id":catalogue[0]["id"]}).to_string()}}]})
        }
        ("skill", 2 | 3) => {
            let loaded: Value = serde_json::from_str(last["content"].as_str().unwrap()).unwrap();
            assert_eq!(loaded[0]["instructions"], "private procedure {{ $json }}");
            assert_eq!(loaded[0]["bindings"]["find"], "lookup");
            if count == 2 {
                fixture.repairing.notify_one();
                return std::future::pending().await;
            }
            json!({"tool_calls":[{"id":"lookup-1","type":"function",
                "function":{"name":"lookup","arguments":"{\"number\":8}"}}]})
        }
        ("skill", 4) => {
            assert!(last["content"].as_str().unwrap().contains("Order found"));
            json!({"content":r#"{"number":8,"found":true}"#})
        }
        (_, 1) => {
            assert_eq!(body["tools"][0]["function"]["name"], "lookup");
            if mode != "legacy" {
                assert!(
                    messages[0]["content"]
                        .as_str()
                        .unwrap()
                        .contains("Final result JSON schema")
                );
            }
            assert!(body["response_format"].is_null());
            json!({"tool_calls":[{"id":"lookup-1","type":"function",
                "function":{"name":"lookup","arguments":"{\"number\":8}"}}]})
        }
        (_, 2) => {
            assert_eq!(last["role"], "tool");
            assert!(last["content"].as_str().unwrap().contains("Order found"));
            let content = match mode {
                "legacy" => "Order 8 found",
                "valid" => r#"{"number":8,"found":true}"#,
                _ => r#"{"number":"8","found":true}"#,
            };
            json!({"content":content})
        }
        (_, 3) => {
            assert!(body["tools"].is_null());
            assert_eq!(
                body["response_format"]["json_schema"]["schema"],
                result_schema()
            );
            assert_eq!(messages.len(), 2);
            assert_eq!(last["role"], "user");
            assert_eq!(last["content"], r#"{"number":"8","found":true}"#);
            if mode == "interrupted" {
                fixture.repairing.notify_one();
                return std::future::pending().await;
            }
            match mode {
                "repair-invalid" => json!({"content":"still invalid"}),
                "repair-ok" => json!({"content":r#"{"number":8,"found":true}"#}),
                _ => panic!("a repair should not run in {mode}"),
            }
        }
        _ => panic!("unexpected extra model call in {mode}"),
    };
    let usage = if mode == "tokens" { (50, 14) } else { (4, 2) };
    Json(json!({"choices":[{"message": message}],"usage":{
        "prompt_tokens":usage.0, "completion_tokens":usage.1
    }}))
}

fn workflow(base: &str, mode: &str) -> FlowDefinition {
    let mut config = json!({
        "model":mode, "credential":Uuid::new_v4(),
        "tools":[{
            "kind":"http", "name":"lookup", "url":format!("{base}/lookup"),
            "schema":{"type":"object","properties":{"number":{"type":"integer"}},"required":["number"]}
        }]
    });
    if mode != "legacy" {
        config["outputSchema"] = result_schema();
        config["repairOutput"] = json!(mode != "repair-disabled");
    }
    if mode == "steps" {
        config["maxSteps"] = json!(2);
    }
    if mode == "tokens" {
        config["maxTokens"] = json!(128);
    }
    let mut agent = node("agent", "ai.agent", config);
    agent.settings.on_error = OnError::ErrorOutput;
    FlowDefinition {
        nodes: vec![node("start", "trigger.start", Value::Null), agent],
        edges: vec![Edge::new("start", "agent")],
    }
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn structured_agent_results_validate_and_repair_without_reissuing_tools(pool: PgPool) {
    let fixture = Fixture::default();
    let api = Router::new()
        .route("/v1/chat/completions", post(mock_completion))
        .route(
            "/lost",
            post(|State(fixture): State<Fixture>| async move {
                fixture.tools.fetch_add(1, Ordering::SeqCst);
                fixture.repairing.notify_one();
                std::future::pending::<String>().await
            }),
        )
        .route(
            "/lookup",
            post(
                |State(fixture): State<Fixture>, Json(input): Json<Value>| async move {
                    assert_eq!(input, json!({"number":8}));
                    fixture.tools.fetch_add(1, Ordering::SeqCst);
                    "Order found"
                },
            ),
        )
        .with_state(fixture.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let resolver = TestAiCredential(format!("{base}/v1"));
    let provider = tokio::spawn(async move { axum::serve(listener, api).await.unwrap() });
    let registry = Registry::with_builtins(&BuiltinOptions::default());
    let cases = [
        ("skill", None, 3),
        ("valid", None, 2),
        ("repair-ok", None, 3),
        ("repair-invalid", Some("result is not JSON"), 3),
        ("repair-disabled", Some("expected Integer"), 2),
        ("steps", Some("model step or token limit"), 2),
        ("tokens", Some("model step or token limit"), 2),
        ("legacy", None, 2),
    ];
    let input = json!({"instruction":"Look up order 8"});
    for (mode, expected_error, calls) in cases {
        let count_before = fixture.tools.load(Ordering::SeqCst);
        let mut definition = workflow(&base, mode);
        if mode == "skill" {
            use wormation_app::agent_library::{Request, execute};
            let actor = Uuid::new_v4();
            let mut first = Value::Null;
            for body in ["private procedure {{ $json }}", "new instructions"] {
                let command = |operation: &str| Request {
                    operation: operation.into(),
                    name: "investigate".into(),
                    description: "Look up orders".into(),
                    instructions: body.into(),
                    aliases: vec!["find".into()],
                    ..Default::default()
                };
                execute(&pool, DEFAULT_TENANT_ID, actor, command("save"))
                    .await
                    .unwrap();
                let revision = execute(&pool, DEFAULT_TENANT_ID, actor, command("publish"))
                    .await
                    .unwrap();
                if first.is_null() {
                    first = revision["id"].clone()
                }
            }
            definition.nodes[1].config["skills"] =
                json!([{"id":first,"bindings":{"find":"lookup"}}]);
            assert!(
                wormation_db::agent_skills::validate(
                    &mut pool.acquire().await.unwrap(),
                    Uuid::new_v4(),
                    &definition
                )
                .await
                .is_err()
            );
        }
        let run = start(&pool, definition, input.clone()).await;
        let id = run.id;
        let run = if mode == "skill" {
            interrupt(&pool, &registry, run, &resolver, &fixture).await
        } else {
            run
        };
        let claim = run.claim();
        assert_eq!(
            crate::executor::run(&pool, &registry, LIMITS, run, &resolver)
                .await
                .unwrap(),
            Outcome::Succeeded
        );
        let main = queue::port_items(&pool, DEFAULT_TENANT_ID, id, "agent", "main")
            .await
            .unwrap();
        let errors = queue::port_items(&pool, DEFAULT_TENANT_ID, id, "agent", "error")
            .await
            .unwrap();
        if mode == "skill" {
            let (steps, _) = wormation_db::ai::trace(&pool, DEFAULT_TENANT_ID, id, "agent", 10, 0)
                .await
                .unwrap();
            let step = steps[2].step.0.clone().without_provider_state();
            assert!(!json!(step).to_string().contains("private procedure"));
            assert_eq!(json!(step)["tool"]["skill"]["revision"], 1);
        }
        if let Some(expected) = expected_error {
            assert!(main.is_empty());
            assert_eq!(errors[0]["item"], input);
            let error = errors[0]["error"].as_str().unwrap();
            assert!(error.contains(expected), "{mode}: {error}");
        } else {
            assert!(errors.is_empty());
            if mode == "legacy" {
                assert_eq!(main[0]["text"], "Order 8 found");
                assert!(main[0].get("result").is_none());
            } else {
                assert_eq!(main[0]["result"], json!({"number":8,"found":true}));
            }
            assert_eq!(main[0]["usage"]["input_tokens"], calls * 4);
        }
        assert_eq!(
            fixture.calls.lock().unwrap()[mode],
            calls + usize::from(mode == "skill")
        );
        assert_eq!(fixture.tools.load(Ordering::SeqCst), count_before + 1);
        queue::finish(&pool, claim, RunStatus::Succeeded, None)
            .await
            .unwrap();
    }

    for (mode, expected) in [
        ("interrupted", "repair was interrupted"),
        ("lost", "reconcile before retrying"),
    ] {
        let mut definition = workflow(&base, mode);
        if mode == "lost" {
            definition.nodes[1].config["tools"][0]["url"] = json!(format!("{base}/lost"));
        }
        let run = start(&pool, definition, input.clone()).await;
        let id = run.id;
        let resumed = interrupt(&pool, &registry, run, &resolver, &fixture).await;
        assert_eq!(
            crate::executor::run(&pool, &registry, LIMITS, resumed, &resolver)
                .await
                .unwrap(),
            Outcome::Succeeded
        );
        let errors = queue::port_items(&pool, DEFAULT_TENANT_ID, id, "agent", "error")
            .await
            .unwrap();
        assert!(errors[0]["error"].as_str().unwrap().contains(expected));
    }
    assert_eq!(fixture.calls.lock().unwrap()["interrupted"], 3);
    assert_eq!(fixture.calls.lock().unwrap()["lost"], 1);
    assert_eq!(fixture.tools.load(Ordering::SeqCst), cases.len() + 2);
    provider.abort();
}

async fn interrupt(
    pool: &PgPool,
    registry: &Registry,
    run: queue::ClaimedRun,
    resolver: &TestAiCredential,
    fixture: &Fixture,
) -> queue::ClaimedRun {
    let id = run.id;
    let mut worker = Box::pin(crate::executor::run(pool, registry, LIMITS, run, resolver));
    tokio::select! {
        outcome = &mut worker => panic!("run returned before interruption: {outcome:?}"),
        result = tokio::time::timeout(std::time::Duration::from_secs(10), fixture.repairing.notified()) => result.unwrap(),
    }
    drop(worker);
    sqlx::query(
        "UPDATE runs SET heartbeat_at = now() - interval '100 sec' WHERE tenant_id=$1 AND id=$2",
    )
    .bind(DEFAULT_TENANT_ID)
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(queue::requeue_stale(pool, 60, 10).await.unwrap(), 1);
    let resumed = queue::claim_next(pool, "replacement-worker")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(resumed.id, id);
    resumed
}
