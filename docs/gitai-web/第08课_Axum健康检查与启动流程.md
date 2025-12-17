# 第08课：Axum 健康检查与启动流程（Outline）

## 🎯 学习目标
- **Know**: Axum 路由与状态注入，监听与服务启动流程。
- **Do**: 实现 `/health` 路由，封装 `serve` 入口，CLI 启动 Web 服务。
- **Be**: 建立可扩展的 Web 服务骨架，为仪表盘与 WS 提供挂载点。

## 📝 完成内容对照
- `gitai-web/src/lib.rs`: 定义 `AppState`、`/health` 路由、`/scan/results`（先读持久化 JSONL + 内存缓存，支持 offset/limit/filter）、`/scan/submit`（触发 opengrep/semgrep 或 Mock，并写入存储）、`/scan/events`（SSE 推送最新扫描结果）、`/scan/ingest`（MCP webhook 写入，`SCAN_INGEST_TOKEN` + `Authorization: Bearer` 或 `x-scan-token` 鉴权）、`/scan/dashboard` 前端（历史加载 + 实时 SSE、筛选、详情卡片），`serve` 入口；健康检查/接口单测。
- `gitai-web/Cargo.toml`: 引入 `anyhow` 作为错误返回类型。
- `gitai-cli/src/main.rs`: `web` 子命令调用 `gitai_web::serve`，构造默认状态。
- `README.md`: 更新 Web 启动示例。

## 📦 对应提交（建议）
- `feat(web): add axum health endpoint and wire cli web command`

## 🧭 课堂步骤（简版）
1. 设计 `AppState`（服务名、版本）并注入路由状态。
2. 定义 `/health` handler，返回 JSON 状态与版本。
3. 设计内存存储 `ScanStore`（支持 `SCAN_STORE_PATH` JSONL 持久化），提交写入 `/scan/submit` 或 `/scan/ingest`（可选 `SCAN_INGEST_TOKEN`，请求头需携带 `Authorization: Bearer` 或 `x-scan-token`），读取 `/scan/results`（先加载持久化文件再合并内存，分页/过滤），SSE `/scan/events` 推送，`/scan/dashboard` 支持历史加载 + 实时推送、筛选（severity/path/q）与详情展示；扫描引擎可通过 `OPENGREP_BIN` + `SEMGREP_RULES_PATH`（默认 `~/.cache/semgrep-rules`）启用 semgrep-rules。
4. 编写 `serve`：`TcpListener::bind` + `axum::serve`，记录监听日志。
5. CLI 集成：解析 `--addr`，构造状态，启动 Web 服务。
6. 单测：`/health` 200、提交扫描返回 Mock 漏洞、分页正确。

## 从零到一实践步骤
1) 启动 Web：`cargo run -p gitai-cli -- web --addr 127.0.0.1:8080`。
2) 健康检查：`curl http://127.0.0.1:8080/health` 应返回 200 JSON。
3) 提交扫描：`curl -X POST http://127.0.0.1:8080/scan/submit -d '{"code":"let x=1;"}'`，再访问 `/scan/results` 查看落库结果。
4) 开启 SSE：在浏览器或 `curl` 订阅 `/scan/events`，验证实时推送。
5) 鉴权演练：设置 `export SCAN_INGEST_TOKEN=token`，重启后访问 `/scan/ingest` 需附带 `Authorization: Bearer token` 或 `x-scan-token: token`。
6) 与 MCP 集成：配置 `SCAN_WEBHOOK_URL=http://127.0.0.1:8080/scan/ingest`，触发 `scan_opengrep` 工具，检查 Web 端是否收到。

## 🔗 代码落点
- 路由/入口/测试：`gitai-web/src/lib.rs`
- CLI 启动：`gitai-cli/src/main.rs`
- 文档示例：`README.md`
