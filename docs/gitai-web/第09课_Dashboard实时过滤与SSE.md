# 第09课 Dashboard 实时过滤与 SSE

## 知识点与目标
- 前端展示：历史加载 + 实时 SSE 合流，过滤/详情卡片。
- 接口使用：
  - `/scan/results`：加载历史，支持 severity/path/q 过滤，分页。
  - `/scan/runs`：列出历史扫描 Run（scan_id/时间/source/数量）。
  - `/scan/history`：按 Run 查看历史（支持 scan_id + severity/path/q + 分页）。
  - `/scan/suggest_fix`：对选中的漏洞生成 `suggest_fix` 修复提示（prompt + snippets）。
  - `/scan/events`：SSE 实时更新。
  - `/scan/dashboard`：内置前端页面（暗色卡片、筛选输入、详情侧栏）。
- 交互逻辑：
  - `View: Latest`：初始加载 `/scan/results`，SSE 更新合并；筛选后渲染列表并展示首条详情。
  - `View: History`：先加载 `/scan/runs`，选择某个 `scan_id` 后请求 `/scan/history?scan_id=...`。

## 代码定位
- `gitai-web/src/lib.rs`: Dashboard HTML/SSE JS、过滤/详情渲染。
- 样式与交互：内嵌 `<style>`/`<script>`，SSE 连接、去重合并、筛选。

## 实战步骤
1. 启动 Web：`cargo run -p gitai-cli -- web --addr 127.0.0.1:8080`
2. 浏览器打开 `http://127.0.0.1:8080/scan/dashboard`
3. 提交扫描 `/scan/submit` 或 Webhook `/scan/ingest`，观察实时卡片更新；使用过滤输入筛选结果。
4. 切换 `View: History (by run)`，选择某个 run，查看该次扫描的历史结果。
5. 点击右侧「AI 修复建议」：前端会 `POST /scan/suggest_fix`，显示 prompt 与代码片段（仅生成提示，不会直接改代码）。

## 从零到一实践步骤
1) 启动 Web 并开启持久化（可选）：`SCAN_STORE_PATH=/tmp/scan_results.jsonl cargo run -p gitai-cli -- web --addr 127.0.0.1:8080`。
2) 打开 Dashboard：`http://127.0.0.1:8080/scan/dashboard`，确认初始加载的历史记录显示正常。
3) 提交新的扫描（submit 或 ingest），观察页面实时新增卡片；尝试 severity/path/q 过滤。
4) 若启用鉴权（`SCAN_INGEST_TOKEN`），确保前端请求带 token（或只在服务器端 ingest）。
5) 验证 SSE：在浏览器控制台观察 EventSource 连接状态；中断网络后自动重连应恢复推送。

## 提交提示
- 建议提交：`feat(web): improve dashboard with history + SSE + filters`。
