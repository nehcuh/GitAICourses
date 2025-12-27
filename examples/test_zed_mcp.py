#!/usr/bin/env python3
"""
Test GitAI MCP server with Zed Editor-specific formats.

This script simulates how Zed Editor calls MCP tools, including:
- Project path format: [@ProjectName](file:///Users/...)
- File paths from Zed's context
"""

import json
import os
import subprocess
import sys
from pathlib import Path
from typing import Any, Dict, Optional


def repo_root() -> Path:
    return Path(__file__).resolve().parents[1]


class McpClient:
    """Simple MCP client for testing via stdio."""

    def __init__(self, proc: subprocess.Popen):
        self.proc = proc
        self.next_id = 1

    def _send(self, obj: Dict[str, Any]) -> None:
        line = json.dumps(obj, ensure_ascii=False)
        assert self.proc.stdin is not None
        self.proc.stdin.write(line + "\n")
        self.proc.stdin.flush()

    def _recv(self) -> Dict[str, Any]:
        assert self.proc.stdout is not None
        line = self.proc.stdout.readline()
        if not line:
            raise RuntimeError("MCP server stdout closed")
        return json.loads(line)

    def request(self, method: str, params: Optional[Dict[str, Any]] = None) -> Dict[str, Any]:
        req_id = self.next_id
        self.next_id += 1
        req: Dict[str, Any] = {"jsonrpc": "2.0", "id": req_id, "method": method}
        if params is not None:
            req["params"] = params
        self._send(req)
        resp = self._recv()
        if resp.get("id") != req_id:
            raise RuntimeError(f"unexpected response id: {resp.get('id')} != {req_id}")
        if "error" in resp:
            raise RuntimeError(f"MCP error: {resp['error']}")
        return resp["result"]

    def close(self) -> None:
        self.proc.terminate()
        self.proc.wait(timeout=2)


def extract_tool_text(result: Dict[str, Any], idx: int = 0) -> str:
    content = result.get("content") or []
    if not isinstance(content, list) or idx >= len(content):
        return ""
    item = content[idx] or {}
    return str(item.get("text") or "")


def print_tool_result(name: str, result: Dict[str, Any]) -> None:
    text = extract_tool_text(result, 0)
    if text:
        print(f"\n[tool/{name}] response preview:")
        lines = text.splitlines()
        for line in lines[:20]:
            print(f"  {line}")
        if len(lines) > 20:
            print(f"  ... ({len(lines) - 20} more lines)")
    else:
        print(f"\n[tool/{name}] empty response")


def test_tools_list(client: McpClient) -> bool:
    """Test that all expected tools are listed."""
    print("\n=== Testing tools/list ===")
    try:
        tools = client.request("tools/list")
        tool_names = [t.get("name") for t in (tools.get("tools") or []) if isinstance(t, dict)]
        print(f"[tools/list] found {len(tool_names)} tools:")
        for name in sorted(tool_names):
            print(f"  - {name}")

        # Check for required tools
        required = ["ide_guard", "patch_validate"]
        missing = [name for name in required if name not in tool_names]
        if missing:
            print(f"[ERROR] Missing required tools: {missing}")
            return False

        print("[OK] All required tools are available")
        return True
    except Exception as e:
        print(f"[ERROR] tools/list failed: {e}")
        return False


def test_ide_guard_simple(client: McpClient, root: Path) -> bool:
    """Test ide_guard with a simple security issue."""
    print("\n=== Testing ide_guard (simple password leak) ===")

    # Zed-style path format
    markdown_uri = f"[@GitAIProject](file://{root})"

    args = {
        "version": 1,
        "event": "manual_scan",
        "root": markdown_uri,
        "snippet": {
            "path": "examples/test.rs",
            "code": "fn main() {\n    let password = \"123456\";\n    println!(\"Password: {}\", password);\n}\n",
        },
        "files": {
            "examples/test.rs": "fn main() {\n    let password = \"123456\";\n    println!(\"Password: {}\", password);\n}\n"
        },
        "ext": {},
    }

    try:
        result = client.request("tools/call", {"name": "ide_guard", "arguments": args})
        text = extract_tool_text(result, 0)
        if text:
            resp = json.loads(text)
            findings = resp.get("findings", [])
            scan_findings = resp.get("scan", {}).get("envelope", {}).get("findings", [])

            print(f"[ide_guard] findings count: {len(findings)}")
            print(f"[ide_guard] scan envelope findings count: {len(scan_findings)}")

            if scan_findings:
                print("[ide_guard] Sample finding:")
                f = scan_findings[0]
                print(f"  - severity: {f.get('severity')}")
                print(f"  - message: {f.get('message')}")
                print(f"  - file: {f.get('location', {}).get('file')}")

            print("[OK] ide_guard executed successfully")
            return True
        else:
            print("[ERROR] ide_guard returned empty response")
            return False
    except Exception as e:
        print(f"[ERROR] ide_guard failed: {e}")
        return False


