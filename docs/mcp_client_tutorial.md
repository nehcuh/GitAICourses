# MCP 客户端教程（实操版）

> 本教程面向想把 GitAI 作为 MCP Server 接入 IDE/Agent 的用户，涵盖准备、Zed 配置、通用（VSCode/Browser/CLI）配置、验证与排障。

## 1. 前置准备
- 构建：`cargo build --offline --bins`（生成 `gitai`, `gitai-mcp`）。
- 工作目录：建议 MCP 客户端以“目标仓库根目录”作为进程工作目录启动 server；若客户端不支持设置工作目录，请设置 `GITAI_ROOT=/your/repo` 供相对路径解析。
- 协议版本：推荐显式传 `--protocol-version=2024-11-05`。
- 必备 env（按需）：
  - `OPENGREP_BIN`（如 `~/.cargo/bin/opengrep`）
  - `SEMGREP_RULES_PATH`（如 `~/.cache/semgrep-rules`）
  - Webhook/Tokens：`SCAN_WEBHOOK_URL` / `GUARD_WEBHOOK_URL` / `ARCH_WEBHOOK_URL` + 对应 token（若开启鉴权）。
- 日志：`--log-level=debug` 可在 stdio/客户端日志查看握手与工具调用。

## 2. Zed Walkthrough
1) 设置（`settings.json` 片段）：
```json
{
  "mcp": {
    "mcpServers": {
      "gitai": {
        "command": "/path/to/gitai",
        "args": ["mcp", "--log-level", "info", "--protocol-version", "2024-11-05"],
        "env": {
          "GITAI_ROOT": "/your/repo",
          "OPENGREP_BIN": "/Users/you/.cargo/bin/opengrep",
          "SEMGREP_RULES_PATH": "/Users/you/.cache/semgrep-rules"
        }
      }
    }
  }
}
```
2) 重启 Zed，打开 Output 视图，确认 `initialize` 成功、`tools/list` 列出主要工具（scan_opengrep/architecture_summary/...）。
3) 快速自检：在 Zed MCP 面板调用 `resources/list`、`tools/list`；调用 `scan_opengrep` 传入一段含 `TODO` 的代码，应返回包含 mock/semgrep 结果。
4) 常见错误：
   - 协议版本告警：确认 args 中有 `--protocol-version=2024-11-05`。
   - 401：确认未启用 Webhook token，或在网关层补 Cookie/Query。
   - 路径解析：确保工作目录为仓库根（如支持），或设置 `GITAI_ROOT`；文件路径可相对仓库根。

## 3. VSCode / Browser / 通用 MCP 配置
### 3.1 通用 JSON（Cursor/Claude/Browser MCP 扩展通用）
```json
{
  "mcpServers": {
    "gitai": {
      "command": "/path/to/gitai",
      "args": ["mcp", "--include-git-changes", "--protocol-version=2024-11-05"],
      "env": {
        "GITAI_ROOT": "/your/repo",
        "OPENGREP_BIN": "/Users/you/.cargo/bin/opengrep",
        "SEMGREP_RULES_PATH": "/Users/you/.cache/semgrep-rules"
      }
    }
  }
}
```
- 如果客户端要求 `stdio` 专用命令，可用 `command: "/path/to/gitai-mcp"`，`args: ["--stdio", "--protocol-version", "2024-11-05"]`。
- 验证：在客户端的 MCP 检查面板运行 `tools/list`；调用 `echo`/`scan_opengrep` 验证 stdio 流畅。
- 调试：将 `--log-level=debug` 加入 args，查看客户端日志或终端输出。

### 3.2 VSCode MCP 扩展（示例步骤）
1) 安装 MCP 扩展（如 “Model Context Protocol” 相关插件）。
2) 在工作区 `.vscode/settings.json` 添加配置：
```json
{
  "mcp.servers": [
    {
      "name": "gitai",
      "command": "/path/to/gitai",
      "args": ["mcp", "--include-git-changes", "--protocol-version", "2024-11-05"],
      "env": {
        "GITAI_ROOT": "/your/repo",
        "OPENGREP_BIN": "/Users/you/.cargo/bin/opengrep",
        "SEMGREP_RULES_PATH": "/Users/you/.cache/semgrep-rules"
      }
    }
  ]
}
```
3) 重启 VSCode，打开命令面板检查 MCP 连接状态（常见命令：List Tools / Send Request）。
4) 快速验证：运行 `tools/list`，然后 `tools/call` 选择 `echo` 或 `scan_opengrep`。
5) 常见问题：
   - 路径/权限：确保 VSCode 进程能访问二进制与规则路径。
   - 工作目录：`cwd`（如支持）应指向仓库根；否则至少设置 `GITAI_ROOT`，或直接传绝对路径。
   - 代理/网络：若规则在本地但仍无结果，检查 `SEMGREP_RULES_PATH` 是否存在。

## 4. 功能验证步骤
- Python 脚本（通用）：`python3 examples/test_ide_tools.py`（列工具并调用 `echo`/`scan_opengrep`）。
- Zed 专用脚本：`python3 examples/test_zed_mcp.py`。
- 手工 JSON-RPC（单次）：`./target/debug/gitai mcp --once`，stdin 发送：
```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","clientInfo":{"name":"manual","version":"0.0.1"}}}
```
期望：收到包含 `tools/resources/prompts` 的 `initialize` result。

## 5. 故障排除矩阵
| 症状 | 可能原因 | 解决 |
| --- | --- | --- |
| 协议版本提示不匹配 | 客户端默认版本不同 | args 显式 `--protocol-version=2024-11-05` |
| 401 Unauthorized | token 缺失或工作目录/根目录不对 | 确认 webhook/token；`cwd` 设仓库根或设置 `GITAI_ROOT`；必要时在网关传 Cookie/Query |
| `OPENGREP_BIN` 找不到 | 未安装 opengrep | `cargo install opengrep` + 设置 env |
| 没有扫描结果 | 规则目录空或文件不在 workspace | 确认 `SEMGREP_RULES_PATH`，`include-git-changes` 打开，或传文件路径 |
| 路径解析错误 | 相对路径基准错误 | 使用仓库根为 `cwd`（如支持），或设置 `GITAI_ROOT`，或传绝对路径 |

## 6. 参考
- 统一指引：`docs/mcp_client_guide.md`
- Zed 细节：`docs/ZED_MCP_SETUP.md`
- 资源/提示词：`docs/使用_MCP资源与提示词.md`
- 脚本：`examples/test_zed_mcp.py`, `examples/test_ide_tools.py`
