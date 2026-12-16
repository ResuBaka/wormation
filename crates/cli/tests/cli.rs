use std::{
    process::{Command, Output},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    extract::Request,
    response::Response,
};
use prost::Message;
use serde_json::{Value, json};
use tonic_health::pb::{HealthCheckRequest, HealthCheckResponse};
use wormation_api_proto as pb;

const TOKEN: &str = "test_bearer_only";
const TENANT: &str = "00000000-0000-0000-0000-000000000001";
const RUN: &str = "00000000-0000-0000-0000-000000000002";

fn frame(body: &mut Vec<u8>, flags: u8, data: &[u8]) {
    body.push(flags);
    body.extend_from_slice(&(data.len() as u32).to_be_bytes());
    body.extend_from_slice(data);
}

fn rpc(message: impl Message) -> Response {
    let mut body = Vec::new();
    frame(&mut body, 0, &message.encode_to_vec());
    frame(&mut body, 0x80, b"grpc-status: 0\r\n");
    Response::builder()
        .header("content-type", "application/grpc-web+proto")
        .body(Body::from(body))
        .unwrap()
}

fn decoded<M: Message + Default>(body: &Bytes) -> M {
    assert_eq!(body[0], 0);
    let len = u32::from_be_bytes(body[1..5].try_into().unwrap()) as usize;
    M::decode(&body[5..5 + len]).unwrap()
}

