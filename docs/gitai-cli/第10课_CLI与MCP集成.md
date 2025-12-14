# 第10课 CLI 与 MCP 集成

## 知识点与目标
- CLI 命令：`gitai-cli mcp`、`gitai-cli web`，日志级别配置。
- MCP 侧参数：`--include-git-changes`（默认 true，控制架构工具自动采集 git 变更）。
- 启动方式：cargo run vs 已编译二进制（推荐在 MCP 客户端配置使用二进制）。
- 环境变量透传：OPENGREP/规则路径/Webhook/Ingest token。

## 配置示例
```json
{
  "mcpServers": {
    "gitai": {
      "command": "/path/to/target/debug/gitai-cli",
      "args": ["mcp", "--include-git-changes"],
      "env": {
        "cwd": "/path/to/GitAICourses",
        "OPENGREP_BIN": "/Users/huchen/.cargo/bin/opengrep",
        "SEMGREP_RULES_PATH": "/Users/huchen/.cache/semgrep-rules",
        "SCAN_WEBHOOK_URL": "http://127.0.0.1:8080/scan/ingest",
        "SCAN_INGEST_TOKEN": "your_token_if_needed"
      }
    }
  }
}
```

## 代码定位
- `gitai-cli/src/main.rs`: `--include-git-changes` 下传到架构工具注册。
- MCP 配置示例见 README。

## 提交提示
- 建议提交：`docs(cli): add MCP config example with include-git-changes`。

