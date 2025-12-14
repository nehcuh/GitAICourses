# 第09课 Dashboard 实时过滤与 SSE

## 知识点与目标
- 前端展示：历史加载 + 实时 SSE 合流，过滤/详情卡片。
- 接口使用：
  - `/scan/results`：加载历史，支持 severity/path/q 过滤，分页。
  - `/scan/events`：SSE 实时更新。
  - `/scan/dashboard`：内置前端页面（暗色卡片、筛选输入、详情侧栏）。
- 交互逻辑：初始加载 `/scan/results`，SSE 更新合并；筛选后渲染列表并展示首条详情。

## 代码定位
- `gitai-web/src/lib.rs`: Dashboard HTML/SSE JS、过滤/详情渲染。
- 样式与交互：内嵌 `<style>`/`<script>`，SSE 连接、去重合并、筛选。

## 实战步骤
1. 启动 Web：`cargo run -p gitai-cli -- web --addr 127.0.0.1:8080`
2. 浏览器打开 `http://127.0.0.1:8080/scan/dashboard`
3. 提交扫描 `/scan/submit` 或 Webhook `/scan/ingest`，观察实时卡片更新；使用过滤输入筛选结果。

## 提交提示
- 建议提交：`feat(web): improve dashboard with history + SSE + filters`。

