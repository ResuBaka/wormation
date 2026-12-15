use serde_json::{Value, json};
use wormation_plugin_sdk::guest::{self, Context, Descriptor, NodeError, NodeResult};

struct FormatGreeting;

impl guest::exports::rustmation::node::node::Guest for FormatGreeting {
    fn descriptors() -> Vec<Descriptor> {
        let mut fields = vec![
            json!({"name":"mode", "label":"Greeting mode", "type":"select", "default":"standard",
                "options":[{"value":"standard","label":"Standard"},{"value":"custom","label":"Custom"}]}),
            json!({"name":"prefix","label":"Custom prefix","type":"string",
                "showIf":{"mode":["custom"]}}),
            json!({"name":"uppercase","label":"Uppercase","type":"boolean","default":false}),
        ];
        if cfg!(feature = "compound") {
            fields.push(json!({"name":"extras","label":"Extra values","type":"keyValue"}));
        }
        if cfg!(feature = "unknown") {
            fields.push(json!({"name":"color","label":"Guest color","type":"guestColor"}));
        }
        if cfg!(feature = "malformed") {
            fields.push(Value::Null);
        }
        let descriptor = Descriptor {
            kind: if cfg!(feature = "reserved") {
                "core.format"
            } else {
                "example.format"
            }
            .into(),
            display_name: "Format greeting".into(),
            category: "Examples".into(),
            description: "Format a greeting using host-rendered controls.".into(),
            icon: "message-square".into(),
            inputs: vec!["main".into()],
            outputs: vec!["main".into()],
            dynamic_outputs: false,
            config_schema: json!({"fields":fields}).to_string(),
        };
        if cfg!(feature = "duplicate") {
            vec![descriptor.clone(), descriptor]
        } else {
            vec![descriptor]
        }
    }

    fn output_ports(_: String, _: String) -> Vec<String> {
        vec!["main".into()]
    }

    fn execute(_: String, ctx: Context) -> Result<NodeResult, NodeError> {
        let config = guest::parse_config(&ctx)?;
        let prefix = match config.get("mode").map(Value::as_str) {
            None | Some(Some("standard")) => "Hello",
            Some(Some("custom")) => config["prefix"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| NodeError::Config("Custom prefix is required".into()))?,
            _ => return Err(NodeError::Config("Unknown greeting mode".into())),
        };
        let uppercase = match config.get("uppercase") {
            None => false,
            Some(Value::Bool(value)) => *value,
            _ => return Err(NodeError::Config("Uppercase must be boolean".into())),
        };
        let Some(main) = ctx.inputs.iter().find(|port| port.port == "main") else {
            return guest::main(vec![]);
        };
        let mut items: Vec<Value> = serde_json::from_str(&main.items)
            .map_err(|error| NodeError::Execution(error.to_string()))?;
        for item in &mut items {
            let name = item["name"].as_str().unwrap_or("world");
            let message = format!("{prefix} {name}");
            item["message"] = Value::String(if uppercase {
                message.to_uppercase()
            } else {
                message
            });
            if cfg!(feature = "compound") {
                item["extras"] = config["extras"].clone();
            }
        }
        guest::main(items)
    }
}

guest::export!(FormatGreeting with_types_in guest);
