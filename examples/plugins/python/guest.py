import json

from componentize_py_types import Err
from wit.exports.rustmation.node_v0_2 import node
from wit.imports.rustmation.node_v0_2.types import Descriptor, NodeError_Config, NodeResult_Output, PortItems


@node.guest
class Greeting:
    def descriptors(self):
        return [
            Descriptor(
                kind="example.python",
                display_name="Python plugin example",
                category="Examples",
                description="Adds a greeting to incoming items.",
                icon="message-square",
                inputs=["main"],
                outputs=["main"],
                dynamic_outputs=False,
                config_schema=json.dumps({"fields": [
                    {"name": "greeting", "label": "Greeting", "type": "string", "default": "Hello"},
                ]}),
            )
        ]

    def output_ports(self, kind, config):
        return ["main"]

    def execute(self, kind, context):
        main = next((entry.items for entry in context.inputs if entry.port == "main"), "[]")
        greeting = json.loads(context.config).get("greeting", "Hello")
        if not isinstance(greeting, str):
            raise Err(NodeError_Config("greeting must be a string"))
        items = json.loads(main)
        for item in items:
            name = item.get("name")
            item["message"] = f"{greeting} {name if isinstance(name, str) else 'world'}"
        return NodeResult_Output([PortItems("main", json.dumps(items))])
