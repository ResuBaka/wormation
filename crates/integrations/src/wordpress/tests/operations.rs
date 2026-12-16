use super::*;
use axum::{
    extract::State,
    http::{Method, Uri},
    routing::any,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use std::{io, net::SocketAddr, sync::Mutex};

struct Tls(TcpListener, tokio_rustls::TlsAcceptor);
impl axum::serve::Listener for Tls {
    type Io = tokio_rustls::server::TlsStream<tokio::net::TcpStream>;
    type Addr = SocketAddr;
    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (stream, addr) = self.0.accept().await.unwrap();
            if let Ok(stream) = self.1.accept(stream).await {
                return (stream, addr);
            }
        }
    }
    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.0.local_addr()
    }
}

type Requests = Arc<Mutex<Vec<(Method, String, Value)>>>;

async fn fixture(
    State(log): State<Requests>,
    method: Method,
    uri: Uri,
    Query(q): Query<BTreeMap<String, String>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> axum::response::Response {
    let path = uri.path().strip_prefix("/wp-json/wp/v2/").unwrap();
    let (resource, id) = path
        .split_once('/')
        .map_or((path, None), |(r, i)| (r, Some(i.parse::<u64>().unwrap())));
    let data: Value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap()
    };
    log.lock()
        .unwrap()
        .push((method.clone(), path.into(), data.clone()));
    let write = method == Method::POST;
    if write {
        assert_eq!(headers["authorization"], format!("Bearer {TOKEN}"));
    }
    let fields = match resource {
        "categories" | "tags" => "id,name,slug",
        "users" => "id,name,slug,link",
        _ if write => "id,link,status,slug",
        _ => "id,link,title,content",
    };
    assert_eq!(q["_fields"], fields);
    if let Some(code @ (400 | 401 | 403 | 404 | 429 | 500)) = id {
        return (
            StatusCode::from_u16(code as u16).unwrap(),
            Json(json!({"message":TOKEN})),
        )
            .into_response();
    }
    if id == Some(307) {
        return Redirect::temporary("/elsewhere").into_response();
    }
    if id == Some(999) {
        return Json(json!({"id":123})).into_response();
    }
    if id == Some(998) {
        tokio::time::sleep(std::time::Duration::from_secs(31)).await;
    }
    if data["username"] == "duplicate" {
        return (StatusCode::BAD_REQUEST, Json(data)).into_response();
    }
    let record = |id: u64| match resource {
        "categories" | "tags" => json!({"id":id,"name":"<b>News</b>","slug":"news","extra":true}),
        "users" => {
            json!({"id":id,"name":"<b>Ada</b>","slug":"ada","link":"https://example.test/ada","email":"private","password":data["password"],"roles":["administrator"]})
        }
        _ if write => {
            json!({"id":id,"link":"https://example.test/","slug":"","status":if data["status"]=="publish"{"publish"}else{"pending"},"body":data})
        }
        _ => post(id),
    };
    if write || id.is_some() {
        return Json(record(id.unwrap_or(7))).into_response();
    }
    let page = q["page"].parse::<u64>().unwrap();
    let size = q["per_page"].parse::<usize>().unwrap();
    let search = q.get("search").map(String::as_str).unwrap_or_default();
    let mut list = vec![record(page)];
    let total = match search {
        "empty" => {
            list.clear();
            "0"
        }
        "missing" => return Json(list).into_response(),
        "invalid" => "none",
        "fail" if page == 2 => return StatusCode::FORBIDDEN.into_response(),
        "too many" => {
            list.push(record(2));
            "1"
        }
        "pages" => "101",
        "records" => {
            list = vec![record(page); size];
            "41"
        }
        "bytes" => {
            list[0]["link"] = json!(format!("https://example.test/{}", "a".repeat(1_100_000)));
            "3"
        }
        "oversized" => return Json(json!({"data":"a".repeat(MAX_REPLY_BYTES)})).into_response(),
        "users" if !headers.contains_key("authorization") => {
            list.clear();
            "0"
        }
        "users" => {
            list = vec![record(7)];
            "1"
        }
        "a & b" | "fail" | "" => "3",
        _ => panic!("invalid search"),
    };
    ([("x-wp-totalpages", total)], Json(list)).into_response()
}

