#!/usr/bin/env bash
set -euo pipefail

# Simple end-to-end smoke test for Web + MCP webhook integration.
# - Starts web server on 127.0.0.1:8081 with temp JSONL stores
# - Posts an arch graph, checks persisted file
# - Submits a scan, checks results endpoint
# Requires: cargo, bash, curl, jq

ROOT="${ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
ADDR="${ADDR:-127.0.0.1:8081}"
TMP_DIR="$(mktemp -d)"
SCAN_STORE="$TMP_DIR/scan.jsonl"
ARCH_STORE="$TMP_DIR/arch.jsonl"

cleanup() {
  if [[ -n "${WEB_PID:-}" ]]; then
    kill "$WEB_PID" 2>/dev/null || true
    wait "$WEB_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP_DIR"
}
trap cleanup EXIT

echo "[1/4] start web server at $ADDR"
SCAN_STORE_PATH="$SCAN_STORE" ARCH_STORE_PATH="$ARCH_STORE" cargo run -p gitai-cli -- web --addr "$ADDR" >/tmp/gitai-web.log 2>&1 &
WEB_PID=$!
sleep 2

echo "[2/4] health check"
curl -s "http://$ADDR/health" | jq .

echo "[3/4] post architecture graph via webhook"
ARCH_WEBHOOK_URL="http://$ADDR/arch/graph" \
cargo run -p gitai-cli -- mcp --once <<'EOF' >/tmp/gitai-mcp.log 2>&1
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","clientInfo":{"name":"SmokeTest"}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"architecture_graph","arguments":{"edges":[{"from":"A","to":"B"},{"from":"B","to":"C"}]}}}
EOF

echo "arch store content:"
cat "$ARCH_STORE" || true

echo "[4/4] submit scan and read results"
curl -s -X POST -H "content-type: application/json" \
  -d '{"code":"let password = \"123\"; // TODO","path":"examples/demo.rs"}' \
  "http://$ADDR/scan/submit" | jq .

echo "latest results:"
curl -s "http://$ADDR/scan/results?limit=5" | jq .

echo "Done. Web log: /tmp/gitai-web.log; MCP log: /tmp/gitai-mcp.log"
