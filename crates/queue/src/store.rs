use async_trait::async_trait;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use wormation_db::{
    PgPool, Result, Uuid,
    queue::{self, BatchWindow, Claim, InputBatch, NodeCompletion},
};
use wormation_engine::Edge;

#[async_trait]
pub trait ExecutionPayloadStore: Send + Sync {
    fn kind(&self) -> &'static str;
    async fn put_node_outputs(
        &self,
        claim: Claim,
        node: &str,
        completion: NodeCompletion<'_>,
    ) -> Result<()>;
    async fn read_inputs(
        &self,
        tenant: Uuid,
        run: Uuid,
        edges: &[&Edge],
    ) -> Result<BTreeMap<String, Vec<Value>>>;
    async fn read_input_batch(
        &self,
        tenant: Uuid,
        run: Uuid,
        edges: &[&Edge],
        window: BatchWindow,
    ) -> Result<InputBatch>;
    async fn read_port(
        &self,
        tenant: Uuid,
        run: Uuid,
        node: &str,
        port: &str,
    ) -> Result<Vec<Value>>;
    async fn node_output_sizes(&self, tenant: Uuid, run: Uuid) -> Result<HashMap<String, i64>>;
}

pub struct PostgresExecutionStore<'a>(pub &'a PgPool);
#[async_trait]
impl ExecutionPayloadStore for PostgresExecutionStore<'_> {
    fn kind(&self) -> &'static str {
        "postgres"
    }
    async fn put_node_outputs(
        &self,
        claim: Claim,
        node: &str,
        completion: NodeCompletion<'_>,
    ) -> Result<()> {
        queue::node_succeeded(self.0, claim, node, completion).await
    }
    async fn read_inputs(
        &self,
        tenant: Uuid,
        run: Uuid,
        edges: &[&Edge],
    ) -> Result<BTreeMap<String, Vec<Value>>> {
        queue::input_items(self.0, tenant, run, edges).await
    }
    async fn read_input_batch(
        &self,
        tenant: Uuid,
        run: Uuid,
        edges: &[&Edge],
        window: BatchWindow,
    ) -> Result<InputBatch> {
        queue::input_batch(self.0, tenant, run, edges, window).await
    }
    async fn read_port(
        &self,
        tenant: Uuid,
        run: Uuid,
        node: &str,
        port: &str,
    ) -> Result<Vec<Value>> {
        queue::port_items(self.0, tenant, run, node, port).await
    }
    async fn node_output_sizes(&self, tenant: Uuid, run: Uuid) -> Result<HashMap<String, i64>> {
        queue::node_output_sizes(self.0, tenant, run).await
    }
}
