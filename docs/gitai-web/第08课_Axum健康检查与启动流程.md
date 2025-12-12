# 第08课：Axum 健康检查与启动流程（Outline）

## 🎯 学习目标
- **Know**: Axum 路由与状态注入，监听与服务启动流程。
- **Do**: 实现 `/health` 路由，封装 `serve` 入口，CLI 启动 Web 服务。
- **Be**: 建立可扩展的 Web 服务骨架，为仪表盘与 WS 提供挂载点。

## 📝 完成内容对照
- `gitai-web/src/lib.rs`: 定义 `AppState`、`/health` 路由、`/scan/results`（占位列表）、`/scan/submit`（占位提交流）、`serve` 入口；健康检查单测。
- `gitai-web/Cargo.toml`: 引入 `anyhow` 作为错误返回类型。
- `gitai-cli/src/main.rs`: `web` 子命令调用 `gitai_web::serve`，构造默认状态。
- `README.md`: 更新 Web 启动示例。

## 📦 对应提交（建议）
- `feat(web): add axum health endpoint and wire cli web command`

## 🧭 课堂步骤（简版）
1. 设计 `AppState`（服务名、版本）并注入路由状态。
2. 定义 `/health` handler，返回 JSON 状态与版本。
3. 编写 `serve`：`TcpListener::bind` + `axum::serve`，记录监听日志。
4. CLI 集成：解析 `--addr`，构造状态，启动 Web 服务。
5. 单测：使用 `ServiceExt::oneshot` 验证 `/health` 返回 200。

## 🔗 代码落点
- 路由/入口/测试：`gitai-web/src/lib.rs`
- CLI 启动：`gitai-cli/src/main.rs`
- 文档示例：`README.md`
