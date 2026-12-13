use wormation_db::{MIGRATOR, PgPool, Uuid, assistant};

#[sqlx::test(migrations = false)]
#[ignore = "needs Postgres (just test-db)"]
async fn migrates_selected_models_without_enabling_the_builtin_fallback(pool: PgPool) {
    MIGRATOR.run_to(20261213006000, &pool).await.unwrap();
    let cases = [
        ("assistant-model", "selected-model", "credential-model"),
        ("credential-model", "", "existing-model"),
        ("implicit-fallback", "", ""),
    ];
    let mut tenants = Vec::new();
    for (slug, model, credential_model) in cases {
        let tenant: Uuid =
            sqlx::query_scalar("INSERT INTO tenants (slug, name) VALUES ($1, $1) RETURNING id")
                .bind(slug)
                .fetch_one(&pool)
                .await
                .unwrap();
        let credential: Uuid = sqlx::query_scalar(
            "INSERT INTO credentials (id, tenant_id, name, type, sealed_fields, key_id, public_meta)
             VALUES (gen_random_uuid(), $1, 'AI provider', 'anthropicApi', '{}', 'test',
                     jsonb_build_object('model', $2::text))
             RETURNING id",
        )
        .bind(tenant)
        .bind(credential_model)
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO assistant_settings (tenant_id, credential_id, model, include_run_data)
             VALUES ($1, $2, $3, true)",
        )
        .bind(tenant)
        .bind(credential)
        .bind(model)
        .execute(&pool)
        .await
        .unwrap();
        tenants.push((tenant, credential));
    }

    MIGRATOR.run(&pool).await.unwrap();
    for ((tenant, credential), expected_model) in
        tenants
            .into_iter()
            .zip(["selected-model", "existing-model", ""])
    {
        let settings = assistant::settings(&pool, tenant).await.unwrap();
        assert_eq!(settings.credential_id, Some(credential));
        assert_eq!(
            settings.enabled_credential(),
            (!expected_model.is_empty()).then_some(credential)
        );
        assert_eq!(settings.model, expected_model);
        assert!(settings.include_run_data);
    }
}
