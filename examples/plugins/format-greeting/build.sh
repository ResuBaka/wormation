#!/bin/sh
set -eu
cd "$(dirname "$0")"
for variant in default compound unknown malformed reserved duplicate; do
    features=""
    if [ "$variant" != default ]; then features="$variant"; fi
    cargo build --locked --release --target-dir target --target wasm32-unknown-unknown --features "$features"
    wasm-tools component new target/wasm32-unknown-unknown/release/format_greeting.wasm -o "target/$variant.wasm"
done