async fn server() -> String {
    let app = Router::new().fallback(|req: Request| async move {
        let (parts, input) = req.into_parts();
        let path = parts.uri.path();
        let auth = parts.headers.get("authorization");
        if matches!(
            path,
            "/healthz" | "/readyz" | "/grpc.health.v1.Health/Check"
        ) {
            assert!(auth.is_none());
        } else {
            assert_eq!(auth.unwrap().to_str().unwrap(), format!("Bearer {TOKEN}"));
        }
        let input = to_bytes(input, 4096).await.unwrap();
        if !matches!(path, "/healthz" | "/readyz") {
            assert_eq!(parts.version, http::Version::HTTP_11);
            assert_eq!(parts.headers["x-wormation-client"], "wormationctl");
            assert_eq!(
                parts.headers.get("content-type").unwrap(),
                "application/grpc-web"
            );
        }
        match path {
            "/healthz" => Response::builder()
                .header("content-type", "text/plain")
                .body(Body::from("ok"))
                .unwrap(),
            "/readyz" => Response::builder().status(503).body(Body::empty()).unwrap(),
            "/grpc.health.v1.Health/Check" => {
                assert_eq!(
                    decoded::<HealthCheckRequest>(&input).service,
                    "wormation.v1.FlowService"
                );
                rpc(HealthCheckResponse { status: 1 })
            }
            "/wormation.v1.AuthService/GetCurrentUser" => rpc(pb::GetCurrentUserResponse {
                user: Some(pb::User {
                    tenant_id: TENANT.into(),
                    display_name: format!("service\n\u{9b}{TOKEN}"),
                    ..Default::default()
                }),
            }),
            "/wormation.v1.RunService/ListExecutions" => {
                let request = decoded::<pb::ListExecutionsRequest>(&input);
                assert_eq!(request.status, "failed");
                assert_eq!(request.limit, 1);
                rpc(pb::ListExecutionsResponse {
                    from: "2026-12-12T00:00:00Z".into(),
                    to: "2026-12-13T00:00:00Z".into(),
                    next_cursor: if request.cursor.is_empty() {
                        "continuation".into()
                    } else {
                        String::new()
                    },
                    executions: if request.cursor.is_empty() {
                        vec![pb::Execution {
                            id: RUN.into(),
                            status: "failed".into(),
                            ..Default::default()
                        }]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                })
            }
            "/wormation.v1.RunService/GetRun" => rpc(pb::GetRunResponse {
                state: Some(pb::RunState {
                    run: Some(pb::Run {
                        id: RUN.into(),
                        status: "failed".into(),
                        error: format!("private error: {TOKEN}"),
                        ..Default::default()
                    }),
                    nodes: vec![pb::NodeRunState {
                        node_id: "step".into(),
                        status: "failed".into(),
                        error: "private step error".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
                definition: Some(pb::Flow {
                    nodes: vec![pb::FlowNode {
                        id: "step".into(),
                        name: "Step".into(),
                        config_json: "private config".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            }),
            _ => panic!("unexpected RPC request {path}"),
        }
    });
    serve(app).await
}

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    origin
}

async fn cli(origin: &str, args: &[&str]) -> Output {
    let origin = origin.to_owned();
    let args: Vec<_> = args.iter().map(|arg| (*arg).to_owned()).collect();
    tokio::task::spawn_blocking(move || {
        Command::new(env!("CARGO_BIN_EXE_wormationctl"))
            .env("WORMATION_URL", origin)
            .env("WORMATION_API_TOKEN", TOKEN)
            .args(args)
            .output()
            .unwrap()
    })
    .await
    .unwrap()
}

fn json_result(output: Output, exit: i32) -> Value {
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    serde_json::from_slice(&output.stdout).unwrap()
}

#[tokio::test]
async fn probes_do_not_send_auth_and_report_independent_outcomes() {
    let origin = server().await;
    let basic = json_result(
        cli(&origin, &["system", "doctor", "--output", "json"]).await,
        0,
    );
    assert_eq!(basic["grpc_web"]["status"], "passed");
    assert_eq!(basic["liveness"]["status"], "not_checked");
    assert_eq!(basic["readiness"]["status"], "not_checked");
    let explicit = json_result(
        cli(
            &origin,
            &[
                "system",
                "doctor",
                "--probe-url",
                &origin,
                "--output",
                "json",
            ],
        )
        .await,
        1,
    );
    assert_eq!(explicit["grpc_web"]["status"], "passed");
    assert_eq!(explicit["liveness"]["status"], "passed");
    assert_eq!(explicit["readiness"]["status"], "failed");
}

#[tokio::test]
async fn token_results_keep_stable_pages_and_exclude_runtime_payloads() {
    let origin = server().await;
    let identity = cli(
        &origin,
        &["whoami", "--output", "json", "--expect-tenant", TENANT],
    )
    .await;
    let text = std::str::from_utf8(&identity.stdout).unwrap();
    assert!(text.contains("\\u009b") && !text.contains(TOKEN));
    let identity = json_result(identity, 0);
    assert_eq!(identity["tenant_id"], TENANT);
    assert!(identity["user_id"].is_null());
    let wrong = cli(&origin, &["run", "inspect", RUN, "--expect-tenant", RUN]).await;
    assert_eq!(wrong.status.code(), Some(3));
    assert!(wrong.stdout.is_empty());
    assert!(String::from_utf8_lossy(&wrong.stderr).contains("expected tenant"));

    let mut list = vec![
        "run", "list", "--status", "failed", "--limit", "1", "--output", "json",
    ];
    let first = json_result(cli(&origin, &list).await, 0);
    assert_eq!(first["executions"][0]["id"], RUN);
    list.extend(["--cursor", first["next_cursor"].as_str().unwrap()]);
    let next = json_result(cli(&origin, &list).await, 0);
    assert_eq!(next["executions"], json!([]));
    assert_eq!(next["from"], first["from"]);
    assert_eq!(next["to"], first["to"]);
    assert!(next["next_cursor"].is_null());

    let run = json_result(
        cli(&origin, &["run", "inspect", RUN, "--output", "json"]).await,
        0,
    );
    assert_eq!(run["status"], "failed");
    assert_eq!(run["failed_nodes"][0]["name"], "Step");
    assert!(run.get("definition").is_none());
    assert!(!run.to_string().contains("private"));
    let with_errors = json_result(
        cli(
            &origin,
            &["run", "inspect", RUN, "--show-errors", "--output", "json"],
        )
        .await,
        0,
    );
    assert_eq!(with_errors["error"], "private error: [redacted]");
    assert_eq!(
        with_errors["failed_nodes"][0]["error"],
        "private step error"
    );
    assert!(!with_errors.to_string().contains("private config"));
}

#[tokio::test]
async fn invalid_input_redirects_and_deadlines_use_the_documented_exit_codes() {
    let hits = Arc::new(AtomicUsize::new(0));
    let calls = hits.clone();
    let trap = serve(Router::new().fallback(move || {
        calls.fetch_add(1, Ordering::Relaxed);
        async { Response::builder().status(500).body(Body::empty()).unwrap() }
    }))
    .await;
    for opts in [
        vec!["whoami", "--url", "http://example.test"],
        vec!["whoami", "--url", "https://user:password@example.test"],
        vec!["run", "list", "--from", "2026-12-13T09:00:00Z"],
        vec![
            "user",
            "remove",
            RUN,
            "--tenant",
            TENANT,
            "--login-email",
            "admin@example.test",
        ],
    ] {
        let result = cli(&trap, &opts).await;
        assert_eq!(result.status.code(), Some(2), "{opts:?}");
        assert!(result.stdout.is_empty());
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(!error.contains("user:password") && !error.contains(TOKEN));
    }

    let redirect = serve(Router::new().fallback(move || {
        let location = format!("{trap}/wormation.v1.AuthService/GetCurrentUser");
        async move {
            Response::builder()
                .status(307)
                .header("location", location)
                .body(Body::empty())
                .unwrap()
        }
    }))
    .await;
    let result = cli(&redirect, &["whoami"]).await;
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("origin and proxy"));
    assert_eq!(hits.load(Ordering::Relaxed), 0);

    let slow = serve(Router::new().fallback(|| async {
        tokio::time::sleep(Duration::from_secs(3)).await;
        Response::new(Body::empty())
    }))
    .await;
    let result = cli(&slow, &["whoami", "--timeout", "1"]).await;
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("deadline exceeded"));
}
