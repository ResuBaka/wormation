#!/usr/bin/env bash
# Requires the dev Postgres from just dev-deps and DATABASE_URL.
set -euo pipefail
compose=(docker compose -p "wormation-brokers-$$" -f bench/compose.yml -f bench/broker-tests.yml --profile valkey --profile kafka)
cleanup() {
  "${compose[@]}" unpause valkey kafka >/dev/null 2>&1 || true
  "${compose[@]}" down -v
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
"${compose[@]}" up -d --wait valkey kafka
export WORMATION_REDIS_URL="redis://127.0.0.1:${TEST_VALKEY_PORT:-16379}"
export WORMATION_KAFKA_BROKERS="127.0.0.1:${TEST_KAFKA_PORT:-19092}"
export TEST_QUEUE_VALKEY=1 TEST_QUEUE_KAFKA=1
export TEST_QUEUE_PROJECT="wormation-brokers-$$"
cargo test --locked -p wormation-queue --test conformance -- --include-ignored
