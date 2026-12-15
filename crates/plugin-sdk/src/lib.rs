//! SDK for custom Wormation nodes compiled to WASM components.
//!
//! The contract is `wit/node.wit` (world `plugin`). Plugin authors generate
//! guest bindings from it (e.g. with `wit-bindgen`); the worker hosts the
//! component with wasmtime and adapts it to `wormation_nodes::Node`.

/// Path of the WIT package, relative to this crate.
pub const WIT_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/wit");

#[cfg(feature = "guest")]
pub mod guest {
    wit_bindgen::generate!({
        path: "wit",
        world: "plugin",
        pub_export_macro: true,
        generate_all,
    });

    pub use wormation::node::types::{Context, Descriptor, NodeError, NodeResult, PortItems};

    /// Optional telemetry v1. Older hosts treat these as trace-level logs.
    pub mod telemetry {
        use super::wormation::node::host::{LogLevel, log};

        fn emit(event: &str) {
            log(LogLevel::Trace, &format!("wormation:telemetry@1 {event}"));
        }

        pub fn fallback() {
            emit("fallback");
        }
        pub fn batch() {
            emit("batch");
        }
        pub fn once() {
            emit("once");
        }

        /// A bounded vocabulary keeps workflow values out of span names.
        pub enum Phase {
            Validate,
            Prepare,
            Transform,
            Decode,
            Serialize,
        }

        #[must_use]
        pub struct PhaseGuard(());

        /// Start one phase within the current item or operation. Do not nest phases.
        pub fn phase(phase: Phase) -> PhaseGuard {
            emit(match phase {
                Phase::Validate => "validate",
                Phase::Prepare => "prepare",
                Phase::Transform => "transform",
                Phase::Decode => "decode",
                Phase::Serialize => "serialize",
            });
            PhaseGuard(())
        }

        impl Drop for PhaseGuard {
            fn drop(&mut self) {
                emit("phase-end");
            }
        }

        #[must_use]
        pub struct Item(());
        pub fn item() -> Item {
            emit("item");
            Item(())
        }
        impl Drop for Item {
            fn drop(&mut self) {
                emit("end");
            }
        }
    }

    pub fn parse_config(ctx: &Context) -> Result<serde_json::Value, NodeError> {
        serde_json::from_str(&ctx.config).map_err(|error| NodeError::Config(error.to_string()))
    }

    pub fn main(items: Vec<serde_json::Value>) -> Result<NodeResult, NodeError> {
        let items = serde_json::to_string(&items)
            .map_err(|error| NodeError::Execution(error.to_string()))?;
        Ok(NodeResult::Output(vec![PortItems {
            port: "main".into(),
            items,
        }]))
    }
}
