# 第11课 端到端实战与 FAQ

## 实战流程
1. 启动 Web：`cargo run -p gitai-cli -- web --addr 127.0.0.1:8080`（可选持久化 `SCAN_STORE_PATH`，鉴权 `SCAN_INGEST_TOKEN`）。
2. 启动 MCP：`cargo run -p gitai-cli -- mcp`（或二进制，按需 `--include-git-changes=false`）。
3. 配置 MCP 客户端（Cursor/Cherry）：使用已编译二进制 + env（OPENGREP/规则/Webhook）。
4. 调用工具：
   - `scan_opengrep`: 真实扫描/Mock，Webhook 写入 Web。
   - `architecture_summary`: auto 扫描多语言依赖、git 变更合并，输出影响范围。
5. 查看结果：Web `/scan/results`（如设置 `SCAN_INGEST_TOKEN` 需带 `auth`），SSE `/scan/events`，Dashboard `/scan/dashboard`，架构图 `/arch/dashboard`（调用 `/arch/graph` 渲染 mermaid）。

## 常见问题
- 协议版本不匹配：已放宽握手，客户端任意版本可用（服务端返回自身版本）。
- 扫描无结果或 fallback：检查 `OPENGREP_BIN`、`SEMGREP_RULES_PATH`；未配置时回退 Mock 并附 `SCAN_FALLBACK`。
- Webhook 未写入：确认 `SCAN_WEBHOOK_URL`、`SCAN_INGEST_TOKEN` 和请求头（Bearer/x-scan-token）。
- 架构分析无依赖：确认 `auto: true` + `root`，必要时传 `changed_files`，或关闭 git 变更采集 `include_git_changes=false`。
- MCP 配置错误：建议使用二进制路径，`cwd` 指向仓库根。

## 提交提示
- 最终验收可附上：架构影响输出、扫描结果截图、Dashboard 画面、配置示例。
