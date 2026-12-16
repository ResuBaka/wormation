use super::*;
use chrono::DateTime;
use rustls::{ClientConfig, ClientConnection, RootCertStore, pki_types::ServerName};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use x509_parser::parse_x509_certificate;

pub(super) fn config() -> Arc<ClientConfig> {
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    trusted(roots)
}

pub(super) fn trusted(roots: RootCertStore) -> Arc<ClientConfig> {
    Arc::new(
        ClientConfig::builder_with_provider(rustls::crypto::aws_lc_rs::default_provider().into())
            .with_safe_default_protocol_versions()
            .expect("TLS 1.2 and 1.3")
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )
}

pub(super) async fn check(
    c: &Check<'_>,
    host: &str,
    mut stream: TcpStream,
    config: Arc<ClientConfig>,
) -> Observation {
    let name = ServerName::try_from(host.to_owned()).map_err(|_| "invalid TLS hostname")?;
    let mut tls = ClientConnection::new(config, name).map_err(|_| PROVIDER)?;
    let mut remaining = MAX;
    let mut buf = vec![0; 8192];
    while tls.is_handshaking() {
        while tls.wants_write() {
            let mut out = Vec::new();
            tls.write_tls(&mut out).map_err(|_| PROVIDER)?;
            stream.write_all(&out).await.map_err(|_| PROVIDER)?;
        }
        if remaining == 0 {
            return Err(LIMIT);
        }
        let size = remaining.min(buf.len());
        let n = stream.read(&mut buf[..size]).await.map_err(|_| PROVIDER)?;
        if n == 0 {
            return c.negative("unreachable");
        }
        remaining -= n;
        let mut chunk = &buf[..n];
        while !chunk.is_empty() {
            if tls.read_tls(&mut chunk).map_err(|_| PROVIDER)? == 0 {
                return Err(PROVIDER);
            }
            match tls.process_new_packets() {
                Ok(_) => {}
                Err(rustls::Error::InvalidCertificate(_)) => {
                    return c.negative("invalid_certificate");
                }
                Err(_) => return Err("TLS handshake failed"),
            }
        }
    }
    let der = tls
        .peer_certificates()
        .and_then(|v| v.first())
        .ok_or(PROVIDER)?;
    let (_, cert) = parse_x509_certificate(der).map_err(|_| PROVIDER)?;
    let before =
        DateTime::from_timestamp(cert.validity().not_before.timestamp(), 0).ok_or(PROVIDER)?;
    let after =
        DateTime::from_timestamp(cert.validity().not_after.timestamp(), 0).ok_or(PROVIDER)?;
    let remaining = after - Utc::now();
    Ok((
        "success",
        json!({"valid":true,"issuer":cert.issuer().to_string(),"notBefore":before,"notAfter":after,"daysRemaining":remaining.num_days(),"expiresSoon":remaining<=chrono::Duration::days(c.warning)}),
    ))
}
