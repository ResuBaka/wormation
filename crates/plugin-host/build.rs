use std::{env, fs, path::PathBuf};

fn main() {
    // Both namespaces have the same 0.2 ABI. Generate the old export lookups
    // from the same contract, sharing the current Rust types and host methods.
    let path = "../plugin-sdk/wit/node.wit";
    println!("cargo:rerun-if-changed={path}");
    let wit = fs::read_to_string(path).unwrap().replacen(
        "package wormation:node@0.2.0;",
        "package rustmation:node@0.2.0;",
        1,
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(
        out.join("legacy.rs"),
        format!(
            r#"
        wasmtime::component::bindgen!({{
            inline: {wit:?},
            world: "plugin",
            with: {{
                "rustmation:node/types": crate::wormation::node::types,
                "rustmation:node/host": crate::wormation::node::host,
            }},
        }});
    "#
        ),
    )
    .unwrap();
}
