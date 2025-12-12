# 第02课：命令分发与 CLI 骨架（Outline）

## 🎯 学习目标
- **Know**: 命令行参数解析（`clap`）、子命令设计、日志初始化。
- **Do**: 实现 `mcp`/`web` 子命令，注册默认工具，演示启动命令。
- **Be**: 形成可扩展的 CLI 入口，支持后续工具接入与 Web 服务启动。

## 📝 完成内容对照
- `gitai-cli/src/main.rs`: 增加 `mcp`/`web` 子命令、日志级别参数、默认 Echo 工具注册。
- `README.md`: 更新启动示例（`cargo run -p gitai-cli -- mcp` / `--once` / `web --addr`）。
- `gitai-cli/tests/mcp_integration.rs`: 基于 stdio 的往返测试（initialize -> tools/list -> tools/call echo）。

## 📦 对应提交（建议）
- `feat(cli): add mcp/web subcommands and logging setup`

## 🧭 课堂步骤（简版）
1. 设计 CLI 参数模型（`clap::Parser` + `Subcommand`）。
2. 初始化 tracing 日志（`EnvFilter` 读取环境/参数）。
3. `mcp` 子命令：构造 `ServerConfig`，注册工具，循环 `run_once`。
4. `web` 子命令：解析监听地址，构造 `AppState`，调用 Axum `serve`（占位/扩展点）。
5. 集成测试：使用 `assert_cmd` 驱动 CLI 二进制，通过 stdio 发送 JSON-RPC（initialize / tools/list / tools/call）。

## 🔗 代码落点
- 参数/命令解析：`gitai-cli/src/main.rs`
- 文档示例：`README.md`
