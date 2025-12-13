# 第08课：Axum 健康检查与启动流程（Outline）

## 🎯 学习目标
- **Know**: Axum 路由与状态注入，监听与服务启动流程。
- **Do**: 实现 `/health` 路由，封装 `serve` 入口，CLI 启动 Web 服务。
- **Be**: 建立可扩展的 Web 服务骨架，为仪表盘与 WS 提供挂载点。

## 📝 完成内容对照
- `gitai-web/src/lib.rs`: 定义 `AppState`、`/health` 路由、`/scan/results`（内存存储，支持 offset/limit，可选文件持久化 `SCAN_STORE_PATH`）、`/scan/submit`（触发 opengrep/semgrep 或 Mock，并写入存储）、`/scan/events`（SSE 推送最新扫描结果）、`/scan/ingest`（MCP webhook 写入，支持 `SCAN_INGEST_TOKEN` 鉴权）、`/scan/dashboard` 简易前端，`serve` 入口；健康检查/接口单测。
- `gitai-web/Cargo.toml`: 引入 `anyhow` 作为错误返回类型。
- `gitai-cli/src/main.rs`: `web` 子命令调用 `gitai_web::serve`，构造默认状态。
- `README.md`: 更新 Web 启动示例。

## 📦 对应提交（建议）
- `feat(web): add axum health endpoint and wire cli web command`

## 🧭 课堂步骤（简版）
1. 设计 `AppState`（服务名、版本）并注入路由状态。
2. 定义 `/health` handler，返回 JSON 状态与版本。
3. 设计内存存储 `ScanStore`（支持 `SCAN_STORE_PATH` JSONL 持久化），提交写入 `/scan/submit` 或 `/scan/ingest`（可选 `SCAN_INGEST_TOKEN` 鉴权），读取 `/scan/results`（分页），SSE `/scan/events` 推送，`/scan/dashboard` 简易页面消费 SSE。
4. 编写 `serve`：`TcpListener::bind` + `axum::serve`，记录监听日志。
5. CLI 集成：解析 `--addr`，构造状态，启动 Web 服务。
6. 单测：`/health` 200、提交扫描返回 Mock 漏洞、分页正确。

## 🔗 代码落点
- 路由/入口/测试：`gitai-web/src/lib.rs`
- CLI 启动：`gitai-cli/src/main.rs`
- 文档示例：`README.md`
