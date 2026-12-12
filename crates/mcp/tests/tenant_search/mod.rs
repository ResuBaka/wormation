use super::*;

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn tenant_search_respects_delegated_scopes_and_tenant(pool: PgPool) {
    let owner = user(&pool, "default").await;
    let other: Uuid = sqlx::query_scalar(
        "INSERT INTO tenants (slug, name) VALUES ('other', 'Other') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let make_flow = async |tenant: Uuid| -> Uuid {
        sqlx::query_scalar(
            "WITH flow AS (
                INSERT INTO flows (tenant_id, name, definition) VALUES ($1, 'Orders', '{}')
                RETURNING tenant_id, id, name, definition, settings
             ) INSERT INTO flow_versions (tenant_id, flow_id, version, name, definition, settings)
               SELECT tenant_id, id, 1, name, definition, settings FROM flow RETURNING flow_id",
        )
        .bind(tenant)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let local = make_flow(owner.tenant_id).await;
    let foreign = make_flow(other).await;
    sqlx::query(
        "INSERT INTO credentials (id, tenant_id, name, type, sealed_fields, key_id, public_meta)
         VALUES (gen_random_uuid(), $1, 'Orders credential', 'httpBearer', '{}', 'key', '{}')",
    )
    .bind(owner.tenant_id)
    .execute(&pool)
    .await
    .unwrap();
    let router = wormation_mcp::router(
        pool.clone(),
        Registry::with_builtins(&BuiltinOptions::default()),
        RunEvents::start(pool.clone()),
        vec![],
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    for (name, scope, kind) in [
        ("flow-search", Scope::FlowsRead, "flow"),
        ("credential-search", Scope::CredentialsRead, "credential"),
    ] {
        let (token, _) = api_tokens::issue(&pool, &owner, name, false, [scope].into(), None)
            .await
            .unwrap();
        let client = ()
            .serve(StreamableHttpClientTransport::with_client(
                reqwest::Client::new(),
                StreamableHttpClientTransportConfig::with_uri(url.clone()).auth_header(token),
            ))
            .await
            .unwrap();
        let search = async |args| {
            client
                .call_tool(tool("search_tenant", args))
                .await
                .unwrap()
                .structured_content
                .unwrap()
        };
        let reply = search(json!({"query":"orders"})).await;
        assert_eq!(reply["groups"].as_array().unwrap().len(), 1);
        assert_eq!(reply["groups"][0]["kind"], kind);
        if scope == Scope::FlowsRead {
            assert_eq!(reply["groups"][0]["results"][0]["id"], local.to_string());
            assert_eq!(
                search(json!({"query":"orders","kind":"credential"})).await["groups"],
                json!([])
            );
        }
        assert_eq!(search(json!({"query":foreign})).await["groups"], json!([]));
        client.cancel().await.unwrap();
    }
    server.abort();
}
