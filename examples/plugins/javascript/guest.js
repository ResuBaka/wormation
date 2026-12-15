function descriptors() {
  return [{
    kind: "example.javascript",
    displayName: "JavaScript plugin example",
    category: "Examples",
    description: "Adds a greeting to incoming items.",
    icon: "message-square",
    inputs: ["main"],
    outputs: ["main"],
    dynamicOutputs: false,
    configSchema: JSON.stringify({ fields: [
      { name: "greeting", label: "Greeting", type: "string", default: "Hello" },
    ] }),
  }];
}

function execute(_kind, context) {
  const { greeting = "Hello" } = JSON.parse(context.config);
  if (typeof greeting !== "string") {
    throw { tag: "config", val: "greeting must be a string" };
  }
  const main = context.inputs.find(({ port }) => port === "main");
  const items = JSON.parse(main?.items ?? "[]");
  return {
    tag: "output",
    val: [{ port: "main", items: JSON.stringify(items.map(item => ({
      ...item, message: `${greeting} ${typeof item.name === "string" ? item.name : "world"}`,
    }))) }],
  };
}

export const node = { descriptors, outputPorts: () => ["main"], execute };
