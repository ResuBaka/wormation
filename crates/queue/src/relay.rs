use super::*;
use wormation_db::maintenance::{self, Task};

impl Runtime {
    pub(crate) async fn configure(&self, pool: &PgPool) -> Result<()> {
        let mut tx = pool.begin().await?;
        let queue = self.config.identity(self.queue.kind());
        let events = self.config.identity(self.events.kind());
        let (old, old_events): (String, String) =
            sqlx::query_as("SELECT queue_backend,event_bus FROM queue_runtime_config FOR UPDATE")
                .fetch_one(&mut *tx)
                .await?;
        let external = self.queue.kind() != Kind::Postgres;
        if old != queue || old_events != events {
            sqlx::query(
                "UPDATE queue_runtime_config SET queue_backend=$1,event_bus=$2,use_outbox=$3,
                suppress_pg_notify_queue=$3,suppress_pg_notify_events=$4",
            )
            .bind(&queue)
            .bind(&events)
            .bind(external)
            .bind(self.events.kind() != Kind::Postgres)
            .execute(&mut *tx)
            .await?;
            if old != queue {
                sqlx::query("DELETE FROM run_dispatch_outbox")
                    .execute(&mut *tx)
                    .await?;
                if external {
                    sqlx::query("INSERT INTO run_dispatch_outbox(tenant_id,run_id,flow_id,priority,run_after,admission_key,admission_order)
                        SELECT tenant_id,id,flow_id,priority,CASE WHEN awaiting_node IS NOT NULL THEN now() ELSE run_after END,admission_key,admission_order
                        FROM runs WHERE status IN ('queued','waiting') AND (isfinite(run_after) OR awaiting_node IS NOT NULL)
                        ORDER BY admission_order NULLS LAST,run_after,id").execute(&mut *tx).await?;
                }
            }
            if old_events != events {
                sqlx::query("DELETE FROM run_event_outbox")
                    .execute(&mut *tx)
                    .await?;
            }
        }
        tx.commit().await?;
        // Independent transactions and retry loops: a failed event bus must
        // never delay dispatch, or vice versa.
        for (events, kind) in [(false, self.queue.kind()), (true, self.events.kind())] {
            if kind == Kind::Postgres {
                continue;
            }
            let runtime = self.clone();
            let pool = pool.clone();
            tokio::spawn(async move {
                let poll = Duration::from_millis(runtime.config.queue_outbox_poll_ms);
                while !pool.is_closed() {
                    match tokio::time::timeout(Duration::from_secs(5), runtime.relay(&pool, events))
                        .await
                    {
                        Ok(Ok(true)) => continue,
                        Ok(Ok(false)) => tokio::select! {
                            _=tokio::time::sleep(poll)=>{},
                            _=runtime.wake.notified(), if !events || runtime.queue.kind()==Kind::Postgres=>{},
                        },
                        _ => {
                            tracing::warn!("queue relay failed; retrying unacknowledged batch");
                            wormation_observability::metrics::PUBLISH_ERRORS
                                .with_label_values(&[kind.name()])
                                .inc();
                            tokio::time::sleep(Duration::from_secs(1)).await;
                        }
                    }
                }
            });
        }
        Ok(())
    }

    async fn relay(&self, pool: &PgPool, events: bool) -> Result<bool> {
        let mut tx = pool.begin().await?;
        let task = if events {
            Task::EventOutboxRelay
        } else {
            Task::QueueOutboxRelay
        };
        if !maintenance::try_lock(&mut tx, task).await? {
            return Ok(false);
        }
        let current: bool = sqlx::query_scalar(
            "SELECT queue_backend=$1 AND event_bus=$2 FROM queue_runtime_config FOR SHARE",
        )
        .bind(self.config.identity(self.queue.kind()))
        .bind(self.config.identity(self.events.kind()))
        .fetch_one(&mut *tx)
        .await?;
        if !current {
            return Ok(false);
        }
        let limit = self.config.queue_outbox_batch_size;
        let mut more = false;
        if !events {
            // Interleave tenants before publishing so even a shared Kafka
            // partition cannot bury a quiet tenant behind an entire burst.
            let batch:Vec<DispatchEnvelope>=sqlx::query_as(
                "WITH candidates AS MATERIALIZED (
                    SELECT * FROM run_dispatch_outbox WHERE run_after<=now() OR $2
                    ORDER BY seq LIMIT ($1::bigint*2)
                 ), picked AS (
                    SELECT *,row_number() OVER (PARTITION BY tenant_id ORDER BY priority,seq) AS turn
                      FROM candidates
                 )
                 SELECT o.seq,o.tenant_id,o.run_id,o.flow_id,o.priority,o.run_after,
                        encode(o.admission_key,'hex') AS admission_key,o.admission_order,
                        t.max_concurrent_runs AS tenant_max_concurrent,
                        (coalesce(p.settings,f.settings)->>'max_concurrent_runs')::integer AS flow_max_concurrent
                 FROM picked o
                 LEFT JOIN tenant_settings t ON t.tenant_id=o.tenant_id
                 LEFT JOIN flows f ON f.tenant_id=o.tenant_id AND f.id=o.flow_id
                 LEFT JOIN flow_versions p ON p.tenant_id=f.tenant_id AND p.flow_id=f.id AND p.version=f.published_version
                 ORDER BY o.turn,o.seq LIMIT $1")
                .bind(limit).bind(self.queue.kind()==Kind::Redis).fetch_all(&mut *tx).await?;
            if !batch.is_empty() {
                self.queue.publish(&batch).await?;
                let seq: Vec<_> = batch.iter().map(|e| e.seq).collect();
                sqlx::query("DELETE FROM run_dispatch_outbox WHERE seq=ANY($1)")
                    .bind(seq)
                    .execute(&mut *tx)
                    .await?;
                more = batch.len() == limit as usize;
            }
        } else {
            let batch: Vec<(i64, Uuid)> =
                sqlx::query_as("SELECT seq,run_id FROM run_event_outbox ORDER BY seq LIMIT $1")
                    .bind(limit)
                    .fetch_all(&mut *tx)
                    .await?;
            if !batch.is_empty() {
                more |= batch.len() == limit as usize;
                let (seq, ids): (Vec<_>, Vec<_>) = batch.into_iter().unzip();
                self.events.publish(&ids).await?;
                sqlx::query("DELETE FROM run_event_outbox WHERE seq=ANY($1)")
                    .bind(seq)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        tx.commit().await?;
        Ok(more)
    }
}
