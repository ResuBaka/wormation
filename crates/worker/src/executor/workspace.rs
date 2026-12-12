use chrono::{DateTime, Utc};
use serde_json::json;
use wormation_db::{queue, workspace as store};
use wormation_engine::{Node, NodeCatalog, workspace::Action};
use wormation_nodes::{ItemParents, MAIN, PortItems, PortParents};

use super::{Execution, Outcome, RUN_TIMEOUT, Step, expired, lineage, trace, wait_until};

impl Execution<'_> {
    pub(super) async fn execute_workspace(
        &self,
        node: &Node,
        action: Action,
        inputs_lineage: &lineage::InputLineage,
        deadline: Option<DateTime<Utc>>,
        trace: &mut trace::Capture<'_>,
    ) -> anyhow::Result<Step> {
        let timeout = || {
            Step::Failed(
                if expired(self.deadline) {
                    RUN_TIMEOUT
                } else {
                    "node exceeded its timeout"
                }
                .into(),
            )
        };
        let glob = matches!(action, Action::Glob(_));
        let start = trace.begin();
        let mut tx = self.pool.begin().await?;
        let result = tokio::select! {
            biased;
            result = self.wait_for_cancel() => {
                result?;
                trace.interrupt(start);
                return Ok(Step::Halt(Outcome::Cancelled));
            }
            _ = wait_until(deadline) => {
                trace.interrupt(start);
                return Ok(timeout());
            }
            result = store::apply(&mut tx, self.tenant, self.claim, action) => result
        };
        trace.end("workspace_files", start);
        let files = match result {
            Ok(Some(files)) => files,
            Ok(None) => return Ok(Step::Halt(Outcome::Cancelled)),
            Err(error) => return Ok(Step::Failed(error.to_string())),
        };
        let mut items = Vec::with_capacity(files.len());
        let mut parents = PortParents::new();
        for (index, file) in files {
            if !inputs_lineage.is_empty() {
                parents
                    .entry(MAIN.into())
                    .or_default()
                    .push(ItemParents::One((0, index)));
            }
            let item = if glob {
                json!({"path": file.path, "size": file.size})
            } else {
                json!({"path": file.path, "binary": {"id": file.id, "size": file.size}})
            };
            items.push(item);
        }
        if items.is_empty() && node.settings.emit_empty_success {
            items.push(json!({}));
        }
        let output = PortItems::from([(MAIN.into(), items)]);
        let ancestry = match lineage::serialize(
            inputs_lineage,
            &self.registry.input_ports(node),
            &output,
            parents,
            self.limits.max_node_output_bytes,
        ) {
            Ok(ancestry) => ancestry,
            Err(error) => return Ok(Step::Failed(error.to_string())),
        };
        if expired(deadline) {
            return Ok(timeout());
        }
        self.store_output(
            node,
            output,
            ancestry,
            queue::NodeCompletion::default(),
            trace,
            Some(tx),
        )
        .await
    }
}
