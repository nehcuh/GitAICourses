#!/usr/bin/env bash
set -euo pipefail

# Simple end-to-end smoke test for Web + MCP webhook integration.
# - Starts web server on 127.0.0.1:8081 with temp JSONL stores
# - Calls MCP tools (architecture_graph, scan_opengrep) and checks Web endpoints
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
coproc MCP {
  ARCH_WEBHOOK_URL="http://$ADDR/arch/graph" \
  SCAN_WEBHOOK_URL="http://$ADDR/scan/ingest" \
  cargo run -p gitai-cli -- mcp 2>/tmp/gitai-mcp.log
}
MCP_PID=$!

send() { printf '%s\n' "$1" >&"${MCP[1]}"; }
recv() { IFS= read -r line <&"${MCP[0]}"; echo "$line"; }

send '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","clientInfo":{"name":"SmokeTest"}}}'
recv | jq .

send '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"architecture_graph","arguments":{"edges":[{"from":"A","to":"B"},{"from":"B","to":"C"}]}}}'
recv | jq .

send '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"scan_opengrep","arguments":{"code":"let password = \"123\"; // TODO","path":"examples/demo.rs"}}}'
recv | jq .

kill "$MCP_PID" 2>/dev/null || true
wait "$MCP_PID" 2>/dev/null || true

echo "arch store content:"
cat "$ARCH_STORE" || true

echo "[4/4] read scan results"
echo "latest results:"
curl -s "http://$ADDR/scan/results?limit=5" | jq .

echo "Done. Web log: /tmp/gitai-web.log; MCP log: /tmp/gitai-mcp.log"
