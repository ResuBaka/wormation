use serde_json::Value;
use tokio::sync::Semaphore;

static SLOTS: Semaphore = Semaphore::const_new(4);

/// Preview resolved text only. No run, credentials or expression context is loaded.
pub async fn preview(config: Value, text: String) -> Result<Value, String> {
    let permit = SLOTS
        .try_acquire()
        .map_err(|_| "document preview busy; retry")?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        wormation_nodes::preview_document(&config, &text)
    })
    .await
    .map_err(|_| "document preview failed")?
}