#[tokio::test]
async fn registered_operations_over_https() {
    // Ephemeral certificate, trusted only by the fixture client.
    let generated = std::process::Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-subj",
            "/CN=localhost",
            "-addext",
            "subjectAltName=IP:127.0.0.1",
            "-addext",
            "basicConstraints=CA:FALSE",
            "-keyout",
            "-",
            "-out",
            "-",
        ])
        .output()
        .unwrap();
    assert!(generated.status.success());
    let cert = CertificateDer::from_pem_slice(&generated.stdout).unwrap();
    let key = PrivateKeyDer::from_pem_slice(&generated.stdout).unwrap();
    let mut client = Client::new(&HttpOptions::default());
    client.http = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .tls_certs_only([reqwest::Certificate::from_der(&cert).unwrap()])
        .build()
        .unwrap();
    let server = rustls::ServerConfig::builder_with_provider(
        rustls::crypto::aws_lc_rs::default_provider().into(),
    )
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![cert], key)
    .unwrap();
    let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("https://{}", tcp.local_addr().unwrap());
    let log = Requests::default();
    let router = Router::new().fallback(any(fixture)).with_state(log.clone());
    let listener = Tls(tcp, tokio_rustls::TlsAcceptor::from(Arc::new(server)));
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let mut registry = Registry::with_builtins(&BuiltinOptions::default());
    registry.register(Arc::new(WordPress(client)));
    let node = registry.get(KIND).unwrap();
    let credential = TestCredential(origin.clone());
    let call = async |mut cfg: Value| {
        cfg["siteOrigin"] = json!(origin);
        if cfg.get("credential").is_none() {
            cfg["credential"] = json!(Uuid::nil())
        }
        let input = json!({"postId":7,"search":"a & b","id":7,"role":"administrator","operation":"delete","status":"publish","credential":Uuid::new_v4(),"siteOrigin":"https://other.invalid"});
        let result = node
            .execute(context(
                &cfg,
                &input,
                PortItems::from([(MAIN.into(), vec![input.clone()])]),
                &credential,
            ))
            .await?;
        let NodeResult::Output(mut out) = result else {
            panic!("expected output")
        };
        Ok::<Value, NodeError>(out.remove(MAIN).unwrap().remove(0))
    };
    let legacy: Value = serde_json::from_str(include_str!(
        "../../../../../examples/node-smoke-tests/28-wordpress-posts.json"
    ))
    .unwrap();
    let nodes = &legacy["flows"][0]["definition"]["nodes"];
    assert_eq!(
        call(nodes[2]["config"].clone()).await.unwrap()["nextPage"],
        2
    );
    assert_eq!(call(nodes[3]["config"].clone()).await.unwrap()["id"], 7);
    for (op, key) in [
        ("find", "posts"),
        ("findPages", "pages"),
        ("findUsers", "users"),
    ] {
        let one = call(json!({"operation":op})).await.unwrap();
        assert_eq!(one["nextPage"], 2);
        let list = async |term: &str| {
            call(json!({"operation":op,"pagination":"all","page":"99","pageSize":if term=="records"{25}else{1},"search":term})).await
        };
        let before = log.lock().unwrap().len();
        let all = list("a & b").await.unwrap();
        assert_eq!(all[key][2]["id"], 3);
        assert!(all["nextPage"].is_null());
        assert_eq!(log.lock().unwrap().len(), before + 3);
        assert_eq!(list("empty").await.unwrap()[key], json!([]));
        for (term, count) in [
            ("missing", 1),
            ("invalid", 1),
            ("pages", 1),
            ("records", 40),
            ("bytes", 2),
            ("too many", 1),
            ("fail", 2),
            ("oversized", 1),
        ] {
            let before = log.lock().unwrap().len();
            assert!(list(term).await.is_err(), "{term}");
            assert_eq!(log.lock().unwrap().len(), before + count, "{term}");
        }
    }
    for op in ["findCategories", "findTags"] {
        let result = call(json!({"operation":op})).await.unwrap();
        let key = if op == "findCategories" {
            "categories"
        } else {
            "tags"
        };
        assert_eq!(result[key][0], json!({"id":1,"name":"News","slug":"news"}));
    }
    let last = || log.lock().unwrap().last().unwrap().clone();
    let draft=call(json!({"operation":"createPost","title":"News","content":"<em>Today</em>","categoryIds":[1],"tagIds":"[]"})).await.unwrap();
    assert_eq!(
        last(),
        (
            Method::POST,
            "posts".into(),
            json!({"title":"News","content":"<em>Today</em>","status":"draft","categories":[1],"tags":[]})
        )
    );
    assert_eq!(draft["status"], "pending");
    call(json!({"operation":"updatePost","postId":draft["id"].to_string(),"status":"publish"}))
        .await
        .unwrap();
    assert_eq!(
        last(),
        (Method::POST, "posts/7".into(), json!({"status":"publish"}))
    );
    call(json!({"operation":"createPage","content":"Body","categoryIds":[1]}))
        .await
        .unwrap();
    assert_eq!(
        last(),
        (
            Method::POST,
            "pages".into(),
            json!({"content":"Body","status":"draft"})
        )
    );
    call(json!({"operation":"updatePage","pageId":"7","title":"Change","tagIds":[1]}))
        .await
        .unwrap();
    assert_eq!(
        last(),
        (Method::POST, "pages/7".into(), json!({"title":"Change"}))
    );
    assert_eq!(
        call(json!({"operation":"getPage","pageId":"7"}))
            .await
            .unwrap()["title"],
        "Rust & WordPress"
    );
    assert_eq!(
        call(json!({"operation":"get","postId":"7"})).await.unwrap()["id"],
        7
    );
    let mut passwords = std::collections::BTreeSet::new();
    for username in ["ada", "ben"] {
        let user=call(json!({"operation":"createUser","username":username,"email":"a@example.test","firstName":"A","lastName":"B"})).await.unwrap();
        let (_, path, body) = last();
        assert_eq!(path, "users");
        assert_eq!(body["roles"], json!(["subscriber"]));
        assert_eq!(body["first_name"], "A");
        assert_eq!(body["last_name"], "B");
        let password = body["password"].as_str().unwrap();
        assert!(password.len() >= 32 && passwords.insert(password.to_owned()));
        assert_eq!(
            user,
            json!({"name":"Ada","slug":"ada","id":7,"link":"https://example.test/ada"})
        );
        assert_eq!(
            call(json!({"operation":"getUser","userId":user["id"].to_string()}))
                .await
                .unwrap(),
            user
        );
    }
    assert_eq!(
        call(json!({"operation":"findUsers","search":"users","credential":""}))
            .await
            .unwrap()["users"],
        json!([])
    );
    assert_eq!(
        call(json!({"operation":"findUsers","search":"users"}))
            .await
            .unwrap()["users"][0]["id"],
        7
    );
    call(json!({"operation":"updateUser","userId":"{{ $json.id }}","username":"ignored","name":"Ada"})).await.unwrap();
    assert_eq!(
        last(),
        (Method::POST, "users/7".into(), json!({"name":"Ada"}))
    );
    let before = log.lock().unwrap().len();
    for bad in [
        json!({"operation":"updateUser","userId":"0","name":"N"}),
        json!({"operation":"updatePost","postId":"7"}),
        json!({"operation":"createPost","title":"test","credential":""}),
        json!({"operation":"createUser","username":"a","email":"a","role":"administrator"}),
        json!({"operation":"createUser","role":"{{ $json.role }}"}),
        json!({"operation":"createPage","content":"x".repeat(MAX_REPLY_BYTES+1)}),
        json!({"operation":"createPost","title":"t","tagIds":[0]}),
    ] {
        assert!(call(bad).await.is_err());
    }
    assert_eq!(log.lock().unwrap().len(), before);
    assert!(node.check_config(&json!({"operation":"createUser","siteOrigin":"http://example.test","credential":Uuid::nil()})).is_err());
    for code in [307, 401, 403, 404, 429, 500, 999] {
        let error =
            call(json!({"operation":"updateUser","userId":code.to_string(),"role":"editor"}))
                .await
                .unwrap_err()
                .to_string();
        assert!(error.contains("updateUser") && !error.contains(TOKEN));
        if code == 999 {
            assert!(error.contains("may have succeeded"))
        } else {
            assert!(error.contains(&format!("HTTP {code}")))
        }
    }
    let error =
        call(json!({"operation":"createUser","username":"duplicate","email":"a@example.test"}))
            .await
            .unwrap_err()
            .to_string();
    assert!(error.contains("HTTP 400") && !error.contains("duplicate"));
    let config = json!({"siteOrigin":origin,"credential":Uuid::nil(),"operation":"updateUser","userId":"{{ $json.id }}","name":"Edited"});
    let batch = || {
        PortItems::from([(
            MAIN.into(),
            vec![json!({"id":7}), json!({"id":403}), json!({"id":9})],
        )])
    };
    let mut ctx = context(&config, &Value::Null, batch(), &credential);
    ctx.collect_item_errors = true;
    let NodeResult::OutputWithErrors { output, errors } = node.execute(ctx).await.unwrap() else {
        panic!("expected mixed results")
    };
    assert_eq!(errors.len(), 1);
    assert_eq!(
        output[MAIN]
            .iter()
            .map(|r| r["id"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [7, 9]
    );
    let before = log.lock().unwrap().len();
    let other = TestCredential("https://other.invalid".into());
    assert!(
        node.execute(context(&config, &Value::Null, batch(), &other))
            .await
            .is_err()
    );
    assert_eq!(log.lock().unwrap().len(), before);
    if std::env::var_os("WORMATION_TEST_WORDPRESS_TIMEOUT").is_some() {
        let error = call(json!({"operation":"updateUser","userId":"998","role":"editor"}))
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("timed out") && error.contains("may have succeeded"));
        assert_eq!(log.lock().unwrap().len(), before + 1);
    }
    task.abort();
}
