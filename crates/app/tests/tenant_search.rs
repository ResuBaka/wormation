use wormation_app::search::{Error, Kind, find};
use wormation_db::{DEFAULT_TENANT_ID as TENANT, PgPool, Uuid};

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn tenant_search_ranks_literal_metadata_and_reads_current_state(pool: PgPool) {
    let other: Uuid = sqlx::query_scalar(
        "INSERT INTO tenants (slug, name) VALUES ('other', 'Other') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let foreign_flow: Uuid = sqlx::query_scalar(
        "WITH flow AS (
            INSERT INTO flows (tenant_id, name, definition) VALUES ($1, 'Invoice', '{}')
            RETURNING tenant_id, id, name, definition, settings
         ) INSERT INTO flow_versions (tenant_id, flow_id, version, name, definition, settings)
           SELECT tenant_id, id, 1, name, definition, settings FROM flow RETURNING flow_id",
    )
    .bind(other)
    .fetch_one(&pool)
    .await
    .unwrap();
    let folder: Uuid = sqlx::query_scalar(
        "INSERT INTO flow_folders (tenant_id, name) VALUES ($1, 'Finance') RETURNING id",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .unwrap();
    let leaf: Uuid = sqlx::query_scalar(
        "INSERT INTO flow_folders (tenant_id, parent_id, name) VALUES ($1, $2, 'Invoices') RETURNING id",
    )
    .bind(TENANT)
    .bind(folder)
    .fetch_one(&pool)
    .await
    .unwrap();
    let flow: Uuid = sqlx::query_scalar(
        "WITH flow AS (
            INSERT INTO flows (tenant_id, folder_id, name, definition)
            VALUES ($1, $2, 'Invoice', '{\"private\":\"never return this\"}')
            RETURNING tenant_id, id, name, definition, settings
         ) INSERT INTO flow_versions (tenant_id, flow_id, version, name, definition, settings)
           SELECT tenant_id, id, 1, name, definition, settings FROM flow RETURNING flow_id",
    )
    .bind(TENANT)
    .bind(leaf)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "WITH flow AS (
            INSERT INTO flows (tenant_id, name, definition)
            SELECT $1::uuid, 'Invoice ' || lpad(i::text, 2, '0'), '{}'::jsonb FROM generate_series(1,25) i
            UNION ALL SELECT $1, 'Old invoice', '{}'::jsonb
            UNION ALL SELECT $1, 'Été 10%_payable', '{}'::jsonb
            RETURNING tenant_id, id, name, definition, settings
         ) INSERT INTO flow_versions (tenant_id, flow_id, version, name, definition, settings)
           SELECT tenant_id, id, 1, name, definition, settings FROM flow",
    )
    .bind(TENANT)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO internal_tables (tenant_id, name) VALUES ($1, 'Invoice ledger')")
        .bind(TENANT)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO credentials (id, tenant_id, name, type, sealed_fields, key_id, public_meta, external_fields)
         VALUES (gen_random_uuid(), $1, 'Invoice credential', 'httpBearer', '{}', 'key-id',
                 '{\"origin\":\"private-origin\"}', '{\"token\":\"private-secret-reference\"}')",
    )
    .bind(TENANT)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO flow_packages (tenant_id, name, draft)
         VALUES ($1, 'acme/invoices', '{\"title\":\"Invoice draft\"}')",
    )
    .bind(TENANT)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO flow_package_releases
           (tenant_id, name, version, digest, major, minor, patch, summary, artifact,
            environment, variables, deprecated, is_test, removed)
         SELECT $1, 'acme/invoices', 'v' || i, 'digest-' || i, i, 0, 0,
                jsonb_build_object('title', title), 'private-artifact', 'default', '{}',
                i = 3, i = 4, i = 5
         FROM (VALUES (1, 'Historical title'), (2, 'Invoice package'), (3, 'Deprecated title'),
                      (4, 'Test title'), (5, 'Removed title')) samples(i, title)",
    )
    .bind(TENANT)
    .execute(&pool)
    .await
    .unwrap();
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO runs (tenant_id, flow_id, trigger, definition, status, error, finished_at)
         VALUES ($1, $2, 'manual', '{}', 'failed', 'private-run-error', now()) RETURNING id",
    )
    .bind(TENANT)
    .bind(flow)
    .fetch_one(&pool)
    .await
    .unwrap();

    let all = async |query: &str, kind| {
        find(&pool, TENANT, &Kind::ALL, true, query, kind)
            .await
            .unwrap()
    };
    let results = all(" iNVoICe ", None).await;
    assert_eq!(
        results.iter().map(|g| g.kind).collect::<Vec<_>>(),
        [
            Kind::Flow,
            Kind::Folder,
            Kind::Package,
            Kind::PackageDraft,
            Kind::Table,
            Kind::Credential
        ]
    );
    assert_eq!(results[0].results[0].id, flow.to_string());
    assert_eq!(results[0].results[0].folder_path, ["Finance", "Invoices"]);
    assert_eq!(results[0].results[1].name, "Invoice 01");
    assert_eq!(results[0].results.len(), 5);
    assert!(results[0].has_more);
    assert_eq!(results[2].results[0].name, "Invoice package");
    assert!(!serde_json::to_string(&results).unwrap().contains("private"));
    let single = all("invoice", Some(Kind::Flow)).await;
    assert_eq!(single[0].results.len(), 20);
    assert!(single[0].has_more);
    assert!(all("NV", None).await.is_empty());
    assert!(all("nvo", None).await[0].has_more);
    assert!(
        all("historical title", Some(Kind::Package))
            .await
            .is_empty()
    );
    assert!(all(&foreign_flow.to_string(), None).await.is_empty());
    assert_eq!(all("été", None).await[0].results[0].name, "Été 10%_payable");
    assert_eq!(all("0%_", None).await[0].results[0].name, "Été 10%_payable");
    assert!(all(" % ", None).await.is_empty());
    assert!(matches!(
        find(&pool, TENANT, &Kind::ALL, true, &"é".repeat(81), None).await,
        Err(Error::InvalidQuery)
    ));
    assert!(matches!(
        find(&pool, TENANT, &[], false, "invoice", None).await,
        Err(Error::Forbidden)
    ));
    assert!(
        find(
            &pool,
            TENANT,
            &[Kind::Flow],
            false,
            "invoice",
            Some(Kind::Credential)
        )
        .await
        .unwrap()
        .is_empty()
    );
    let run_id = run.to_string();
    assert!(all(&run_id[..run_id.len() - 1], None).await.is_empty());
    let found = all(&run_id, None).await;
    assert_eq!(found[0].kind, Kind::Execution);
    assert_eq!(found[0].results[0].flow_id, Some(flow));
    assert_eq!(
        found[0].results[0].execution_status.as_deref(),
        Some("failed")
    );
    assert!(!serde_json::to_string(&found).unwrap().contains("private"));

    sqlx::query("UPDATE flows SET name = 'Renamed' WHERE tenant_id = $1 AND id = $2")
        .bind(TENANT)
        .bind(flow)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        all(&flow.to_string(), None).await[0].results[0].name,
        "Renamed"
    );
    sqlx::query(
        "UPDATE flows SET archive_id = gen_random_uuid(), archived_at = now(), enabled = false
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(TENANT)
    .bind(flow)
    .execute(&pool)
    .await
    .unwrap();
    assert!(all("renamed", None).await.is_empty());
    assert!(all(&run_id, None).await.is_empty());
    sqlx::query(
        "UPDATE flows SET archive_id = NULL, archived_at = NULL WHERE tenant_id = $1 AND id = $2",
    )
    .bind(TENANT)
    .bind(flow)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        all("renamed", None).await[0].results[0].id,
        flow.to_string()
    );
    assert_eq!(all(&run_id, None).await[0].results[0].id, run_id);
    sqlx::query("DELETE FROM runs WHERE tenant_id = $1 AND id = $2")
        .bind(TENANT)
        .bind(run)
        .execute(&pool)
        .await
        .unwrap();
    assert!(all(&run_id, None).await.is_empty());
    sqlx::query("DELETE FROM flows WHERE tenant_id = $1 AND id = $2")
        .bind(TENANT)
        .bind(flow)
        .execute(&pool)
        .await
        .unwrap();
    assert!(all(&flow.to_string(), None).await.is_empty());
    sqlx::query(
        "UPDATE flow_package_releases SET removed = true WHERE tenant_id = $1 AND major = 2",
    )
    .bind(TENANT)
    .execute(&pool)
    .await
    .unwrap();
    assert!(all("Invoice package", Some(Kind::Package)).await.is_empty());
    assert_eq!(
        all("acme/invoices", Some(Kind::Package)).await[0].results[0].name,
        "Historical title"
    );
}
