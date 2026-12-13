#!/usr/bin/env bash
# From the repository root: bash crates/mcp/tests/sdk-matrix.sh
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/src"
cp crates/mcp/tests/fixtures/sdk-client.rs "$tmp/src/main.rs"
for version in 1.0.0 1.8.0 2.0.0; do
  cat > "$tmp/Cargo.toml" <<EOF
[package]
name = "sdk-probe"
version = "$version"
edition = "2024"
[dependencies]
rmcp = { version = "=$version", features = ["client","transport-streamable-http-client-reqwest"] }
tokio = { version = "1", features = ["macros","rt-multi-thread"] }
reqwest = { version = "0.13", default-features = false }
EOF
  cargo build --quiet --manifest-path "$tmp/Cargo.toml" --target-dir "$tmp/target"
  cp "$tmp/target/debug/sdk-probe" "$tmp/$version"
done
WORMATION_TEST_MCP_CLIENTS="$tmp" just --command cargo test -q -p wormation-mcp --test http workflow_endpoints_use -- --ignored --nocapture
