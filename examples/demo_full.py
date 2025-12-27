#!/usr/bin/env python3
"""
GitAI Full Demo (MCP -> Web -> Dashboard)

This script demonstrates:
  1) Start gitai-web (via `gitai web`)
  2) Start gitai-mcp server (via `gitai mcp`)
  3) Call MCP tools (architecture_summary + scan_opengrep)
     - Results are pushed to Web via webhook envs
  4) Run `gitai guard` and push GuardReport to Web
  5) Query Web endpoints and print dashboard URLs

No third-party dependencies (stdlib only).
"""

from __future__ import annotations

import argparse
import json
import os
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import shutil
from pathlib import Path
from typing import Any, Dict, Optional, Tuple


def repo_root() -> Path:
    return Path(__file__).resolve().parents[1]


def is_windows() -> bool:
    return os.name == "nt"


def gitai_cli_bin(root: Path) -> Path:
    exe = "gitai.exe" if is_windows() else "gitai"
    return root / "target" / "debug" / exe


def run(cmd: list[str], *, cwd: Path, env: dict[str, str], check: bool = True) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, cwd=str(cwd), env=env, check=check, text=True)


def ensure_gitai_cli_built(root: Path) -> Path:
    bin_path = gitai_cli_bin(root)
    if bin_path.exists():
        return bin_path

    env = os.environ.copy()
    print("[setup] building gitai (debug)...")
    run(["cargo", "build", "-p", "gitai"], cwd=root, env=env, check=True)
    if not bin_path.exists():
        raise RuntimeError(f"gitai binary not found after build: {bin_path}")
    return bin_path


