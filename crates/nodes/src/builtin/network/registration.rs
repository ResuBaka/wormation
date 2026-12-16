use super::*;

#[derive(Deserialize)]
struct Directory {
    services: Vec<(Vec<String>, Vec<String>)>,
}

impl Directory {
    fn registry(&self, domain: &str) -> Result<String, &'static str> {
        let suffix = domain.rsplit('.').next().ok_or(DENIED)?;
        self.services
            .iter()
            .filter(|(names, _)| names.iter().any(|name| name.eq_ignore_ascii_case(suffix)))
            .flat_map(|(_, urls)| urls)
            .find(|url| url.starts_with("https://"))
            .cloned()
            .ok_or("no HTTPS RDAP registry for this domain")
    }
}

static DIRECTORY: tokio::sync::OnceCell<Directory> = tokio::sync::OnceCell::const_new();

async fn directory(node: &Diagnostics, g: &Grant) -> Result<Directory, &'static str> {
    let url = Url::parse("https://data.iana.org/rdap/dns.json").map_err(|_| PROVIDER)?;
    let mut reply = client(node, g, &url)
        .await?
        .get(url)
        .send()
        .await
        .map_err(|_| PROVIDER)?;
    if !reply.status().is_success() {
        return Err(PROVIDER);
    }
    // IANA's worker-wide bootstrap is larger than a single domain reply.
    let mut bytes = Vec::new();
    while let Some(chunk) = reply.chunk().await.map_err(|_| PROVIDER)? {
        if bytes.len() + chunk.len() > 128 * 1024 {
            return Err("RDAP directory exceeds 128 KiB");
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| PROVIDER)
}

async fn client(node: &Diagnostics, g: &Grant, url: &Url) -> Result<reqwest::Client, &'static str> {
    let host = url.host_str().ok_or(DENIED)?;
    let name = if g.implicit {
        format!("{host}.")
    } else {
        host.to_owned()
    };
    let addresses = lookup_host((name.as_str(), url.port_or_known_default().ok_or(DENIED)?))
        .await
        .map_err(|_| PROVIDER)?;
    let pinned = node.endpoint(g, addresses)?.ok_or(PROVIDER)?;
    reqwest::Client::builder()
        .tls_backend_preconfigured((*node.trust().await?).clone())
        .no_proxy()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .resolve(host, pinned)
        .build()
        .map_err(|_| PROVIDER)
}

pub(super) async fn lookup(node: &Diagnostics, g: &Grant) -> Observation {
    let mut grant = g.clone();
    if g.implicit {
        let entries = DIRECTORY.get_or_try_init(|| directory(node, g)).await?;
        grant.rdap = Some(entries.registry(&g.host)?);
    }
    let url = rdap_url(&grant)?;
    let client = client(node, g, &url).await?;
    query(&client, url, &g.host).await
}

#[test]
fn registry_requires_matching_suffix_and_https() {
    let directory: Directory = serde_json::from_value(json!({"services":[
        [["org"],["http://registry.example/", "https://registry.example/"]],
        [["net"],["http://registry.example/"]]
    ]}))
    .unwrap();
    assert_eq!(
        directory.registry("example.ORG").unwrap(),
        "https://registry.example/"
    );
    assert!(directory.registry("example.net").is_err());
    assert!(directory.registry("example.com").is_err());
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
