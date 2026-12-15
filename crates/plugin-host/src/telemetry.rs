use serde_json::Value;
use std::sync::LazyLock;
use tracing::Span;

static ITEMS: LazyLock<bool> =
    LazyLock::new(|| std::env::var("WORMATION_PLUGIN_ITEM_SPANS").is_ok_and(|v| v == "true"));

// Use only fixed options from the installed descriptor, never arbitrary config.
pub fn operation(schema: &Value, config: &Value) -> String {
    let Some(field) = schema["fields"].as_array().and_then(|fields| {
        fields
            .iter()
            .find(|f| f["name"] == "operation" && f["type"] == "select")
    }) else {
        return "other".into();
    };
    let selected = config.get("operation").unwrap_or(&field["default"]);
    field["options"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|o| &o["value"] == selected)
        .and_then(|o| o["value"].as_str())
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 64
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
        .unwrap_or("other")
        .to_owned()
}

#[derive(Default)]
pub struct Events {
    phase: Option<Span>,
    item: Option<Span>,
    messages: u8,
    pub fallbacks: u8,
    pub items: u8,
}

impl Events {
    pub fn current(&self) -> Option<&Span> {
        self.phase.as_ref().or(self.item.as_ref())
    }

    pub fn accept(&mut self, message: &str) {
        if matches!(message, "end" | "item" | "phase-end") {
            self.phase = None;
        }
        if self.messages >= 64 || message.len() > 64 {
            if message == "end" {
                self.item = None;
            }
            return;
        }
        self.messages += 1;
        let parent = Span::current();
        match message {
            "end" => self.item = None,
            "validate" | "prepare" | "transform" | "decode" | "serialize" => {
                let _item = self.item.as_ref().map(Span::enter);
                self.phase = Some(tracing::info_span!(target: "wormation", "plugin.phase",
                    wormation.plugin.phase = message));
            }
            "item" => {
                self.items += 1;
                if *ITEMS {
                    self.item = Some(
                        tracing::info_span!(target: "wormation", "plugin.item", wormation.plugin.item.index = self.items - 1),
                    );
                }
            }
            "fallback" => {
                self.fallbacks += 1;
                tracing::debug!("plugin fallback");
            }
            "paas" | "saas" => {
                parent.record("wormation.plugin.platform", message);
            }
            "batch" => {
                parent.record("wormation.plugin.batch", true);
            }
            "once" => {
                parent.record("wormation.plugin.execute_once", true);
            }
            _ => {}
        }
    }
}

#[test]
fn malformed_events_and_excess_messages_are_ignored() {
    let mut events = Events::default();
    events.accept("fallback secret");
    events.accept("item unknown");
    events.accept("item");
    for _ in 0..100 {
        events.accept("fallback");
    }
    events.accept("end");
    assert_eq!(events.items, 1);
    assert_eq!(events.fallbacks, 61);
    assert!(events.item.is_none());
}

#[test]
fn operation_requires_a_static_option() {
    use serde_json::json;
    let schema = json!({"fields":[{"name":"operation","type":"select","default":"product.list",
        "options":[{"value":"product.list"},{"value":"order.get"}]}]});
    assert_eq!(operation(&schema, &json!({})), "product.list");
    assert_eq!(
        operation(&schema, &json!({"operation":"order.get"})),
        "order.get"
    );
    assert_eq!(operation(&schema, &json!({"operation":"secret"})), "other");
}