def pick_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def http_get_json(url: str, timeout_sec: float = 2.0) -> Any:
    req = urllib.request.Request(url, headers={"accept": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout_sec) as resp:
        raw = resp.read().decode("utf-8")
        return json.loads(raw)


def wait_http_ok(url: str, timeout_sec: float = 10.0) -> None:
    deadline = time.time() + timeout_sec
    last_err: Optional[str] = None
    while time.time() < deadline:
        try:
            http_get_json(url, timeout_sec=1.0)
            return
        except Exception as e:  # noqa: BLE001 - demo script
            last_err = str(e)
            time.sleep(0.2)
    raise RuntimeError(f"timeout waiting for {url}: {last_err}")


class ManagedProcess:
    def __init__(self, proc: subprocess.Popen, name: str):
        self.proc = proc
        self.name = name

    def terminate(self, timeout_sec: float = 2.0) -> None:
        if self.proc.poll() is not None:
            return
        try:
            self.proc.terminate()
            self.proc.wait(timeout=timeout_sec)
        except Exception:  # noqa: BLE001 - best-effort cleanup
            try:
                self.proc.kill()
            except Exception:
                pass


class McpClient:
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


def extract_tool_text(result: Dict[str, Any], idx: int) -> str:
    content = result.get("content") or []
    if not isinstance(content, list) or idx >= len(content):
        return ""
    item = content[idx] or {}
    return str(item.get("text") or "")


def main() -> int:
    parser = argparse.ArgumentParser(description="Run a full GitAI demo (Web + MCP + Guard).")
    parser.add_argument("--addr", default="127.0.0.1", help="Web bind address (default: 127.0.0.1)")
    parser.add_argument("--port", type=int, default=0, help="Web port (0 = auto)")
    parser.add_argument("--token", default="secret", help="Shared token for demo (default: secret)")
    parser.add_argument("--keep-tmp", action="store_true", help="Do not delete temp directory")
    parser.add_argument(
        "--no-wait",
        action="store_true",
        help="Exit after running the demo steps (useful for CI/integration tests).",
    )
    args = parser.parse_args()

    root = repo_root()
    cli = ensure_gitai_cli_built(root)

    port = int(args.port) if int(args.port) > 0 else pick_free_port()
    base_url = f"http://{args.addr}:{port}"
    token = str(args.token)

    tmp: Optional[tempfile.TemporaryDirectory] = None
    if args.keep_tmp:
        tmp_path = Path(tempfile.mkdtemp(prefix="gitai-demo-"))
    else:
        tmp = tempfile.TemporaryDirectory(prefix="gitai-demo-")
        tmp_path = Path(tmp.name)
    scan_store = tmp_path / "scan.jsonl"
    arch_store = tmp_path / "arch.jsonl"
    guard_store = tmp_path / "guard.jsonl"
    web_log = tmp_path / "web.log"
    mcp_log = tmp_path / "mcp.log"

    print(f"[demo] repo: {root}")
    print(f"[demo] tmp:  {tmp_path}")
    print(f"[demo] web:  {base_url}")

    env_web = os.environ.copy()
    env_web.update(
        {
            "SCAN_STORE_PATH": str(scan_store),
            "ARCH_STORE_PATH": str(arch_store),
            "GUARD_STORE_PATH": str(guard_store),
            "SCAN_INGEST_TOKEN": token,
            "GUARD_INGEST_TOKEN": token,
            "ARCH_TOKEN": token,
        }
    )

    with open(web_log, "w", encoding="utf-8") as f_web:
        web_proc = subprocess.Popen(
            [str(cli), "web", "--addr", f"{args.addr}:{port}"],
            cwd=str(root),
            env=env_web,
            stdout=f_web,
            stderr=subprocess.STDOUT,
            text=True,
        )
    web = ManagedProcess(web_proc, "web")
    mcp: Optional[ManagedProcess] = None

    def cleanup(_signum: Optional[int] = None, _frame: Optional[Any] = None) -> None:
        web.terminate()
        if mcp is not None:
            mcp.terminate()
        if not args.keep_tmp:
            if tmp is not None:
                tmp.cleanup()
            else:
                shutil.rmtree(tmp_path, ignore_errors=True)

    signal.signal(signal.SIGINT, cleanup)
    if hasattr(signal, "SIGTERM"):
        signal.signal(signal.SIGTERM, cleanup)

    print("[1/6] waiting web /health ...")
    wait_http_ok(f"{base_url}/health", timeout_sec=12.0)
    print("[ok] web is ready")

    env_mcp = os.environ.copy()
    env_mcp.update(
        {
            "GITAI_ROOT": str(root),
            "SCAN_WEBHOOK_URL": f"{base_url}/scan/ingest",
            "SCAN_INGEST_TOKEN": token,
            "ARCH_WEBHOOK_URL": f"{base_url}/arch/graph",
            "ARCH_WEBHOOK_AUTH": token,
        }
    )

    with open(mcp_log, "w", encoding="utf-8") as f_mcp:
        mcp_proc = subprocess.Popen(
            [str(cli), "mcp", "--include-git-changes=false"],
            cwd=str(root),
            env=env_mcp,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=f_mcp,
            text=True,
            bufsize=1,
        )
    mcp = ManagedProcess(mcp_proc, "mcp")
    client = McpClient(mcp_proc)

    print("[2/6] mcp initialize ...")
    client.request(
        "initialize",
        {
            "protocolVersion": "2024-11-05",
            "clientInfo": {"name": "gitai-demo", "version": "0.1"},
        },
    )
    print("[ok] mcp initialized")

    tools_list = client.request("tools/list")
    tool_names = [t.get("name") for t in (tools_list.get("tools") or []) if isinstance(t, dict)]
    tool_names_str = ", ".join([n for n in tool_names if isinstance(n, str)][:12])
    print(f"[mcp] tools/list count={len(tool_names)} {tool_names_str}")

    try:
        resource = client.request("resources/read", {"uri": "gitai://docs/project_brief"})
        contents = resource.get("contents") or []
        text = (contents[0] or {}).get("text") if contents else ""
        first_line = (text.splitlines()[:1] or [""])[0]
        print(f"[mcp] resources/read project_brief: {first_line}")
    except Exception as e:  # noqa: BLE001 - demo script
        print(f"[warn] resources/read failed: {e}")

    try:
        prompts_list = client.request("prompts/list")
        prompt_names = [
            p.get("name") for p in (prompts_list.get("prompts") or []) if isinstance(p, dict)
        ]
        prompt_names_str = ", ".join([n for n in prompt_names if isinstance(n, str)][:12])
        print(f"[mcp] prompts/list count={len(prompt_names)} {prompt_names_str}")
    except Exception as e:  # noqa: BLE001 - demo script
        print(f"[warn] prompts/list failed: {e}")

    print("[3/6] mcp call: architecture_summary (auto) ...")
    arch_result = client.request(
        "tools/call",
        {
            "name": "architecture_summary",
            "arguments": {
                "target": "gitai-web",
                "auto": True,
                "root": str(root),
                "include_git_changes": False,
                "auto_limit": 250,
                "auto_max_parse_ms": 3000,
            },
        },
    )
    arch_summary = extract_tool_text(arch_result, 0)
    print(arch_summary.splitlines()[0] if arch_summary else "[warn] empty architecture summary")

    print("[4/6] mcp call: scan_opengrep (snippet) ...")
    scan_result = client.request(
        "tools/call",
        {
            "name": "scan_opengrep",
            "arguments": {
                "code": 'let password = "123"; // TODO',
                "path": "examples/demo.rs",
            },
        },
    )
    scan_summary = extract_tool_text(scan_result, 0)
    print(scan_summary.splitlines()[0] if scan_summary else "[warn] empty scan summary")

    print("[5/6] query web results ...")
    scan_json = http_get_json(f"{base_url}/scan/results?limit=10&auth={token}")
    print(f"scan/results total={scan_json.get('total')} items={len(scan_json.get('items') or [])}")

    if arch_store.exists():
        lines = arch_store.read_text(encoding="utf-8").splitlines()
        last = json.loads(lines[-1]) if lines else []
        print(f"arch store saved edges={len(last)} path={arch_store}")
    else:
        print("[warn] arch store not found yet (did webhook run?)")

    print("[6/6] run guard and push report to web ...")
    demo_proj = tmp_path / "demo_project"
    demo_proj.mkdir(parents=True, exist_ok=True)
    demo_file = demo_proj / "main.rs"
    demo_file.write_text(
        'fn main() { let password = "123"; println!("{}", password); }\n',
        encoding="utf-8",
    )

    env_guard = os.environ.copy()
    env_guard.update(
        {
            "GUARD_WEBHOOK_URL": f"{base_url}/guard/ingest",
            "GUARD_INGEST_TOKEN": token,
        }
    )
    guard_cmd = [str(cli), "guard", "--root", str(demo_proj), "--changed", "main.rs"]
    guard = subprocess.run(guard_cmd, cwd=str(root), env=env_guard, text=True)
    print(f"guard exit_code={guard.returncode} (non-zero is expected when fail-on triggers)")

    guard_json = http_get_json(f"{base_url}/guard/results?limit=5&auth={token}")
    items = guard_json.get("items") or []
    last_status = (((items[-1] or {}).get("decision") or {}).get("status")) if items else None
    print(f"guard/results total={guard_json.get('total')} last_status={last_status}")

    print()
    print("[dashboards]")
    print(f"- scan:  {base_url}/scan/dashboard")
    print(f"- arch:  {base_url}/arch/dashboard?auth={token}")
    print(f"- guard: {base_url}/guard/dashboard?auth={token}")
    print()
    print(f"[logs] web: {web_log}")
    print(f"[logs] mcp: {mcp_log}")

    if args.no_wait:
        cleanup()
        return 0

    print()
    print("[done] press Ctrl+C to stop servers")
    try:
        while True:
            if web_proc.poll() is not None:
                raise RuntimeError("web process exited unexpectedly")
            if mcp_proc.poll() is not None:
                raise RuntimeError("mcp process exited unexpectedly")
            time.sleep(0.5)
    except KeyboardInterrupt:
        print("\n[exit] stopping...")
    except Exception as e:  # noqa: BLE001 - demo script
        print(f"\n[exit] {e}")
    finally:
        cleanup()

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
