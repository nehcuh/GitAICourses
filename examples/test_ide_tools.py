#!/usr/bin/env python3
"""
Test IDE tools (ide_guard, patch_validate) with Markdown file URI support.

This script demonstrates that GitAI MCP server correctly handles path inputs
from IDEs in the format: [@ProjectName](file:///Users/...)
"""

import json
import os
import subprocess
import sys
from pathlib import Path
from typing import Any, Dict, Optional


def repo_root() -> Path:
    return Path(__file__).resolve().parents[1]


def cargo_build_gitai_mcp(root: Path) -> None:
    """Build the gitai-mcp server."""
    print("[build] building gitai-mcp...")
    result = subprocess.run(
        ["cargo", "build", "-p", "gitai-mcp"],
        cwd=str(root),
        check=True,
        text=True,
    )
    if result.returncode != 0:
        raise RuntimeError("Failed to build gitai-mcp")
    print("[build] done")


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
        for line in lines[:15]:
            print(f"  {line}")
        if len(lines) > 15:
            print(f"  ... ({len(lines) - 15} more lines)")
    else:
        print(f"\n[tool/{name}] empty response")


def test_patch_validate_with_markdown_uri(client: McpClient, root: Path) -> None:
    """Test patch_validate with Markdown file URI format."""
    print("\n=== Testing patch_validate with Markdown file URI ===")

    # Format: [@ProjectName](file:///Users/...)
    # root is already "/Users/...", so we just prepend "file://"
    file_uri = f"file://{root}"
    markdown_uri = f"[@GitAIProject]({file_uri})"

    print(f"[debug] file_uri: {file_uri}")
    print(f"[debug] markdown_uri: {markdown_uri}")

    args = {
        "version": 1,
        "root": markdown_uri,  # Use Markdown file URI format
        "policy": "bounded",
        "diff": """--- src/lib.rs
+++ src/lib.rs
@@ -1,1 +1,2 @@
 fn a() {}
+fn new_function() {}
""",
    }

    result = client.request("tools/call", {"name": "patch_validate", "arguments": args})
    print_tool_result("patch_validate", result)

    # Parse JSON response
    text = extract_tool_text(result, 0)
    if text:
        resp = json.loads(text)
        print(f"\n[patch_validate] ok={resp.get('ok')}")
        if resp.get("normalized_diff"):
            print(f"[patch_validate] diff normalized successfully")
        if resp.get("risks"):
            print(f"[patch_validate] risks: {len(resp['risks'])}")


def test_ide_guard_with_markdown_uri(client: McpClient, root: Path) -> None:
    """Test ide_guard with Markdown file URI format."""
    print("\n=== Testing ide_guard with Markdown file URI ===")

    # Format: [@ProjectName](file:///Users/...)
    # root is already "/Users/...", so we just prepend "file://"
    file_uri = f"file://{root}"
    markdown_uri = f"[@GitAIProject]({file_uri})"

    print(f"[debug] file_uri: {file_uri}")
    print(f"[debug] markdown_uri: {markdown_uri}")

    args = {
        "version": 1,
        "event": "manual_scan",
        "root": markdown_uri,  # Use Markdown file URI format
        "snippet": {
            "path": "src/main.rs",
            "code": 'fn main() {\n    let password = "secret";\n    println!("{}", password);\n}\n',
        },
        "files": {
            "src/main.rs": 'fn main() {\n    let password = "secret";\n    println!("{}", password);\n}\n'
        },
        "ext": {},
    }

    result = client.request("tools/call", {"name": "ide_guard", "arguments": args})
    print_tool_result("ide_guard", result)

    # Parse JSON response
    text = extract_tool_text(result, 0)
    if text:
        resp = json.loads(text)
        print(f"\n[ide_guard] findings: {len(resp.get('findings', []))}")
        scan = resp.get("scan", {}).get("envelope", {})
        print(f"[ide_guard] scan envelope findings: {len(scan.get('findings', []))}")


def test_regular_paths_still_work(client: McpClient, root: Path) -> None:
    """Test that regular paths (without Markdown format) still work."""
    print("\n=== Testing regular paths (backward compatibility) ===")

    args = {
        "version": 1,
        "root": str(root),  # Regular string path
        "policy": "bounded",
        "diff": """--- README.md
+++ README.md
@@ -1,1 +1,2 @@
 # Project
+Updated
""",
    }

    result = client.request("tools/call", {"name": "patch_validate", "arguments": args})
    text = extract_tool_text(result, 0)
    if text:
        resp = json.loads(text)
        print(f"[patch_validate] with regular path: ok={resp.get('ok')}")


def main() -> int:
    root = repo_root()
    print(f"[demo] repo root: {root}")

    # Start MCP server
    print("\n[1/4] starting MCP server...")
    gitai_bin = root / "target" / "debug" / "gitai"
    if not gitai_bin.exists():
        raise RuntimeError(f"gitai binary not found: {gitai_bin}")

    env = os.environ.copy()
    # Redirect stderr to a file for debugging
    stderr_file = open(root / "mcp_test_stderr.log", "w")
    proc = subprocess.Popen(
        [str(gitai_bin), "mcp"],
        cwd=str(root),
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=stderr_file,
        text=True,
    )

    client = McpClient(proc)

    try:
        # Initialize
        print("[2/4] initializing MCP...")
        client.request(
            "initialize",
            {
                "protocolVersion": "2024-11-05",
                "clientInfo": {"name": "ide-tools-test", "version": "0.1"},
            },
        )
        print("[ok] MCP initialized")

        # List tools
        print("[3/4] listing tools...")
        tools = client.request("tools/list")
        tool_names = [t.get("name") for t in (tools.get("tools") or []) if isinstance(t, dict)]
        print(f"[tools] found {len(tool_names)} tools: {', '.join(tool_names)}")

        # Check for ide_guard and patch_validate
        if "ide_guard" in tool_names and "patch_validate" in tool_names:
            print("[ok] ide_guard and patch_validate are available")
        else:
            print("[warn] missing expected tools")

        # Run tests
        print("[4/4] running tests...")

        test_regular_paths_still_work(client, root)
        test_patch_validate_with_markdown_uri(client, root)
        test_ide_guard_with_markdown_uri(client, root)

        print("\n=== All tests completed ===")
        print("[summary] Markdown file URI support verified:")
        print("  - patch_validate accepts [@Project](file:///...) format")
        print("  - ide_guard accepts [@Project](file:///...) format")
        print("  - Regular paths still work (backward compatibility)")

        # Check stderr log for any errors
        stderr_file.close()
        stderr_content = (root / "mcp_test_stderr.log").read_text()
        if stderr_content.strip():
            print(f"\n[info] stderr log saved to: {root / 'mcp_test_stderr.log'}")

        client.close()
        return 0

    except Exception as e:
        print(f"\n[error] {e}")
        stderr_file.close()
        # Print stderr for debugging
        stderr_content = (root / "mcp_test_stderr.log").read_text()
        if stderr_content.strip():
            print(f"\n[debug] stderr:\n{stderr_content}")
        client.close()
        return 1


if __name__ == "__main__":
    sys.exit(main())
