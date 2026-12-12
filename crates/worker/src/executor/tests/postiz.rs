use std::sync::atomic::{AtomicUsize, Ordering};

use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use wormation_credentials::{ResolveError, Resolved, SecretFields};
use wormation_db::{approvals, users};

use super::*;

const TOKEN: &str = "postiz-fixture-token";

struct TestCredential(String);

#[async_trait::async_trait]
impl CredentialResolver for TestCredential {
    async fn resolve(&self, _: Uuid) -> Result<Resolved, ResolveError> {
        Ok(Resolved {
            kind: "httpHeader".into(),
            public: [
                ("origin".into(), self.0.clone()),
                ("header".into(), "Authorization".into()),
            ]
            .into(),
            secrets: SecretFields::from_strings([("value".into(), TOKEN.into())].into()),
        })
    }
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn postiz_schedules_only_after_approval_and_never_retries_an_ambiguous_write(pool: PgPool) {
    use approvals::{Decision, DecisionResult};
    let attempts = Arc::new(AtomicUsize::new(0));
    let accounts = get(|headers: HeaderMap| async move {
        assert_eq!(headers["authorization"], TOKEN);
        Json(json!([
            {"id":"channel-a","identifier":"mastodon","disabled":false},
            {"id":"stopped","identifier":"mastodon","disabled":true},
            {"id":"uncertain","identifier":"threads","disabled":false}
        ]))
    });
    let posts = post({
        let attempts = attempts.clone();
        move |headers: HeaderMap, Json(body): Json<Value>| {
            let attempts = attempts.clone();
            async move {
                attempts.fetch_add(1, Ordering::SeqCst);
                assert_eq!(headers["authorization"], TOKEN);
                assert_eq!(body["type"], "schedule");
                assert_eq!(body["date"], "2099-12-13T10:00:00.000Z");
                assert_eq!(body["posts"][0]["value"][0]["content"], "Reviewed post");
                let id = body["posts"][0]["integration"]["id"].as_str().unwrap();
                if id == "uncertain" {
                    return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                }
                assert_eq!(id, "channel-a");
                assert_eq!(body["posts"][0]["settings"]["__type"], "mastodon");
                Json(json!([{"postId":"post-example","integration":id}])).into_response()
            }
        }
    });
    let (address, fixture) = listen_fixture(
        Router::new()
            .route("/api/public/v1/integrations", accounts)
            .route("/api/public/v1/posts", posts),
    )
    .await;
    let base = format!("http://{address}");
    let credential = TestCredential(base.clone());
    let tenant = DEFAULT_TENANT_ID;
    let reviewer = users::create(&pool, tenant, "postiz@example.test", "Reviewer", "fixture")
        .await
        .unwrap()
        .id;
    let mut registry = Registry::with_builtins(&BuiltinOptions::default());
    wormation_integrations::register(
        &mut registry,
        pool.clone(),
        Default::default(),
        &Default::default(),
    );
    assert!(
        !registry
            .get("integration.postiz")
            .unwrap()
            .allows_automatic_retry()
    );

    for (account, decision, writes, failure) in [
        ("channel-a", Decision::Approve, 1, None),
        ("channel-a", Decision::Reject, 0, None),
        (
            "stopped",
            Decision::Approve,
            0,
            Some("account is disconnected"),
        ),
        (
            "uncertain",
            Decision::Approve,
            1,
            Some("check the Postiz calendar"),
        ),
    ] {
        let schedule = node(
            "schedule",
            "integration.postiz",
            json!({
                "baseUrl":format!("{base}/api/public/v1"), "credential":Uuid::nil(),
                "accountId":account, "settings":{"__type":"should-not-override-provider"},
            }),
        );
        let definition = FlowDefinition {
            nodes: vec![
                node("start", "trigger.start", Value::Null),
                node(
                    "approval",
                    wormation_engine::APPROVAL_KIND,
                    json!({
                        "approverEmail":"postiz@example.test","prompt":"Schedule this post?","timeoutSeconds":60
                    }),
                ),
                schedule,
            ],
            edges: vec![
                Edge::new("start", "approval"),
                Edge::new("approval", "schedule").ports("approved", MAIN),
            ],
        };
        let run = start(
            &pool,
            definition,
            json!({"text":"Reviewed post","scheduledAt":"2099-12-13T12:00:00+02:00"}),
        )
        .await;
        let run_id = run.id;
        let before = attempts.load(Ordering::SeqCst);
        assert_eq!(
            super::super::run(&pool, &registry, LIMITS, run, &credential)
                .await
                .unwrap(),
            Outcome::Suspended
        );
        assert_eq!(attempts.load(Ordering::SeqCst), before);
        let review = approvals::list(&pool, tenant, reviewer, Some(run_id), 0)
            .await
            .unwrap()
            .remove(0);
        assert_eq!(
            approvals::decide(&pool, tenant, reviewer, review.id, decision)
                .await
                .unwrap(),
            DecisionResult::Recorded
        );
        let run = queue::claim_next(&pool, "postiz-review")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(run.id, run_id);
        let claim = run.claim();
        let outcome = super::super::run(&pool, &registry, LIMITS, run, &credential)
            .await
            .unwrap();
        let status = if let Some(reason) = failure {
            let Outcome::Failed(error) = outcome else {
                panic!("expected failed schedule, got {outcome:?}")
            };
            assert!(error.contains(reason), "{error}");
            assert!(!error.contains(TOKEN));
            RunStatus::Failed
        } else {
            assert_eq!(outcome, Outcome::Succeeded);
            if writes == 1 {
                let output = queue::port_items(&pool, tenant, run_id, "schedule", MAIN)
                    .await
                    .unwrap();
                assert_eq!(
                    output,
                    [
                        json!({"postId":"post-example","integrationId":"channel-a","status":"scheduled","scheduledAt":"2099-12-13T10:00:00.000Z"})
                    ]
                );
            }
            RunStatus::Succeeded
        };
        queue::finish(&pool, claim, status, failure).await.unwrap();
        assert_eq!(attempts.load(Ordering::SeqCst) - before, writes);
    }
    fixture.abort();
}
