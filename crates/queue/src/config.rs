use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum};
use std::{fmt, path::PathBuf};

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub enum Kind {
    Postgres,
    Redis,
    Kafka,
}
impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Postgres => "postgres",
            Self::Redis => "redis",
            Self::Kafka => "kafka",
        }
    }
}
#[derive(Clone, Copy, ValueEnum)]
pub enum Protocol {
    Plaintext,
    Ssl,
    #[value(name = "sasl_plaintext")]
    SaslPlaintext,
    #[value(name = "sasl_ssl")]
    SaslSsl,
}
#[derive(Clone, Copy, ValueEnum)]
pub enum Mechanism {
    Plain,
    #[value(name = "scram-sha-256")]
    Sha256,
    #[value(name = "scram-sha-512")]
    Sha512,
}
#[derive(Clone, Copy, ValueEnum)]
pub enum Strategy {
    Tenant,
    Run,
}

#[derive(Clone, Args)]
#[group(id = "QueueOptions")]
pub struct Config {
    #[arg(long, env = "WORMATION_QUEUE_BACKEND", default_value = "postgres")]
    pub queue_backend: Kind,
    #[arg(long,env="WORMATION_EVENT_BUS",default_value="auto",value_parser=["auto","postgres","redis","kafka"])]
    event_bus: String,
    #[arg(long,env="WORMATION_EXECUTION_STORE",default_value="postgres",value_parser=["postgres"])]
    execution_store: String,
    #[arg(long, env = "WORMATION_REDIS_URL", hide_env_values = true)]
    pub(crate) redis_url: Option<String>,
    #[arg(long, env = "WORMATION_REDIS_PREFIX", default_value = "wormation")]
    pub(crate) redis_prefix: String,
    #[arg(long, env = "WORMATION_REDIS_LEASE_SECS", default_value_t = 30)]
    pub(crate) redis_lease_secs: u64,
    #[arg(
        long,
        env = "WORMATION_REDIS_EPHEMERAL_TTL_SECS",
        default_value_t = 3600
    )]
    redis_ephemeral_ttl_secs: u64,
    #[arg(
        long,
        env = "WORMATION_KAFKA_BROKERS",
        value_delimiter = ',',
        hide_env_values = true
    )]
    pub(crate) kafka_brokers: Vec<String>,
    #[arg(
        long,
        env = "WORMATION_KAFKA_TOPIC_PREFIX",
        default_value = "wormation"
    )]
    pub(crate) kafka_topic_prefix: String,
    #[arg(
        long,
        env = "WORMATION_KAFKA_SECURITY_PROTOCOL",
        default_value = "plaintext"
    )]
    pub(crate) kafka_security_protocol: Protocol,
    #[arg(long, env = "WORMATION_KAFKA_SASL_MECHANISM", default_value = "plain")]
    pub(crate) kafka_sasl_mechanism: Mechanism,
    #[arg(long, env = "WORMATION_KAFKA_SASL_USERNAME")]
    pub(crate) kafka_sasl_username: Option<String>,
    #[arg(long, env = "WORMATION_KAFKA_SASL_PASSWORD", hide_env_values = true)]
    pub(crate) kafka_sasl_password: Option<String>,
    #[arg(long, env = "WORMATION_KAFKA_CA_FILE")]
    pub(crate) kafka_ca_file: Option<PathBuf>,
    #[arg(long,env="WORMATION_KAFKA_PARTITIONS",default_value_t=16,value_parser=clap::value_parser!(i32).range(1..=1024))]
    pub(crate) kafka_partitions: i32,
    #[arg(
        long,
        env = "WORMATION_KAFKA_PARTITION_STRATEGY",
        default_value = "tenant"
    )]
    pub(crate) kafka_partition_strategy: Strategy,
    #[arg(long, env = "WORMATION_QUEUE_OUTBOX_POLL_MS", default_value_t = 100)]
    pub(crate) queue_outbox_poll_ms: u64,
    #[arg(long, env = "WORMATION_QUEUE_OUTBOX_BATCH_SIZE", default_value_t = 500)]
    pub(crate) queue_outbox_batch_size: i64,
}
impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("queue", &self.queue_backend)
            .field("events", &self.events())
            .finish_non_exhaustive()
    }
}
fn local(host: &str) -> bool {
    host == "localhost"
        || host
            .trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}
impl Config {
    pub fn events(&self) -> Kind {
        match self.event_bus.as_str() {
            "redis" => Kind::Redis,
            "kafka" => Kind::Kafka,
            "postgres" => Kind::Postgres,
            _ => self.queue_backend,
        }
    }
    pub fn identity(&self, kind: Kind) -> String {
        match kind {
            Kind::Postgres => "postgres".into(),
            Kind::Redis => format!("redis:{}", self.redis_prefix),
            Kind::Kafka => format!("kafka:{}", self.kafka_topic_prefix),
        }
    }
    pub fn validate(&mut self) -> Result<()> {
        self.redis_lease_secs = self.redis_lease_secs.clamp(10, 300);
        self.queue_outbox_poll_ms = self.queue_outbox_poll_ms.clamp(20, 5000);
        self.queue_outbox_batch_size = self.queue_outbox_batch_size.clamp(10, 5000);
        for prefix in [&self.redis_prefix, &self.kafka_topic_prefix] {
            ensure!(
                (1..=128).contains(&prefix.len())
                    && prefix
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
                "invalid broker namespace"
            );
        }
        let used = [self.queue_backend, self.events()];
        if used.contains(&Kind::Redis) {
            let raw = self
                .redis_url
                .as_deref()
                .context("WORMATION_REDIS_URL required")?;
            let u = url::Url::parse(raw).context("invalid Redis URL")?;
            ensure!(
                matches!(u.scheme(), "redis" | "rediss")
                    && u.host().is_some()
                    && u.fragment().is_none(),
                "expected redis:// or rediss:// endpoint"
            );
            if u.scheme() == "redis" && !local(u.host_str().unwrap_or_default()) {
                tracing::warn!("Redis transport is unencrypted");
            }
        }
        if used.contains(&Kind::Kafka) {
            ensure!(
                !self.kafka_brokers.is_empty(),
                "WORMATION_KAFKA_BROKERS required"
            );
            for broker in &self.kafka_brokers {
                let u =
                    url::Url::parse(&format!("tcp://{broker}")).context("invalid Kafka broker")?;
                ensure!(
                    u.host().is_some()
                        && u.port().is_some()
                        && !broker.contains(['@', '/', '?', '#']),
                    "expected Kafka host:port"
                );
                if matches!(
                    self.kafka_security_protocol,
                    Protocol::Plaintext | Protocol::SaslPlaintext
                ) && !local(u.host_str().unwrap_or_default())
                {
                    tracing::warn!("Kafka transport is unencrypted");
                }
            }
            if matches!(
                self.kafka_security_protocol,
                Protocol::SaslPlaintext | Protocol::SaslSsl
            ) {
                ensure!(
                    [&self.kafka_sasl_username, &self.kafka_sasl_password]
                        .iter()
                        .all(|v| v.as_ref().is_some_and(|s| !s.is_empty())),
                    "Kafka SASL requires username and password"
                );
            }
        }
        Ok(())
    }
}
