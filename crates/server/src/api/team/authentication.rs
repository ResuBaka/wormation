use super::*;
use crate::oidc_login::{self, Effective, Resolver};
use pb::AuthenticationAction as Action;
use wormation_db::{
    Uuid,
    oidc_settings::{self as db, Change, Settings},
};

pub(super) fn session<T>(req: &Request<T>) -> Result<Vec<u8>, Status> {
    let headers = req.metadata().clone().into_headers();
    auth::session_token(&headers)
        .map(token_hash)
        .ok_or_else(|| Status::unauthenticated("Session required"))
}
fn administrator<T>(req: &Request<T>) -> Result<Uuid, Status> {
    if !auth::installation_admin(auth::principal(req)?) {
        return Err(Status::permission_denied(
            "Installation administrator required",
        ));
    }
    auth::session_user(req)
}
fn metadata(s: &Settings, deployment: bool) -> pb::OidcSettings {
    let secret_configured = s.sealed.is_some()
        || (deployment
            && std::env::var("WORMATION_OIDC_CLIENT_SECRET").is_ok_and(|v| !v.is_empty()));
    pb::OidcSettings {
        tenant_id: s.tenant.to_string(),
        issuer: s.issuer.clone(),
        client_id: s.client_id.clone(),
        label: s.label.clone(),
        group_claim: s.group_claim.clone(),
        scopes: s.scopes.join(" "),
        rules: s
            .rules
            .iter()
            .map(|(group, role)| pb::OidcRule {
                group: group.clone(),
                role: role.clone(),
            })
            .collect(),
        secret_configured,
        confidential: secret_configured,
    }
}
fn validate(input: pb::OidcSettings) -> Result<Settings, Status> {
    let issuer = url::Url::parse(input.issuer.trim())
        .map_err(|_| Status::invalid_argument("Enter an issuer URL"))?;
    if !wormation_auth::oidc::public_http_url(&issuer)
        || issuer.query().is_some()
        || input.issuer.len() > 2048
        || input.client_id.trim().is_empty()
        || input.client_id.len() > 1024
        || input.group_claim.len() > 128
        || input.label.len() > 100
        || input.scopes.len() > 1024
        || input.rules.len() > 100
    {
        return Err(Status::invalid_argument(
            "Check HTTPS issuer, client ID and field lengths",
        ));
    }
    let mut rules = std::collections::BTreeMap::new();
    for r in input.rules {
        let group = r.group.trim();
        if group.is_empty()
            || group.len() > 256
            || !matches!(r.role.as_str(), "viewer" | "operator" | "editor" | "admin")
            || rules.insert(group.into(), r.role).is_some()
        {
            return Err(Status::invalid_argument(
                "Each group must be unique and map to a non-owner role",
            ));
        }
    }
    let default = |s: String, d: &str| {
        if s.trim().is_empty() {
            d.to_string()
        } else {
            s.trim().to_owned()
        }
    };
    Ok(Settings {
        tenant: parse_id(&input.tenant_id)?,
        issuer: input.issuer.trim().into(),
        client_id: input.client_id.trim().into(),
        label: default(input.label, "Single sign-on"),
        scopes: input
            .scopes
            .split_whitespace()
            .filter(|s| *s != "openid")
            .map(str::to_owned)
            .collect(),
        group_claim: default(input.group_claim, "groups"),
        rules,
        sealed: None,
        endpoint: None,
    })
}
fn resolver(state: &AppState) -> Result<&Resolver, Status> {
    state
        .oidc
        .as_deref()
        .ok_or_else(|| Status::unavailable("Authentication settings unavailable"))
}
fn stale() -> Status {
    Status::aborted("Settings changed. Reload before continuing.")
}
fn discovery() -> Status {
    Status::failed_precondition(
        "Discovery failed. Check issuer, approved origins, certificate, token endpoint and server key.",
    )
}

pub(super) async fn read(
    state: &AppState,
    req: Request<pb::GetAuthenticationRequest>,
) -> Result<Response<pb::GetAuthenticationResponse>, Status> {
    administrator(&req)?;
    let r = resolver(state)?;
    let row = db::read(&state.pool, &session(&req)?)
        .await
        .map_err(db_err)?;
    let active = r.active(&state.pool, &row).await.map_err(|_| discovery())?;
    let source = match &active {
        None => "disabled",
        Some(e) if e.deployment => "deployment",
        _ => "Admin settings",
    };
    let require_sso = if let Some(e) = &active {
        sqlx::query_scalar("SELECT NOT local_login FROM tenants WHERE id=$1")
            .bind(e.config.tenant)
            .fetch_one(&state.pool)
            .await
            .map_err(|_| Status::internal("Unavailable policy"))?
    } else {
        false
    };
    Ok(Response::new(pb::GetAuthenticationResponse {
        version: row.version.to_string(),
        source: source.into(),
        callback: r
            .callback
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default(),
        key_available: r.key_available(),
        active: active.map(|e| metadata(&e.config, e.deployment)),
        draft: row.draft.map(|d| metadata(&d, false)),
        tested: row.tested,
        result: row.test_result.unwrap_or_default(),
        require_sso,
    }))
}

