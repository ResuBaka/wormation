use wormation_db::{DEFAULT_TENANT_ID, PgPool, Uuid, plugins};

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn plugin_activation_requires_compatible_live_workers(pool: PgPool) {
    use wormation_db::workers;
    assert!(!workers::supports_plugin_credentials(&pool).await.unwrap());
    for (name, compatible) in [("new", true), ("old", false)] {
        let id = Uuid::new_v4();
        workers::heartbeat(&pool, id, name, "test", None, "", None)
            .await
            .unwrap();
        assert!(!workers::supports_plugin_credentials(&pool).await.unwrap());
        let keys = if compatible {
            vec![workers::PLUGIN_CREDENTIALS.to_owned()]
        } else {
            vec![]
        };
        workers::report_capabilities(&pool, id, &keys)
            .await
            .unwrap();
        assert_eq!(
            workers::supports_plugin_credentials(&pool).await.unwrap(),
            compatible
        );
    }
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn marketplace_instance_revisions_isolate_jobs(pool: PgPool) {
    use serde_json::json;
    use wormation_db::marketplace::*;
    let t: Uuid =
        sqlx::query_scalar("INSERT INTO tenants(slug,name) VALUES('forges','Forges') RETURNING id")
            .fetch_one(&pool)
            .await
            .unwrap();
    let actor:Uuid=sqlx::query_scalar("INSERT INTO users(tenant_id,email,password_hash) VALUES($1,'admin@test.invalid','unused') RETURNING id").bind(t).fetch_one(&pool).await.unwrap();
    sqlx::query("INSERT INTO memberships(tenant_id,user_id,role) VALUES($1,$2,'admin') ON CONFLICT(tenant_id,user_id) DO UPDATE SET role='admin'")
        .bind(t).bind(actor).execute(&pool).await.unwrap();
    for provider in ["forgejo", "gitlab"] {
        for n in 1..=2 {
            let mut item = Instance {
                id: Uuid::nil(),
                provider: provider.into(),
                base_url: format!("https://{provider}{n}.example.org"),
                name: format!("{provider}{n}"),
                revision: 0,
                credential_id: None,
                enabled: true,
            };
            item.id = save_instance(&pool, t, actor, &item)
                .await
                .unwrap()
                .unwrap();
            assert!(
                save_instance(&pool, t, actor, &item)
                    .await
                    .unwrap_err()
                    .is_unique_violation()
            );
            assert!(
                instance(&pool, DEFAULT_TENANT_ID, item.id, 1)
                    .await
                    .unwrap()
                    .is_none()
            );
            let enqueue_job = || enqueue(&pool, t, actor, None, Some((item.id, 1)), json!({}));
            let id = enqueue_job().await.unwrap().unwrap();
            let c = claim(&pool).await.unwrap().unwrap();
            assert_eq!(c.instance_id, Some(item.id));
            item.revision = 1;
            item.enabled = false;
            let (a, b) = tokio::join!(
                save_instance(&pool, t, actor, &item),
                save_instance(&pool, t, actor, &item)
            );
            assert_ne!(a.unwrap(), b.unwrap());
            assert!(
                !finish(&pool, &c, Some(json!({})), Some(b"bundle"), None)
                    .await
                    .unwrap()
            );
            assert!(job(&pool, t, actor, id).await.unwrap().is_none());
            assert!(enqueue_job().await.unwrap().is_none());
            assert!(!remove_instance(&pool, t, actor, item.id, 1).await.unwrap());
        }
    }
    assert_eq!(instances(&pool, t).await.unwrap().len(), 4);
    assert!(
        instances(&pool, DEFAULT_TENANT_ID)
            .await
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn marketplace_serializes_duplicates_and_last_slot(pool: PgPool) {
    let t = DEFAULT_TENANT_ID;
    let kinds = vec!["tenantpkg.demo.example@1.0.0:fixture".into()];
    let upload = |package| {
        plugins::upload(
            &pool,
            t,
            plugins::Upload {
                recipes: Default::default(),
                package,
                version: "1.0.0",
                digest: &[1; 32],
                kinds: &kinds,
                hosts: &[],
                credential: false,
                component: b"bytes",
            },
        )
    };
    let (a, b) = tokio::join!(upload("same"), upload("same"));
    use plugins::UploadResult::{Conflict, Installed, Limit};
    assert!(matches!(
        (a.unwrap(), b.unwrap()),
        (Installed(_), Conflict) | (Conflict, Installed(_))
    ));
    for package in [
        "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n",
    ] {
        assert!(matches!(upload(package).await.unwrap(), Installed(_)));
    }
    let (a, b) = tokio::join!(upload("one"), upload("two"));
    assert!(matches!(
        (a.unwrap(), b.unwrap()),
        (Installed(_), Limit) | (Limit, Installed(_))
    ));
    let versions = plugins::list(&pool, t).await.unwrap();
    assert_eq!(versions.len(), 16);
    assert!(
        versions
            .iter()
            .all(|v| !v.enabled && !v.allow_credential && v.approved_hosts.is_empty())
    );
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn marketplace_fences_leases_previews_and_rotation(pool: PgPool) {
    use serde_json::json;
    use wormation_db::marketplace::*;
    let t: Uuid =
        sqlx::query_scalar("INSERT INTO tenants(slug,name) VALUES('remote','Remote') RETURNING id")
            .fetch_one(&pool)
            .await
            .unwrap();
    let actor:Uuid=sqlx::query_scalar("INSERT INTO users(tenant_id,email,password_hash) VALUES($1,'admin@test.invalid','unused') RETURNING id").bind(t).fetch_one(&pool).await.unwrap();
    sqlx::query("INSERT INTO memberships(tenant_id,user_id,role) VALUES($1,$2,'admin') ON CONFLICT(tenant_id,user_id) DO UPDATE SET role='admin'")
        .bind(t).bind(actor).execute(&pool).await.unwrap();
    let mut source = Source {
        id: Uuid::nil(),
        name: "Example".into(),
        repository: "https://example.org/a".into(),
        package: "format".into(),
        credential_id: None,
        revision: 0,
    };
    source.id = save(&pool, t, actor, &source).await.unwrap().unwrap();
    source.revision = 1;
    assert!(sources(&pool, DEFAULT_TENANT_ID).await.unwrap().is_empty());
    assert!(
        !remove(&pool, DEFAULT_TENANT_ID, actor, source.id)
            .await
            .unwrap()
    );
    for _ in 0..6 {
        enqueue(&pool, t, actor, Some((source.id, 1)), None, json!({}))
            .await
            .unwrap()
            .unwrap();
    }
    let a = claim(&pool).await.unwrap().unwrap();
    let b = claim(&pool).await.unwrap().unwrap();
    assert!(claim(&pool).await.unwrap().is_none());
    sqlx::query("UPDATE plugin_fetches SET lease_until=now() WHERE tenant_id=$1 AND id=$2")
        .bind(t)
        .bind(a.id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(!renew_validation(&pool, &a, &[]).await.unwrap());
    let current = claim(&pool).await.unwrap().unwrap();
    assert_eq!(a.id, current.id);
    assert!(!renew_validation(&pool, &a, &[]).await.unwrap());
    let download = job(&pool, t, actor, a.id).await.unwrap().unwrap();
    assert!(download.running && !download.validating);
    let log = ["Compiling".to_owned()];
    assert!(renew_validation(&pool, &current, &log).await.unwrap());
    assert!(!renew_validation(&pool, &a, &[]).await.unwrap());
    let progress = job(&pool, t, actor, a.id).await.unwrap().unwrap();
    assert!(progress.validating);
    assert_eq!(progress.validation_log, log);
    assert!(!finish(&pool, &a, None, None, Some("stale")).await.unwrap());
    for c in [current, b] {
        assert!(
            finish(&pool, &c, Some(json!({"ok":true})), Some(b"abc"), None)
                .await
                .unwrap()
        );
    }
    assert!(
        staged(&pool, t, Uuid::new_v4(), a.id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        staged(&pool, DEFAULT_TENANT_ID, actor, a.id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(staged(&pool, t, actor, a.id).await.unwrap().is_some());
    for i in 3..=5 {
        let c = claim(&pool).await.unwrap().unwrap();
        finish(&pool, &c, Some(json!({})), Some(b"abc"), None)
            .await
            .unwrap();
        assert_eq!(
            job(&pool, t, actor, c.id)
                .await
                .unwrap()
                .unwrap()
                .error
                .is_some(),
            i == 5
        );
    }
    let mut tx = pool.begin().await.unwrap();
    assert!(
        !consume(&mut tx, t, actor, a.id, &json!({"ok":true}), &[0; 32])
            .await
            .unwrap()
    );
    tx.rollback().await.unwrap();
    sqlx::query("UPDATE plugin_fetches SET expires_at=now() WHERE tenant_id=$1 AND id=$2")
        .bind(t)
        .bind(a.id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(staged(&pool, t, actor, a.id).await.unwrap().is_none());
    let pending = claim(&pool).await.unwrap().unwrap();
    assert!(save(&pool, t, actor, &source).await.unwrap().is_some());
    assert!(
        !finish(&pool, &pending, None, None, Some("late"))
            .await
            .unwrap()
    );
    assert!(save(&pool, t, actor, &source).await.unwrap().is_none());
    assert!(remove(&pool, t, actor, source.id).await.unwrap());
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn plugin_versions_and_grants_are_tenant_scoped(pool: PgPool) {
    let other: Uuid = sqlx::query_scalar(
        "INSERT INTO tenants (slug, name) VALUES ('plugin-other', 'Other') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let tenant = DEFAULT_TENANT_ID;
    let digest = [7; 32];
    let kinds = ["tenantpkg.test.example.hello@1.0.0:fixture".to_owned()];
    let hosts = ["example.invalid".to_owned()];
    let upload = || {
        plugins::Upload {
        recipes: std::collections::BTreeMap::from([("plugin:account".into(),serde_json::from_value(serde_json::json!({
            "definition":{"id":"account","label":"Account","origin":"https://example.invalid",
                "fields":[{"name":"key","label":"Secret","secret":true}],"auth":{"kind":"bearer","token":"key"}},
            "bindings":[{"type":"account","kinds":["example.hello"]}]
        })).unwrap())]),
        package: "test",
        version: "1.0.0",
        digest: &digest,
        kinds: &kinds,
        hosts: &hosts,
        credential: false,
        component: b"fixture",
    }
    };
    assert!(matches!(
        plugins::upload(&pool, tenant, upload()).await.unwrap(),
        plugins::UploadResult::Installed(version) if !version.enabled
    ));
    assert!(matches!(
        plugins::upload(&pool, tenant, upload()).await.unwrap(),
        plugins::UploadResult::Conflict
    ));
    assert!(plugins::list(&pool, other).await.unwrap().is_empty());
    let approve = |ids: Vec<String>, approved_hosts: Vec<String>| {
        let pool = pool.clone();
        async move {
            plugins::activate(
                &pool,
                tenant,
                plugins::Activation {
                    package: "test",
                    version: "1.0.0",
                    enabled: true,
                    hosts: &approved_hosts,
                    credential: false,
                    approved_types: &ids,
                },
            )
            .await
            .unwrap()
        }
    };
    assert!(
        approve(vec!["plugin:account".into()], vec![])
            .await
            .is_none()
    );
    assert!(
        approve(vec!["plugin:other".into()], hosts.to_vec())
            .await
            .is_none()
    );
    assert!(
        approve(vec!["plugin:account".into()], hosts.to_vec())
            .await
            .is_some()
    );
    assert!(
        plugins::granted_recipe(&pool, tenant, "plugin:account")
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        plugins::granted_recipe(&pool, other, "plugin:account")
            .await
            .unwrap()
            .is_none()
    );
    approve(vec![], hosts.to_vec()).await.unwrap();
    assert!(
        plugins::granted_recipe(&pool, tenant, "plugin:account")
            .await
            .unwrap()
            .is_none()
    );
    for (actor, allow_credential, allowed_hosts) in [
        (other, false, hosts.to_vec()),
        (tenant, true, hosts.to_vec()),
        (tenant, false, vec!["other.invalid".into()]),
    ] {
        assert!(
            plugins::activate(
                &pool,
                actor,
                plugins::Activation {
                    approved_types: &[],
                    package: "test",
                    version: "1.0.0",
                    enabled: true,
                    hosts: &allowed_hosts,
                    credential: allow_credential,
                }
            )
            .await
            .unwrap()
            .is_none()
        );
    }
    plugins::activate(
        &pool,
        tenant,
        plugins::Activation {
            approved_types: &[],
            package: "test",
            version: "1.0.0",
            enabled: true,
            hosts: &hosts,
            credential: false,
        },
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        plugins::component(&pool, other, "test", "1.0.0", &digest)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        plugins::component(&pool, tenant, "test", "1.0.0", &digest)
            .await
            .unwrap()
            .unwrap(),
        b"fixture",
    );
    assert!(
        !plugins::delete(&pool, tenant, "test", "1.0.0")
            .await
            .unwrap()
    );
}
