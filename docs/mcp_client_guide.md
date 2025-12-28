# MCP 客户端指引（统一版）

> 目标：用最少步骤把 GitAI 作为 MCP Server 接入 AI 客户端（Cursor/Claude Code/Cherry/Zed 等），并给出常见排障套路。

## 1. 快速上手

- 构建：`cargo build --offline --bins`（生成 `gitai`、`gitai-mcp` 等二进制）
- 启动（stdio）：`./target/debug/gitai mcp --include-git-changes=true`（或直接 `gitai-mcp --stdio`）
- 工作目录：建议 MCP 客户端以“仓库根目录”作为进程工作目录启动 server；若客户端不支持设置工作目录，请设置 `GITAI_ROOT=/your/repo` 供相对路径解析
- 必备 env（按需）：
  - `OPENGREP_BIN`（如 `~/.cargo/bin/opengrep`）
  - `SEMGREP_RULES_PATH`（本地规则目录，如 `~/.cache/semgrep-rules`）
  - 可选 webhook：`SCAN_WEBHOOK_URL` / `GUARD_WEBHOOK_URL`（含 token 时，客户端需带 auth）

## 2. 客户端配置示例

### 2.1 Cherry / Cursor 通用 JSON
```json
{
  "mcpServers": {
    "gitai": {
      "command": "/path/to/gitai",
      "args": ["mcp", "--include-git-changes"],
      "env": {
        "GITAI_ROOT": "/your/repo",
        "OPENGREP_BIN": "/Users/you/.cargo/bin/opengrep",
        "SEMGREP_RULES_PATH": "/Users/you/.cache/semgrep-rules"
      }
    }
  }
}
```

### 2.2 Zed（参考 `docs/ZED_MCP_SETUP.md`）
- Command: `/path/to/gitai`
- Args: `["mcp", "--log-level", "info"]`
- Working dir: 你的仓库根
- 同步日志可在 Zed Output 面板查看

### 2.3 独立 `gitai-mcp` 二进制
- Command: `/path/to/gitai-mcp`
- Args: `["--stdio"]`
- 适合 IDE/Agent 需要显式指定 MCP Server 的场景

## 3. 暴露的 MCP 能力（tools/resources/prompts）

- Tools（常用）：`scan_code`（推荐）, `scan_opengrep`（legacy）, `architecture_summary`, `architecture_graph`, `suggest_fix`, `github_issue_context`, `validate_jsonl`, `echo`
- Resources：`gitai://docs/project_brief`, `gitai://docs/course_roadmap`, `gitai://docs/github_integration`, `gitai://docs/gitaiignore`
- Prompts：`requirements_alignment`, `secure_fix`

## 4. 验证与调试

- 最小自检：`cargo test -p gitai --offline -- --test mcp_integration`（或 `./target/debug/gitai mcp --once` + 手工发 JSON-RPC）
- Zed 专用脚本：`python3 examples/test_zed_mcp.py`
- 通用脚本：`python3 examples/test_ide_tools.py`
- 日志：`--log-level=debug`，stdio 模式下直接打印到 stderr

## 5. 常见故障排查

| 症状 | 可能原因 | 解决 |
| --- | --- | --- |
| 协议版本告警 | 客户端默认协议与服务端不同 | 在 args 中显式 `--protocol-version=2024-11-05` |
| 401 Unauthorized | 未设置 token 或工作目录不对 | 确认工作目录为仓库根；或设置 `GITAI_ROOT`；如启用 webhook/token，客户端需附带 auth（或在网关加 Cookie） |
| `OPENGREP_BIN` 找不到 | 未安装 opengrep | `cargo install opengrep`，并设置 env |
| 没有扫描结果 | 规则路径为空或文件不在 workspace | 设置 `SEMGREP_RULES_PATH`；确认 `include-git-changes` 为 true 或传入文件列表 |
| 路径解析错误 | 客户端传相对路径但工作目录/根目录不对 | 将工作目录设为仓库根，或设置 `GITAI_ROOT`，或直接传绝对路径 |

## 6. 参考与扩展

- 资源/提示词用法：`docs/使用_MCP资源与提示词.md`
- Zed 配置细节：`docs/ZED_MCP_SETUP.md`
- IDE 汇总：`docs/IDE_INTEGRATION_SUMMARY.md`
- 验证指南：`docs/IDE_INTEGRATION_VERIFICATION_GUIDE.md`

> 后续将把更详细的分客户端教程写在 `docs/mcp_client_tutorial.md`（含截图/完整操作流程）。***
