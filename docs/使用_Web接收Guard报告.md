# 使用 Web 接收 Guard 报告（/guard）

> 目标：把 `gitai-cli guard` 的输出（`GuardReport` JSON）写入 `gitai-web`，并在 Web 中查看历史记录与实时更新。

## 1. Web 端接口

- `POST /guard/ingest`：接收 `GuardReport` JSON（请求体即报告本身）
  - 可选鉴权：`Authorization: Bearer <GUARD_INGEST_TOKEN>` 或 `x-guard-token: <GUARD_INGEST_TOKEN>`
- `GET /guard/results?offset=&limit=`：分页返回 `{ total, items: GuardReport[] }`
  - 如开启 `GUARD_INGEST_TOKEN`，需要附加 `auth=<token>`
- `GET /guard/events`：SSE 推送 `GuardReport[]`（当前为未鉴权；生产建议由网关/代理保护）
- `GET /guard/dashboard`：本地演示仪表盘

## 2. 环境变量

- Web 存储（可选持久化）：
  - `GUARD_STORE_PATH=/tmp/guard_reports.jsonl`（JSONL：每行一个 `GuardReport`）
- Web 鉴权（可选）：
  - `GUARD_INGEST_TOKEN=your_token`
- CLI 推送（可选）：
  - `GUARD_WEBHOOK_URL=http://127.0.0.1:8080/guard/ingest`
  - 如 Web 开启 token，CLI 侧也需要同一个 `GUARD_INGEST_TOKEN`

## 3. 快速上手（本地）

启动 Web：
```bash
export GUARD_STORE_PATH=/tmp/guard_reports.jsonl
# export GUARD_INGEST_TOKEN=secret_if_needed
cargo run -p gitai-cli -- web --addr 127.0.0.1:8080
```

运行 Guard 并推送到 Web：
```bash
export GUARD_WEBHOOK_URL=http://127.0.0.1:8080/guard/ingest
# export GUARD_INGEST_TOKEN=secret_if_needed
cargo run -p gitai-cli -- guard
```

查看：
```bash
open http://127.0.0.1:8080/guard/dashboard
# 如开启 token：
# open "http://127.0.0.1:8080/guard/dashboard?auth=secret_if_needed"
```

## 4. JSONL 校验（MCP）

`GUARD_STORE_PATH` 使用 JSON Lines 存储，可用 MCP 工具校验：
```json
{
  "name": "validate_jsonl",
  "arguments": { "path": "/tmp/guard_reports.jsonl", "kind": "guard" }
}
```
