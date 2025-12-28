#!/usr/bin/env python3
"""
Smoke-test GitAI MCP tools via stdio.

Focus: ensure tool names and minimal calls work in a local dev environment.
"""

import json
import os
import subprocess
import tempfile
from pathlib import Path


def repo_root() -> Path:
    return Path(__file__).resolve().parents[1]


class McpClient:
    def __init__(self, proc: subprocess.Popen):
        self.proc = proc
        self.next_id = 1

    def request(self, method: str, params=None):
        req_id = self.next_id
        self.next_id += 1
        payload = {"jsonrpc": "2.0", "id": req_id, "method": method}
        if params is not None:
            payload["params"] = params
        assert self.proc.stdin is not None
        self.proc.stdin.write(json.dumps(payload, ensure_ascii=False) + "\n")
        self.proc.stdin.flush()
        assert self.proc.stdout is not None
        line = self.proc.stdout.readline()
        if not line:
            raise RuntimeError("MCP server stdout closed")
        resp = json.loads(line)
        if resp.get("id") != req_id:
            raise RuntimeError(f"unexpected response id: {resp.get('id')} != {req_id}")
        if "error" in resp:
            raise RuntimeError(f"MCP error: {resp['error']}")
        return resp["result"]

    def close(self):
        self.proc.terminate()
        self.proc.wait(timeout=2)


def main() -> int:
    root = repo_root()
    gitai_bin = root / "target" / "debug" / "gitai"
    if not gitai_bin.exists():
        raise RuntimeError(f"gitai binary not found: {gitai_bin} (run cargo build --bins)")

    proc = subprocess.Popen(
        [str(gitai_bin), "mcp"],
        cwd=str(root),
        env=os.environ.copy(),
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    client = McpClient(proc)
    try:
        client.request(
            "initialize",
            {
                "protocolVersion": "2024-11-05",
                "clientInfo": {"name": "mcp-tools-smoke", "version": "0.0.0"},
            },
        )

        tools = client.request("tools/list").get("tools", [])
        tool_names = [t.get("name") for t in tools if isinstance(t, dict)]
        print("[tools]", ", ".join(tool_names))

        client.request("tools/call", {"name": "echo", "arguments": {"message": "hi"}})
        client.request(
            "tools/call",
            {
                "name": "scan_code",
                "arguments": {"code": 'let password = "123"; // TODO', "path": "src/main.rs"},
            },
        )
        client.request(
            "tools/call",
            {
                "name": "scan_opengrep",
                "arguments": {"code": 'let password = "123"; // TODO', "path": "src/main.rs"},
            },
        )
        client.request(
            "tools/call",
            {
                "name": "architecture_graph",
                "arguments": {"edges": [{"from": "A", "to": "B"}, {"from": "B", "to": "C"}]},
            },
        )
        client.request(
            "tools/call",
            {
                "name": "architecture_summary",
                "arguments": {
                    "target": "A",
                    "edges": [{"from": "A", "to": "B"}, {"from": "B", "to": "C"}],
                },
            },
        )
        vuln = {
            "id": "RULE001",
            "severity": "High",
            "title": "Hardcoded password",
            "description": "Hardcoded secret detected",
            "remediation": "Move to secrets manager",
            "location": {"file": "src/main.rs", "line": 10},
        }
        client.request("tools/call", {"name": "suggest_fix", "arguments": {"vulnerabilities": [vuln], "mode": "both"}})

        with tempfile.NamedTemporaryFile("w+", delete=False, suffix=".jsonl") as f:
            f.write('{"a":1}\n')
            f.flush()
            client.request("tools/call", {"name": "validate_jsonl", "arguments": {"path": f.name, "kind": "any"}})

        print("[ok] smoke test passed")
        return 0
    finally:
        client.close()


if __name__ == "__main__":
    raise SystemExit(main())

