use super::*;
use axum::{
    Router,
    body::Bytes,
    http::{HeaderMap, StatusCode, Uri},
    response::IntoResponse,
};
use std::{collections::BTreeMap, sync::Mutex};
use wormation_credentials::SecretFields;

#[tokio::test]
async fn rest_contracts() {
    let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", tcp.local_addr().unwrap());
    let auth = Resolved {
        kind: "httpHeader".into(),
        public: BTreeMap::from([
            ("origin".into(), origin.clone()),
            ("header".into(), "Authorization".into()),
        ]),
        secrets: SecretFields::from_strings(BTreeMap::from([(
            "value".into(),
            "Bot fixture".into(),
        )])),
    };
    let log = Arc::new(Mutex::new(Vec::new()));
    let capture = log.clone();
    let router = Router::new().fallback(move |method: Method, uri: Uri, h: HeaderMap, b: Bytes| {
        let capture = capture.clone();
        async move {
            assert_eq!(h["authorization"], "Bot fixture");
            let path = uri
                .to_string()
                .strip_prefix("/api/v10/")
                .unwrap()
                .to_owned();
            let body: Value = if b.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&b).unwrap()
            };
            capture.lock().unwrap().push((
                method.clone(),
                path.clone(),
                body,
                h.get("x-audit-log-reason")
                    .map(|v| v.to_str().unwrap().to_owned()),
            ));
            let reply = match path.as_str() {
                "channels/403" | "channels/404" | "channels/429" => {
                    return (
                        StatusCode::from_u16(path[9..].parse().unwrap()).unwrap(),
                        axum::Json(json!({"code":99,"retry_after":2,"message":"secret"})),
                    )
                        .into_response();
                }
                "channels/999" => return "x".repeat(2 * 1024 * 1024 + 1).into_response(),
                "channels/998" => json!({"id":12}),
                "guilds/1/channels" if method == Method::GET => json!([]),
                "guilds/1/members?limit=1&after=3" => json!([{"user":{"id":"4"}}]),
                "channels/2/messages?limit=2&before=8" => json!([
                    {"id":"7","channel_id":"2","content":"hello"},
                    {"id":"6","channel_id":"2","content":""}
                ]),
                "channels/2/messages?limit=25" => json!([]),
                "guilds/1/members/4" if method == Method::PATCH => json!({"user":{"id":"4"}}),
                "channels/2/messages/3" if method == Method::GET => {
                    json!({"id":"3","channel_id":"2","content":""})
                }
                "channels/2/messages" => {
                    json!({"id":"999999999999999999","channel_id":"2","content":"test"})
                }
                "channels/10/messages" => json!({"id":"3"}),
                "channels/11/messages" => json!({"id":"3","channel_id":"11"}),
                "channels/12/messages/3" => json!({"id":"3","channel_id":"12","content":42}),
                "channels/13/messages/3" => json!({"id":"3","channel_id":"2","content":""}),
                "channels/14/messages?limit=25" => json!([
                    {"id":"4","channel_id":"14","content":""},
                    {"id":"3","channel_id":"14","content":null}
                ]),
                "channels/15/messages?limit=25" => {
                    json!([{"id":"3","channel_id":"2","content":"hello"}])
                }
                "channels/16/messages/3" => json!({"id":"3","content":""}),
                "channels/2" | "guilds/1/channels" => json!({"id":"2"}),
                _ => return StatusCode::NO_CONTENT.into_response(),
            };
            axum::Json(reply).into_response()
        }
    });
    let task = tokio::spawn(async move { axum::serve(tcp, router).await.unwrap() });
    let node = Discord {
        client: Client::new(&HttpOptions::default()),
        application: None,
        pool: PgPool::connect_lazy("postgres://localhost/unused").unwrap(),
    };
    for (resource, op, verb, path, expected) in [
        (
            "channel",
            "create",
            "POST",
            "guilds/1/channels",
            json!({"name":"test","type":0}),
        ),
        ("channel", "delete", "DELETE", "channels/2", Value::Null),
        ("channel", "get", "GET", "channels/2", Value::Null),
        ("channel", "list", "GET", "guilds/1/channels", Value::Null),
        (
            "channel",
            "update",
            "PATCH",
            "channels/2",
            json!({"name":"test","topic":"","parent_id":null}),
        ),
        (
            "message",
            "get",
            "GET",
            "channels/2/messages/3",
            Value::Null,
        ),
        (
            "message",
            "delete",
            "DELETE",
            "channels/2/messages/3",
            Value::Null,
        ),
        (
            "message",
            "react",
            "PUT",
            "channels/2/messages/3/reactions/%F0%9F%91%8D/@me",
            Value::Null,
        ),
        (
            "message",
            "react",
            "PUT",
            "channels/2/messages/3/reactions/test%3A4/@me",
            Value::Null,
        ),
        (
            "message",
            "list",
            "GET",
            "channels/2/messages?limit=2&before=8",
            Value::Null,
        ),
        (
            "message",
            "send",
            "POST",
            "channels/2/messages",
            json!({"content":"test","allowed_mentions":{"parse":[],"replied_user":false},"message_reference":{"message_id":"3"}}),
        ),
        (
            "member",
            "list",
            "GET",
            "guilds/1/members?limit=1&after=3",
            Value::Null,
        ),
        (
            "member",
            "kick",
            "DELETE",
            "guilds/1/members/4",
            Value::Null,
        ),
        (
            "member",
            "ban",
            "PUT",
            "guilds/1/bans/4",
            json!({"delete_message_seconds":0}),
        ),
        ("member", "unban", "DELETE", "guilds/1/bans/4", Value::Null),
        (
            "member",
            "timeout",
            "PATCH",
            "guilds/1/members/4",
            json!({"communication_disabled_until":null}),
        ),
        (
            "member",
            "addRole",
            "PUT",
            "guilds/1/members/4/roles/5",
            Value::Null,
        ),
        (
            "member",
            "removeRole",
            "DELETE",
            "guilds/1/members/4/roles/5",
            Value::Null,
        ),
    ] {
        let cfg = json!({"baseUrl":origin,"resource":resource,"operation":op,"memberOperation":op,"channelOperation":op,"serverId":"1","channelId":"2","messageId":"3","userId":"4","roleId":"5","name":"test","topic":"","detach":true,"clearTopic":true,"emoji":if path.contains("test"){"test:4"}else{"👍"},"replyId":"3","content":"test","timeoutMode":"clear","reason":"a b","before":"8","after":"3","limit":if resource=="member"{1}else{2}});
        let request = build(&cfg, Some(&Scope::bare("", &Value::Null))).unwrap();
        let row = node.dispatch(&request, &auth).await.unwrap();
        let (method, actual, data, audit) = log.lock().unwrap().pop().unwrap();
        assert_eq!(method, verb);
        assert_eq!(actual, path);
        assert_eq!(expected, data);
        if resource == "member" && op != "list" {
            assert_eq!(audit.as_deref(), Some("a%20b"))
        }
        match (resource, op) {
            ("message", "list") => assert_eq!(row["nextBefore"], "6"),
            ("member", "list") => assert_eq!(row["nextAfter"], "4"),
            ("channel", "list") => assert_eq!(row["channels"], json!([])),
            ("message", "send") => assert_eq!(row["id"], "999999999999999999"),
            ("message", "get") => assert_eq!(row["content"], ""),
            ("message", "delete" | "react")
            | ("member", "kick" | "ban" | "unban" | "addRole" | "removeRole") => {
                assert_eq!(row["ok"], true)
            }
            _ => assert!(row.is_object()),
        }
    }
    let list = build(
        &json!({"baseUrl":origin,"operation":"list","channelId":"2"}),
        None,
    )
    .unwrap();
    assert_eq!(
        node.dispatch(&list, &auth).await.unwrap(),
        json!({"messages":[],"nextBefore":null})
    );
    for (op, channel) in [
        ("send", "10"),
        ("wait", "11"),
        ("get", "12"),
        ("get", "13"),
        ("list", "14"),
        ("list", "15"),
        ("get", "16"),
    ] {
        let req = build(
            &json!({"baseUrl":origin,"operation":op,"channelId":channel,
            "messageId":"3","responderId":"4","content":"test"}),
            None,
        )
        .unwrap();
        assert_eq!(
            node.dispatch(&req, &auth).await,
            Err(INVALID.into()),
            "{op} channel {channel}"
        );
    }
    for id in ["403", "404", "429", "998", "999"] {
        let req = build(
            &json!({"resource":"channel","channelId":id,"baseUrl":origin}),
            None,
        )
        .unwrap();
        let error = node.dispatch(&req, &auth).await.unwrap_err();
        assert!(!error.contains("secret"));
        if id.starts_with('4') {
            assert!(error.contains(id) && error.contains("99"))
        }
        if id == "429" {
            assert!(error.contains("retry after 2"))
        }
    }
    let other = build(
        &json!({"resource":"channel","channelId":"2","baseUrl":"http://127.0.0.1:1"}),
        None,
    )
    .unwrap();
    assert!(
        node.dispatch(&other, &auth)
            .await
            .unwrap_err()
            .contains("exact origin")
    );
    task.abort();
}

