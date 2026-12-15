use wormation_db::{
    PgPool,
    appearance::{Logo, LogoVariant::*, defaults, set_defaults, set_logo},
};

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn custom_palettes(pool: PgPool) {
    use wormation_db::{DbError, Uuid, appearance as a, appearance::ColorSchemeMode as Mode};
    let tokens = || {
        serde_json::from_value::<a::CustomSchemeTokens>(serde_json::Value::Object(
 "background card foreground muted muted_foreground border primary primary_foreground control_border secondary_accent destructive success info warning literal".split_whitespace().map(|k|(k.into(),"#AB1234".into())).collect())).unwrap()
    };
    let light = a::create_custom_scheme(&pool, "Mint", Mode::Light, tokens())
        .await
        .unwrap();
    assert_eq!(light.tokens.background, "#ab1234");
    assert!(matches!(
        a::create_custom_scheme(&pool, " MINT ", Mode::Light, tokens()).await,
        Err(DbError::SchemeName)
    ));
    let dark = a::create_custom_scheme(&pool, "Mint", Mode::Dark, tokens())
        .await
        .unwrap();
    assert_eq!(a::list_custom_schemes(&pool).await.unwrap()[0].id, dark.id);
    assert_eq!(
        a::update_custom_scheme(&pool, light.id, "Ice", tokens())
            .await
            .unwrap()
            .unwrap()
            .name,
        "Ice"
    );
    for id in [dark.id, Uuid::nil()] {
        assert!(matches!(
            set_defaults(&pool, 1, 1, None, Some(id), None).await,
            Err(DbError::SchemeMode)
        ));
    }
    let logo = Logo {
        mime_type: "image/png".into(),
        data: vec![2],
    };
    set_logo(&pool, Light, Some(&logo)).await.unwrap();
    set_defaults(&pool, 2, 2, Some(4), Some(light.id), Some(dark.id))
        .await
        .unwrap();
    set_logo(&pool, Dark, Some(&logo)).await.unwrap();
    assert_eq!(
        defaults(&pool).await.unwrap().light_custom_scheme_id,
        Some(light.id)
    );
    let d = a::delete_custom_scheme(&pool, light.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            d.light_custom_scheme_id,
            d.light_scheme,
            d.dark_custom_scheme_id,
            d.corner_radius_px
        ),
        (None, 1, Some(dark.id), 4)
    );
    assert_eq!(d.into_logos().light, Some(logo));
    for i in 1..a::MAX_CUSTOM_SCHEMES {
        a::create_custom_scheme(&pool, &i.to_string(), Mode::Light, tokens())
            .await
            .unwrap();
    }
    assert!(matches!(
        a::create_custom_scheme(&pool, "Extra", Mode::Light, tokens()).await,
        Err(DbError::SchemeLimit)
    ));
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn logo_slots_and_schemes_are_independent(pool: PgPool) {
    let dark = Logo {
        mime_type: "image/png".into(),
        data: vec![1],
    };
    let light = Logo {
        mime_type: "image/jpeg".into(),
        data: vec![2],
    };
    let logos = set_logo(&pool, Dark, Some(&dark)).await.unwrap();
    assert!(logos.light.is_none());
    assert_eq!(logos.dark.as_ref(), Some(&dark));
    let d = defaults(&pool).await.unwrap();
    assert_eq!((d.light_scheme, d.dark_scheme), (1, 1));
    assert_eq!(d.corner_radius_px, 6);
    set_logo(&pool, Light, Some(&light)).await.unwrap();
    set_defaults(&pool, 2, 3, Some(2), None, None)
        .await
        .unwrap();
    let pair = defaults(&pool).await.unwrap().into_logos();
    assert_eq!(pair.light.as_ref(), Some(&light));
    assert_eq!(pair.dark.as_ref(), Some(&dark));
    for (slot, replacement) in [(Dark, &light), (Light, &dark)] {
        set_logo(&pool, slot, Some(replacement)).await.unwrap();
    }
    let pair = set_logo(&pool, Dark, None).await.unwrap();
    assert!(pair.dark.is_none());
    assert_eq!(pair.light.as_ref(), Some(&dark));
    set_logo(&pool, Dark, Some(&light)).await.unwrap();
    let pair = set_logo(&pool, Light, None).await.unwrap();
    assert!(pair.light.is_none());
    assert_eq!(pair.dark.as_ref(), Some(&light));
    let d = defaults(&pool).await.unwrap();
    assert_eq!((d.light_scheme, d.dark_scheme), (2, 3));
    assert_eq!(d.corner_radius_px, 2);
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn scheme_only_updates_preserve_the_radius_including_square_corners(pool: PgPool) {
    assert_eq!(defaults(&pool).await.unwrap().corner_radius_px, 6);
    assert_eq!(
        set_defaults(&pool, 1, 2, None, None, None).await.unwrap(),
        6
    );
    set_defaults(&pool, 2, 3, Some(0), None, None)
        .await
        .unwrap();
    assert_eq!(
        set_defaults(&pool, 1, 1, None, None, None).await.unwrap(),
        0
    );
    assert!(
        set_defaults(&pool, 1, 1, Some(7), None, None)
            .await
            .is_err()
    );
    assert_eq!(defaults(&pool).await.unwrap().corner_radius_px, 0);
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn dark_logo_migration_preserves_existing_logo_and_checks_pairs(pool: PgPool) {
    sqlx::query("ALTER TABLE appearance_defaults DROP COLUMN dark_logo_data, DROP COLUMN dark_logo_mime_type")
        .execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO appearance_defaults (logo_mime_type, logo_data) VALUES ('image/png', 'old')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(include_str!(
        "../migrations/20261214010000_instance_dark_logo.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();
    let pair = defaults(&pool).await.unwrap().into_logos();
    assert_eq!(pair.light.unwrap().data, b"old");
    assert!(pair.dark.is_none());
    for (mime, len) in [
        (None, Some(1)),
        (Some("image/png"), None),
        (Some("image/svg+xml"), Some(1)),
        (Some("image/png"), Some(0)),
        (Some("image/webp"), Some(524289)),
    ] {
        let err = sqlx::query(
            "UPDATE appearance_defaults SET dark_logo_mime_type = $1, dark_logo_data = $2",
        )
        .bind(mime)
        .bind(len.map(|n| vec![0_u8; n]))
        .execute(&pool)
        .await
        .unwrap_err();
        assert_eq!(
            err.as_database_error().unwrap().constraint(),
            Some("appearance_dark_logo")
        );
    }
}
