use super::*;

pub(super) async fn lookup(node: &Diagnostics, g: &Grant) -> Observation {
    let url = rdap_url(g)?;
    let host = url.host_str().ok_or(DENIED)?;
    let addresses = lookup_host((host, url.port_or_known_default().ok_or(DENIED)?))
        .await
        .map_err(|_| PROVIDER)?;
    let pinned = node.endpoint(g, addresses)?.ok_or(PROVIDER)?;
    let client = reqwest::Client::builder()
        .tls_backend_preconfigured((*node.trust().await?).clone())
        .no_proxy()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .resolve(host, pinned)
        .build()
        .map_err(|_| PROVIDER)?;
    query(&client, url, &g.host).await
}

pub(super) async fn query(client: &reqwest::Client, url: Url, domain: &str) -> Observation {
    let mut reply = client
        .get(url)
        .header("accept", "application/rdap+json")
        .send()
        .await
        .map_err(|_| PROVIDER)?;
    match reply.status().as_u16() {
        404 => return Ok(("not_found", Value::Null)),
        429 => return Err("RDAP rate limited"),
        200 => {}
        _ => return Err(PROVIDER),
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = reply.chunk().await.map_err(|_| PROVIDER)? {
        if bytes.len() + chunk.len() > MAX {
            return Err(LIMIT);
        }
        bytes.extend_from_slice(&chunk);
    }
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| PROVIDER)?;
    if body["objectClassName"] != "domain"
        || !body["ldhName"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(domain))
    {
        return Err(PROVIDER);
    }
    let records = |key: &str| body[key].as_array().into_iter().flatten();
    let registrar = records("entities")
        .find(|e| {
            e["roles"]
                .as_array()
                .is_some_and(|roles| roles.iter().any(|r| r == "registrar"))
        })
        .and_then(|e| e["vcardArray"][1].as_array())
        .and_then(|card| card.iter().find(|f| f[0] == "fn"))
        .and_then(|f| f[3].as_str());
    let date = |action: &str| {
        records("events")
            .find(|e| e["eventAction"] == action)
            .and_then(|e| e["eventDate"].as_str())
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.with_timezone(&Utc))
    };
    let statuses = records("status")
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    Ok((
        "success",
        json!({"domain":domain,"registrar":registrar,"statuses":statuses,"registeredAt":date("registration"),"expiresAt":date("expiration")}),
    ))
}