def test_patch_validate_simple(client: McpClient, root: Path) -> bool:
    """Test patch_validate with a simple diff."""
    print("\n=== Testing patch_validate (simple diff) ===")

    # Zed-style path format
    markdown_uri = f"[@GitAIProject](file://{root})"

    args = {
        "version": 1,
        "root": markdown_uri,
        "policy": "bounded",
        "diff": """--- src/lib.rs
+++ src/lib.rs
@@ -1,1 +1,2 @@
 fn main() {}
+fn new_function() {}
""",
    }

    try:
        result = client.request("tools/call", {"name": "patch_validate", "arguments": args})
        text = extract_tool_text(result, 0)
        if text:
            resp = json.loads(text)
            print(f"[patch_validate] ok: {resp.get('ok')}")
            print(f"[patch_validate] files_touched: {resp.get('stats', {}).get('files_touched')}")
            print(f"[patch_validate] lines_added: {resp.get('stats', {}).get('lines_added')}")
            print(f"[patch_validate] lines_removed: {resp.get('stats', {}).get('lines_removed')}")

            if resp.get("normalized_diff"):
                print("[patch_validate] diff was normalized")
                diff_lines = resp["normalized_diff"].splitlines()[:10]
                print("[patch_validate] normalized diff preview:")
                for line in diff_lines:
                    print(f"  {line}")

            print("[OK] patch_validate executed successfully")
            return True
        else:
            print("[ERROR] patch_validate returned empty response")
            return False
    except Exception as e:
        print(f"[ERROR] patch_validate failed: {e}")
        return False


def test_path_format_compatibility(client: McpClient, root: Path) -> bool:
    """Test that both regular paths and Markdown URIs work."""
    print("\n=== Testing path format compatibility ===")

    formats = [
        ("plain path", str(root)),
        ("file URI", f"file://{root}"),
        ("Markdown URI", f"[@Project](file://{root})"),
    ]

    all_passed = True
    for format_name, path in formats:
        print(f"\n[format] Testing {format_name}: {path[:50]}...")

        args = {
            "version": 1,
            "root": path,
            "policy": "bounded",
            "diff": "--- README.md\n+++ README.md\n@@ -1,1 +1,1 @@\n- Old\n+ New\n",
        }

        try:
            result = client.request("tools/call", {"name": "patch_validate", "arguments": args})
            text = extract_tool_text(result, 0)
            if text:
                resp = json.loads(text)
                if resp.get("ok"):
                    print(f"[OK] {format_name} works")
                else:
                    print(f"[WARN] {format_name} returned ok=False (might be valid)")
                    # Check if it's a path error
                    risks = resp.get("risks", [])
                    path_risks = [r for r in risks if "path" in r.get("kind", "").lower()]
                    if path_risks:
                        print(f"[ERROR] {format_name} has path-related risks:")
                        for r in path_risks:
                            print(f"  - {r.get('kind')}: {r.get('message')}")
                        all_passed = False
            else:
                print(f"[ERROR] {format_name} returned empty response")
                all_passed = False
        except Exception as e:
            print(f"[ERROR] {format_name} failed: {e}")
            all_passed = False

    if all_passed:
        print("\n[OK] All path formats work correctly")
    return all_passed


def main() -> int:
    root = repo_root()
    print(f"[demo] repo root: {root}")

    # Start MCP server
    print("\n[1/6] starting MCP server...")
    gitai_bin = root / "target" / "debug" / "gitai"
    if not gitai_bin.exists():
        print(f"[ERROR] gitai binary not found: {gitai_bin}")
        print(f"[HINT] Run 'cargo build --package gitai' first")
        return 1

    env = os.environ.copy()
    # Set environment variables from Zed config
    env.update({
        "OPENGREP_BIN": "/Users/huchen/.local/bin/opengrep",
        "SEMGREP_RULES_PATH": "/Users/huchen/.cache/gitai/semgrep-rules",
    })

    proc = subprocess.Popen(
        [str(gitai_bin), "mcp"],
        cwd=str(root),
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )

    client = McpClient(proc)

    try:
        # Initialize
        print("[2/6] initializing MCP...")
        client.request(
            "initialize",
            {
                "protocolVersion": "2024-11-05",
                "clientInfo": {"name": "zed-test", "version": "1.0"},
            },
        )
        print("[OK] MCP initialized")

        # Run tests
        results = []

        results.append(("tools/list", test_tools_list(client)))
        results.append(("ide_guard", test_ide_guard_simple(client, root)))
        results.append(("patch_validate", test_patch_validate_simple(client, root)))
        results.append(("path_formats", test_path_format_compatibility(client, root)))

        # Print summary
        print("\n" + "=" * 60)
        print("TEST SUMMARY")
        print("=" * 60)
        passed = sum(1 for _, result in results if result)
        total = len(results)
        print(f"Passed: {passed}/{total}")

        for test_name, result in results:
            status = "✓ PASS" if result else "✗ FAIL"
            print(f"  {status}: {test_name}")

        print("=" * 60)

        client.close()
        return 0 if passed == total else 1

    except Exception as e:
        print(f"\n[ERROR] {e}")
        import traceback
        traceback.print_exc()
        client.close()
        return 1


if __name__ == "__main__":
    sys.exit(main())
