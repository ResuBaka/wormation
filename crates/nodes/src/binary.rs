use std::fmt::Debug;

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::{TryStreamExt, stream::BoxStream};
use serde::Serialize;
use uuid::Uuid;

pub type ByteStream = BoxStream<'static, Result<Bytes, String>>;

pub(crate) async fn read_bounded(
    size: i64,
    mut chunks: ByteStream,
    limit: usize,
    message: &str,
) -> Result<Vec<u8>, String> {
    let size = usize::try_from(size).map_err(|_| message)?;
    if size > limit {
        return Err(message.into());
    }
    let mut bytes = Vec::with_capacity(size);
    while let Some(chunk) = chunks.try_next().await? {
        if chunk.len() > limit - bytes.len() {
            return Err(message.into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[derive(Serialize)]
pub struct BinaryReference {
    pub id: Uuid,
    pub size: i64,
}

/// Run-scoped files owned by a tenant. Readers may consume a reference
/// from an earlier run in the same tenant, for example on resume.
#[async_trait]
pub trait BinaryStore: Debug + Send + Sync {
    async fn read(&self, tenant: Uuid, id: Uuid) -> Result<(i64, ByteStream), String>;

    async fn read_in_run(
        &self,
        tenant: Uuid,
        run: Uuid,
        id: Uuid,
    ) -> Result<(i64, ByteStream), String>;

    async fn write(
        &self,
        tenant: Uuid,
        run: Uuid,
        content_length: Option<u64>,
        source: ByteStream,
    ) -> Result<BinaryReference, String>;
}
