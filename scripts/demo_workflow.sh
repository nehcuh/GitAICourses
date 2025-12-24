#!/usr/bin/env bash
set -euo pipefail

# demo: git diff -> architecture_summary -> scan_opengrep -> fetch scan results
# prerequisites: gitai-cli built, web running (or use curl to start)

ROOT="${ROOT:-$(pwd)}"
MCP_BIN="${MCP_BIN:-$ROOT/target/debug/gitai-cli}"
WEB_ADDR="${WEB_ADDR:-127.0.0.1:8080}"
AUTH_TOKEN="${AUTH_TOKEN:-}"

echo "[0/4] setup environment (check opengrep & rules)"
$MCP_BIN setup

echo "[2/5] git diff changed files"
mapfile -t CHANGED_FILES < <(git status --porcelain -uall | awk '$1 !~ /^D/ {print $2}')
if [ ${#CHANGED_FILES[@]} -eq 0 ]; then
  echo "no changed files detected, using src/lib.rs as sample"
  CHANGED_FILES=("src/lib.rs")
fi
printf "changed_files: %s\n" "${CHANGED_FILES[*]}"

echo "[3/5] architecture_summary (auto, include_git_changes=false)"
changed_json="[\"$(printf "%s\",\"" "${CHANGED_FILES[@]}" | sed 's/\",\"$//')]"
cat > /tmp/arch_req.json <<EOF
{
  "name": "architecture_summary",
  "arguments": {
    "target": "gitai-web",
    "auto": true,
    "root": ".",
    "include_git_changes": false,
    "changed_files": ${changed_json}
  }
}
EOF
echo "request payload (send to MCP client): /tmp/arch_req.json"
cat /tmp/arch_req.json

echo "[4/5] scan_opengrep sample (mock fallback if opengrep not set)"
curl -s -X POST -H "content-type: application/json" \
  --data '{ "code": "let password = \"123\"; // TODO fix", "path": "src/main.rs" }' \
  http://$WEB_ADDR/scan/submit | jq .

echo "[5/5] fetch scan results"
AUTH_QUERY=""
if [ -n "$AUTH_TOKEN" ]; then
  AUTH_QUERY="&auth=$AUTH_TOKEN"
fi
curl -s "http://$WEB_ADDR/scan/results?limit=10$AUTH_QUERY" | jq .

echo "Done. Open dashboard: http://$WEB_ADDR/scan/dashboard"