pub(super) async fn configure(
    state: &AppState,
    req: Request<pb::ConfigureAuthenticationRequest>,
) -> Result<Response<pb::ConfigureAuthenticationResponse>, Status> {
    let actor = administrator(&req)?;
    let hash = session(&req)?;
    let r = resolver(state)?;
    let input = req.into_inner();
    let row = db::read(&state.pool, &hash).await.map_err(db_err)?;
    if input.version != row.version.to_string() {
        return Err(stale());
    }
    let action = input.action();
    let mut response = Response::new(pb::ConfigureAuthenticationResponse::default());
    let mut saved;
    let (target, change) = match action {
        Action::Save => {
            let draft = input
                .draft
                .ok_or_else(|| Status::invalid_argument("Missing draft"))?;
            let confidential = draft.confidential;
            saved = validate(draft)?;
            if !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM tenants WHERE id=$1)")
                .bind(saved.tenant)
                .fetch_one(&state.pool)
                .await
                .map_err(|_| Status::internal("Tenant unavailable"))?
            {
                return Err(Status::invalid_argument("Unknown target tenant"));
            }
            if confidential {
                if !r.key_available() {
                    return Err(Status::failed_precondition(
                        "Configure WORMATION_OIDC_KEY_FILE on each server",
                    ));
                }
                if input.secret.is_empty() {
                    let old = row
                        .draft
                        .as_ref()
                        .or(row.active.as_ref())
                        .filter(|v| {
                            v.tenant == saved.tenant
                                && v.client_id == saved.client_id
                                && v.issuer == saved.issuer
                                && v.sealed.is_some()
                        })
                        .ok_or_else(|| {
                            Status::invalid_argument(
                                "Enter a new client secret for this tenant, issuer and client ID",
                            )
                        })?;
                    saved.sealed = old.sealed.clone();
                    saved.endpoint = old.endpoint.clone();
                } else {
                    if input.secret.len() > 16384 {
                        return Err(Status::invalid_argument("Client secret too long"));
                    }
                    // Pin the destination before sealing; discovery never receives the secret.
                    saved.endpoint = Some(
                        r.discover(&saved, false)
                            .await
                            .map_err(|_| discovery())?
                            .token_endpoint,
                    );
                    saved.sealed = Some(
                        r.seal(&saved, &input.secret)
                            .map_err(|_| Status::internal("Cannot seal client secret"))?,
                    );
                }
            } else if !input.secret.is_empty() {
                return Err(Status::invalid_argument(
                    "Public clients must not supply a secret",
                ));
            }
            (saved.tenant, Change::Save(&saved))
        }
        Action::Disable => {
            let effective = r
                .active(&state.pool, &row)
                .await
                .map_err(|_| discovery())?
                .ok_or_else(stale)?;
            (effective.config.tenant, Change::Disable)
        }
        Action::Test | Action::Activate | Action::Discard => {
            let draft = row.draft.ok_or_else(stale)?.0;
            if action == Action::Test {
                let effective = Effective {
                    config: draft,
                    revision: input.version,
                    deployment: false,
                };
                let (url, cookie) = oidc_login::begin(
                    state,
                    &effective,
                    "/admin/settings/authentication",
                    Some((actor, &hash)),
                )
                .await
                .map_err(|_| discovery())?;
                response.metadata_mut().append(
                    "set-cookie",
                    cookie.to_str().expect("ASCII").parse().expect("cookie"),
                );
                response.get_mut().authorization_url = url;
                return Ok(response);
            }
            if action == Action::Activate && !row.tested {
                return Err(Status::failed_precondition(
                    "Test this draft in this session within ten minutes before activation",
                ));
            }
            if action == Action::Activate {
                // The activating replica must be able to open the tested client
                // and still discover the pinned endpoint before replacing live SSO.
                r.discover(&draft, false).await.map_err(|_| discovery())?;
            }
            (
                draft.tenant,
                if action == Action::Activate {
                    Change::Activate
                } else {
                    Change::Discard
                },
            )
        }
        Action::Unspecified => return Err(Status::invalid_argument("Select an operation")),
    };
    if !db::change(&state.pool, row.version, actor, &hash, target, change)
        .await
        .map_err(db_err)?
    {
        return Err(Status::failed_precondition(
            "Reload and retest. While SSO is required, restore passwords first or test a replacement with an existing owner.",
        ));
    }
    Ok(response)
}
