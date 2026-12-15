use wormation_db::{
    PgPool,
    appearance::{Logo, LogoVariant::*, defaults, set_defaults, set_logo},
};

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
    set_defaults(&pool, 2, 3, Some(2)).await.unwrap();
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
    assert_eq!(set_defaults(&pool, 1, 2, None).await.unwrap(), 6);
    set_defaults(&pool, 2, 3, Some(0)).await.unwrap();
    assert_eq!(set_defaults(&pool, 1, 1, None).await.unwrap(), 0);
    assert!(set_defaults(&pool, 1, 1, Some(7)).await.is_err());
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