#[test]
fn reaction_expressions_validate_each_item_before_dispatch() {
    let mut cfg = json!({
        "operation":"react", "channelId":"2", "messageId":"3", "emoji":"{{ $json.emoji }}"
    });
    build(&cfg, None).expect("a reaction expression must pass configuration validation");
    let items = [
        json!({"emoji":"👍"}),
        json!({"emoji":"wave_2:999999999999999999"}),
        json!({"emoji":"1"}),
        json!({"emoji":"wave:0"}),
        json!({"emoji":"👍/other"}),
        json!({"emoji":""}),
        json!({"emoji":42}),
        json!({"emoji":"👍".repeat(41)}),
    ];
    let scope = Scope::bare("", &Value::Null);
    for (index, item) in items.iter().enumerate() {
        let result = build(&cfg, Some(&scope.item(item, &items, index)));
        let segment = match index {
            0 => "%F0%9F%91%8D",
            1 => "wave_2%3A999999999999999999",
            _ => {
                assert!(result.is_err(), "accepted invalid reaction: {item}");
                continue;
            }
        };
        let request = result.unwrap();
        assert_eq!(request.method, Method::PUT);
        assert_eq!(
            request.url.path(),
            format!("/api/v10/channels/2/messages/3/reactions/{segment}/@me")
        );
    }
    cfg["emoji"] = json!("1");
    assert!(
        build(&cfg, None).is_err(),
        "invalid literal must fail on save"
    );
}

