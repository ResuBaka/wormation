use chrono::{Duration, Utc};
use wormation_db::{
    DEFAULT_TENANT_ID as TENANT, PgPool, oidc,
    oidc_settings::{self as settings, Change},
    sessions, team, users,
};

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn password_policy_is_session_bound_and_serialized_with_activation(pool: PgPool) {
    let owner = users::create(&pool, TENANT, "sso@example.test", "SSO", "unused")
        .await
        .unwrap()
        .id;
    let other = team::create_tenant(&pool, owner, "another", "Another")
        .await
        .unwrap()
        .unwrap();
    let issuer = "https://id.example.test";
    let live = "env:verified-provider";
    sqlx::query("INSERT INTO oidc_identities (issuer,subject,user_id) VALUES ($1,'sub',$2)")
        .bind(issuer)
        .bind(owner)
        .execute(&pool)
        .await
        .unwrap();
    let sso = &[1u8; 32][..];
    let password = &[2u8; 32][..];
    let expires = Utc::now() + Duration::hours(1);
    for (hash, local) in [(sso, false), (password, true)] {
        sessions::create(&pool, hash, owner, TENANT, None, local, expires)
            .await
            .unwrap();
        assert!(
            !team::set_local_login(&pool, TENANT, owner, false, Some((issuer, live, hash)))
                .await
                .unwrap()
        );
    }
    sqlx::query("UPDATE sessions SET oidc_tenant=$2,oidc_revision=$3,oidc_verified_at=now()-interval '11 minutes' WHERE token_hash=$1").bind(sso).bind(TENANT).bind(live).execute(&pool).await.unwrap();
    sessions::touch(&pool, sso, expires + Duration::days(1))
        .await
        .unwrap();
    assert!(
        !team::set_local_login(&pool, TENANT, owner, false, Some((issuer, live, sso)))
            .await
            .unwrap()
    );
    sqlx::query("UPDATE sessions SET oidc_verified_at=now() WHERE token_hash=$1")
        .bind(sso)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        !team::set_local_login(
            &pool,
            TENANT,
            owner,
            false,
            Some((issuer, "env:changed", sso))
        )
        .await
        .unwrap()
    );
    let row = settings::read(&pool, sso).await.unwrap();
    let (locked, disabled) = tokio::join!(
        team::set_local_login(&pool, TENANT, owner, false, Some((issuer, live, sso))),
        settings::change(&pool, row.version, owner, sso, TENANT, Change::Disable)
    );
    let locked = locked.unwrap();
    assert_ne!(locked, disabled.unwrap());
    if !locked {
        // Offline reset to a validated deployment provider.
        sqlx::query("UPDATE oidc_settings SET live_revision=NULL WHERE singleton")
            .execute(&pool)
            .await
            .unwrap();
        assert!(
            team::set_local_login(&pool, TENANT, owner, false, Some((issuer, live, sso)))
                .await
                .unwrap()
        );
    }
    assert!(
        sessions::touch(&pool, password, expires)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sessions::switch(&pool, password, owner, other)
            .await
            .unwrap()
    );
    assert!(
        !sessions::switch(&pool, password, owner, TENANT)
            .await
            .unwrap()
    );
    assert!(
        sessions::touch(&pool, sso, expires)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        team::set_local_login(&pool, TENANT, owner, true, None)
            .await
            .unwrap()
    );
    assert!(
        sessions::switch(&pool, password, owner, TENANT)
            .await
            .unwrap()
    );
}

#[sqlx::test(migrator = "wormation_db::MIGRATOR")]
#[ignore = "needs Postgres (just test-db)"]
async fn callbacks_are_single_use_and_stale_edits_cannot_publish(pool: PgPool) {
    let user = users::create(&pool, TENANT, "admin@example.test", "Admin", "unused")
        .await
        .unwrap()
        .id;
    let draft = settings::Settings {
        tenant: TENANT,
        issuer: "https://id.example.test".into(),
        client_id: "web".into(),
        label: "SSO".into(),
        scopes: vec![],
        group_claim: "groups".into(),
        rules: Default::default(),
        sealed: None,
        endpoint: None,
    };
    let session = &[7u8; 32][..];
    let row = settings::read(&pool, session).await.unwrap();
    let (a, b) = tokio::join!(
        settings::change(
            &pool,
            row.version,
            user,
            session,
            TENANT,
            Change::Save(&draft)
        ),
        settings::change(
            &pool,
            row.version,
            user,
            session,
            TENANT,
            Change::Save(&draft)
        )
    );
    assert_ne!(a.unwrap(), b.unwrap());
    let version = settings::read(&pool, session).await.unwrap().version;
    for i in [1, 2] {
        let hash = [i; 32];
        let browser = [3; 32];
        assert!(
            oidc::start(
                &pool,
                oidc::Request {
                    state_hash: &hash,
                    browser_hash: &browser,
                    nonce: "nonce",
                    verifier: "verifier",
                    return_to: "/flows",
                    revision: &version.to_string(),
                    test: Some((user, session))
                }
            )
            .await
            .unwrap()
        );
        assert!(
            oidc::consume(&pool, &hash, &[0; 32])
                .await
                .unwrap()
                .is_none()
        );
        if i == 2 {
            sqlx::query("UPDATE oidc_requests SET expires_at=now()-interval '1 second'")
                .execute(&pool)
                .await
                .unwrap();
        }
        assert_eq!(
            oidc::consume(&pool, &hash, &browser)
                .await
                .unwrap()
                .is_some(),
            i == 1
        );
        assert!(
            oidc::consume(&pool, &hash, &browser)
                .await
                .unwrap()
                .is_none()
        );
    }
    assert!(
        !settings::change(&pool, version, user, session, TENANT, Change::Activate)
            .await
            .unwrap()
    );
    assert!(
        settings::trust_endpoint(&pool, "env:1", "https://id.example.test/token")
            .await
            .unwrap()
    );
    assert!(
        !settings::trust_endpoint(&pool, "env:1", "https://changed.example.test/token")
            .await
            .unwrap()
    );
}
