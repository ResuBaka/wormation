//! Status-only wakeups. Consumers always re-read authorized state from PostgreSQL.
use std::sync::Arc;
use tokio::sync::broadcast;
use wormation_db::{PgPool, Uuid};
use wormation_queue::{PostgresEventBus, RunEventBus, Runtime};

#[derive(Clone)]
pub struct RunEvents {
    bus: Arc<dyn RunEventBus>,
    runtime: Option<Runtime>,
}

impl RunEvents {
    pub fn start(pool: PgPool) -> Self {
        Self {
            bus: PostgresEventBus::start(pool),
            runtime: None,
        }
    }
    pub fn configured(runtime: Runtime) -> Self {
        Self {
            bus: runtime.events.clone(),
            runtime: Some(runtime),
        }
    }
    pub fn subscribe(&self) -> broadcast::Receiver<Uuid> {
        self.bus.subscribe()
    }
    pub fn wake_relay(&self) {
        if let Some(runtime) = &self.runtime {
            runtime.wake_relay();
        }
    }
    pub async fn healthy(&self, pool: &PgPool) -> bool {
        match &self.runtime {
            Some(runtime) => runtime.health(pool).await.is_ok(),
            None => self.bus.health().await.is_ok(),
        }
    }
}
