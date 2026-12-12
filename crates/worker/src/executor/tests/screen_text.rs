use std::sync::{Arc, Mutex};

use axum::{Json, Router, routing::post};
use tokio::net::TcpListener;

use super::*;

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn screens_text_before_model_calls_and_keeps_failures_private(pool: PgPool) {
    let prompts = Arc::new(Mutex::new(Vec::new()));
    let api = Router::new().route(
        "/v1/chat/completions",
        post({
            let prompts = prompts.clone();
            move |Json(body): Json<Value>| {
                let prompts = prompts.clone();
                async move {
                    let messages = body["messages"].as_array().unwrap();
                    prompts
                        .lock()
                        .unwrap()
                        .push(messages.last().unwrap()["content"].clone());
                    Json(json!({"choices":[{"message":{"content":"checked"}}]}))
                }
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let resolver = TestAiCredential(format!("http://{}/v1", listener.local_addr().unwrap()));
    let provider = tokio::spawn(async move { axum::serve(listener, api).await.unwrap() });
    let registry = Registry::with_builtins(&BuiltinOptions::default());
    let mut screening = node(
        "screen",
        "core.screenText",
        json!({
            "rules":[
                {"id":"ticket", "field":"message.text", "action":"redact", "pattern":"case-[0-9]+"},
                {"id":"overlap", "field":"message.text", "action":"redact", "pattern":"[0-9]+!"},
                {"id":"deny", "field":"message.text", "action":"block", "pattern":"case-999"},
                {"id":"length", "field":"message.text", "action":"maxLength", "maxChars":100}
            ]
        }),
    );
    screening.settings.on_error = OnError::ErrorOutput;
    let definition = FlowDefinition {
        nodes: vec![
            node("start", "trigger.start", Value::Null),
            screening,
            node(
                "chat",
                "ai.chat",
                json!({
                    "model":"mock", "credential":Uuid::new_v4(), "prompt":"{{ $json.item.message.text }}"
                }),
            ),
        ],
        edges: vec![
            Edge::new("start", "screen"),
            Edge::new("screen", "chat").ports("pass", "main"),
            Edge::new("screen", "chat").ports("redacted", "main"),
        ],
    };
    let run = start(
        &pool,
        definition.clone(),
        json!([
            {"message":{"text":"Hello 👋"}},
            {"message":{"text":"case-123! then case-456"}},
            {"message":{"text":"case-999 private blocked text"},"copy":"also private"},
            {"message":{"text":"daily note ".repeat(20)}},
            {"message":{"text": "oversized text ".repeat(2000)}},
            {"message":{"text":{"private":"not a string"}}}
        ]),
    )
    .await;
    let claim = run.claim();
    assert_eq!(
        super::super::run(&pool, &registry, LIMITS, run, &resolver)
            .await
            .unwrap(),
        Outcome::Succeeded
    );
    let port = async |name| {
        queue::port_items(&pool, DEFAULT_TENANT_ID, claim.id, "screen", name)
            .await
            .unwrap()
    };
    assert_eq!(
        port("pass").await,
        [json!({"item":{"message":{"text":"Hello 👋"}}, "ruleIds":[]})]
    );
    assert_eq!(
        port("redacted").await,
        [json!({
            "item":{"message":{"text":"[REDACTED] then [REDACTED]"}},
            "ruleIds":["ticket","overlap"]
        })]
    );
    assert_eq!(
        port("blocked").await,
        [json!({"ruleIds":["deny"]}), json!({"ruleIds":["length"]})]
    );
    let errors = port("error").await;
    assert_eq!(errors.len(), 2);
    assert!(errors.iter().all(|error| error["item"].is_null()));
    let string = serde_json::to_string(&errors).unwrap();
    assert!(
        string.contains("text exceeds") && string.contains("expected a string"),
        "{string}"
    );
    for private in ["case-999", "oversized text", "not a string"] {
        assert!(!string.contains(private), "{string}");
    }
    let mut captured = prompts.lock().unwrap().clone();
    captured.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
    assert_eq!(
        captured,
        [json!("Hello 👋"), json!("[REDACTED] then [REDACTED]")]
    );
    queue::finish(&pool, claim, RunStatus::Succeeded, None)
        .await
        .unwrap();

    let mut definition = definition;
    definition.nodes[1].config["rules"][0]["pattern"] = json!("(broken rule content");
    let run = start(
        &pool,
        definition,
        json!({"message":{"text":"private invalid-rule input"}}),
    )
    .await;
    let outcome = super::super::run(&pool, &registry, LIMITS, run, &resolver)
        .await
        .unwrap();
    assert!(matches!(outcome, Outcome::Failed(error)
        if error.contains("invalid or too complex regular expression")
            && !error.contains("broken rule content") && !error.contains("private invalid-rule input")));
    assert_eq!(prompts.lock().unwrap().len(), 2);
    provider.abort();
}
