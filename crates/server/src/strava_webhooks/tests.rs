use serde_json::Value;
use tokio::{net::TcpListener, task::JoinHandle};
use wormation_db::{DEFAULT_TENANT_ID, flows, versions};
use wormation_triggers::strava::REGISTRATION;

use super::*;

const CALLBACK: &str = "local-strava-callback-fixture-32-characters";
const VERIFY: &str = "local-strava-verify-fixture";

async fn replica(pool: &PgPool, subscription_id: Option<i64>) -> (String, JoinHandle<()>) {
    let apps = Apps::parse(
        &serde_json::to_vec(&json!([{
            "applicationId":111, "tenantId":DEFAULT_TENANT_ID, "subscriptionId":subscription_id,
            "callbackToken":CALLBACK, "verifyToken":VERIFY,
        }]))
        .unwrap(),
    )
    .unwrap();
    let router = router(pool.clone(), apps);
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!(
        "http://{}/strava/push/111/{CALLBACK}",
        socket.local_addr().unwrap()
    );
    let server = tokio::spawn(async move { axum::serve(socket, router).await.unwrap() });
    (base, server)
}

async fn save(pool: &PgPool, name: &str, athlete: &str, aspects: &str) -> flows::FlowRow {
    let definition = serde_json::from_value(json!({"nodes":[
        {"id":"activity","type":"trigger.stravaActivity","config":{
            "applicationId":"111","athleteId":athlete,"aspects":aspects
        }}
    ]}))
    .unwrap();
    let registrations = wormation_triggers::registrations(&definition).unwrap();
    flows::save(
        pool,
        DEFAULT_TENANT_ID,
        flows::Save {
            id: None,
            name,
            definition: &definition,
            enabled: true,
            settings: None,
            credentials: &[],
            registrations: &registrations,
        },
    )
    .await
    .unwrap()
    .unwrap()
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn one_strava_callback_routes_only_linked_athletes_and_deduplicates_between_replicas(
    pool: PgPool,
) {
    let first = save(&pool, "All activities", "222", "create,update,delete").await;
    let second = save(&pool, "Each new activity", "222", "create").await;
    let unknown = save(&pool, "Unlinked athlete", "333", "create,update,delete").await;
    strava_ingress::link(&pool, DEFAULT_TENANT_ID, 111, 222)
        .await
        .unwrap();

    let (challenge_url, setup) = replica(&pool, None).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let response = client
        .get(&challenge_url)
        .query(&[
            ("hub.mode", "subscribe"),
            ("hub.verify_token", VERIFY),
            ("hub.challenge", "challenge-fixture"),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"hub.challenge":"challenge-fixture"})
    );
    let wrong = client
        .get(&challenge_url)
        .query(&[
            ("hub.mode", "subscribe"),
            ("hub.verify_token", "wrong"),
            ("hub.challenge", "challenge-fixture"),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);
    setup.abort();

    let (a, replica_a) = replica(&pool, Some(444)).await;
    let (b, replica_b) = replica(&pool, Some(444)).await;
    let now = chrono::Utc::now().timestamp();
    let create = json!({
        "object_type":"activity","aspect_type":"create","object_id":555,
        "owner_id":222,"event_time":now,"subscription_id":444,
    });
    let wrong_path = client
        .post(a.replace(CALLBACK, "wrong-path-token"))
        .json(&create)
        .send()
        .await
        .unwrap();
    assert_eq!(wrong_path.status(), StatusCode::NOT_FOUND);
    let send = |url: &str, body: &Value| client.post(url).json(body).send();
    let mut wrong = create.clone();
    wrong["owner_id"] = json!(333);
    assert_eq!(send(&a, &wrong).await.unwrap().status(), StatusCode::OK);
    wrong["owner_id"] = json!(222);
    wrong["subscription_id"] = json!(999);
    assert_eq!(send(&a, &wrong).await.unwrap().status(), StatusCode::OK);
    let (one, two) = tokio::join!(send(&a, &create), send(&b, &create));
    assert_eq!(one.unwrap().status(), StatusCode::OK);
    assert_eq!(two.unwrap().status(), StatusCode::OK);

    let mut update = create.clone();
    update["aspect_type"] = json!("update");
    update["updates"] = json!({"title":"Coffee ride"});
    assert_eq!(send(&b, &update).await.unwrap().status(), StatusCode::OK);
    let mut deleted = create.clone();
    deleted["aspect_type"] = json!("delete");
    assert_eq!(send(&a, &deleted).await.unwrap().status(), StatusCode::OK);
    versions::set_active(&pool, &first, None, false, &[])
        .await
        .unwrap()
        .unwrap();
    let mut later = create.clone();
    later["object_id"] = json!(556);
    assert_eq!(send(&a, &later).await.unwrap().status(), StatusCode::OK);

    let revoked = json!({
        "object_type":"athlete","aspect_type":"update","object_id":222,
        "owner_id":222,"event_time":now,"subscription_id":444,"updates":{"authorized":"false"},
    });
    assert_eq!(send(&a, &revoked).await.unwrap().status(), StatusCode::OK);
    later["object_id"] = json!(557);
    assert_eq!(send(&b, &later).await.unwrap().status(), StatusCode::OK);

    let rows: Vec<(Uuid, String, sqlx::types::Json<Value>)> = sqlx::query_as(
        "SELECT flow_id, trigger_node, input FROM runs WHERE tenant_id = $1 AND trigger = $2",
    )
    .bind(DEFAULT_TENANT_ID)
    .bind(REGISTRATION)
    .fetch_all(&pool)
    .await
    .unwrap();
    let aspects_for = |flow| {
        let mut aspects: Vec<_> = rows
            .iter()
            .filter(|(id, _, _)| *id == flow)
            .map(|(_, node, input)| {
                assert_eq!(node, "activity");
                assert_eq!(input["verified"], false);
                wormation_triggers::sample::validate_example(
                    wormation_triggers::strava::KIND,
                    &serde_json::Value::Null,
                    input,
                )
                .unwrap();
                assert_eq!(input["event"]["owner_id"], 222);
                (
                    input["event"]["aspect_type"].as_str().unwrap(),
                    input["event"]["object_id"].as_i64().unwrap(),
                )
            })
            .collect();
        aspects.sort_unstable();
        aspects
    };
    assert_eq!(
        aspects_for(first.id),
        [("create", 555), ("delete", 555), ("update", 555)]
    );
    assert_eq!(aspects_for(second.id), [("create", 555), ("create", 556)]);
    assert!(aspects_for(unknown.id).is_empty());
    replica_a.abort();
    replica_b.abort();
}
