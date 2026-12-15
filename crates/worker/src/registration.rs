use std::time::Duration;

use tokio::time::{MissedTickBehavior, interval, timeout};
use tokio_util::sync::CancellationToken;
use wormation_db::{PgPool, Uuid, workers};

pub async fn report(
    pool: PgPool,
    instance_id: Uuid,
    worker_id: String,
    backend: String,
    credential_key_id: String,
    shutdown: CancellationToken,
    mut capabilities: Vec<String>,
) {
    capabilities.push(workers::PLUGIN_CREDENTIALS.into());
    capabilities.push(workers::PLUGIN_REUSE.into());
    capabilities.sort_unstable();
    let version = env!("CARGO_PKG_VERSION");
    let build_commit = option_env!("WORMATION_COMPILED_COMMIT");
    let query_timeout = Duration::from_secs(3);
    let mut tick = interval(Duration::from_secs(10));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => break,
            _ = tick.tick() => {}
        }
        let report = workers::heartbeat(
            &pool,
            instance_id,
            &worker_id,
            version,
            build_commit,
            &credential_key_id,
            Some((&backend, "postgres")),
        );
        match timeout(query_timeout, report).await {
            Ok(Ok(())) => {
                if let Err(error) =
                    workers::report_capabilities(&pool, instance_id, &capabilities).await
                {
                    tracing::warn!(%error, %worker_id, "could not report node capabilities");
                }
            }
            Ok(Err(error)) => {
                tracing::warn!(%error, %worker_id, "could not report worker heartbeat")
            }
            Err(_) => tracing::warn!(%worker_id, "worker heartbeat timed out"),
        }
    }

    match timeout(query_timeout, workers::stop(&pool, instance_id)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::warn!(%error, %worker_id, "could not mark worker offline"),
        Err(_) => tracing::warn!(%worker_id, "marking worker offline timed out"),
    }
}