#[test]
fn reactions_require_one_unicode_emoji_sequence() {
    let mut cfg = json!({
        "operation":"react", "channelId":"2", "messageId":"3"
    });
    let scope = Scope::bare("", &Value::Null);
    for (emoji, valid) in [
        ("é", false),
        ("中文", false),
        ("👍👍", false),
        ("👍é", false),
        ("👩\u{200d}", false),
        ("🏽", false),
        ("🇩", false),
        ("👩🏽‍💻", true),
        ("👨‍👩‍👧‍👦", true),
        ("🇩🇪", true),
        ("1️⃣", true),
        ("❤️", true),
    ] {
        cfg["emoji"] = json!(emoji);
        let literal = build(&cfg, None);
        assert_eq!(literal.is_ok(), valid, "literal {emoji:?}");

        cfg["emoji"] = json!("{{ $json.emoji }}");
        let item = json!({"emoji": emoji});
        let rendered = build(
            &cfg,
            Some(&scope.item(&item, std::slice::from_ref(&item), 0)),
        );
        assert_eq!(rendered.is_ok(), valid, "rendered {emoji:?}");
        if valid {
            assert_eq!(literal.unwrap().url, rendered.unwrap().url);
        }
    }
}

#[test]
fn validate_before_dispatch() {
    for cfg in [
        json!({"channelId":1,"content":"test"}),
        json!({"channelId":"0","content":"test"}),
        json!({"channelId":"1","content":"a".repeat(2001)}),
        json!({"resource":"channel","channelOperation":"update","channelId":"1"}),
        json!({"resource":"member","memberOperation":"ban","serverId":"1","userId":"2","deleteSeconds":604801}),
        json!({"resource":"member","memberOperation":"timeout","serverId":"1","userId":"2","seconds":0}),
    ] {
        assert!(build(&cfg, None).is_err())
    }
    let cfg = json!({"channelId":"{{ $json.id }}","content":"test"});
    let item = json!({"id":"../other"});
    assert!(build(&cfg, Some(&Scope::bare("", &item).item(&item, &[], 0))).is_err());
}
