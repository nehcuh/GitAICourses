# GitAI 项目评审报告：现状、差距与建议（v0.1）

> 评审时间：2025-12-18  
> 更新：2025-12-22（跟随仓库实现进展同步）  
> 评审范围：本仓库当前工作区代码与文档（以 `docs/GitAI项目说明.md` 为“唯一事实来源”）  
> 评审目标：判断项目是否达到设想效果；明确缺失点与优先级；给出可落地的改进方向

## 1. 设想目标（来自 PRD/README）

项目愿景是一个面向 AI 编程助手（Claude/Cursor 等）的“副驾驶 + 审计员”：

1. **安全风险防护**：对 AI 生成/修改的代码进行扫描，识别硬编码密钥、SQLi/XSS 等。
2. **架构质量守护**：构建依赖关系图与“爆炸半径”，检测循环依赖/分层违规。
3. **需求对齐验证**：把代码变更追溯到业务需求（Story/Issue），注入验收标准，避免“做对题”失败。

并通过 MCP 协议提供 Tools/Resources/Prompts，并配套 Web Dashboard 实时可视化。

## 2. 当前实现概览（代码真实能力）

### 2.1 入口与运行形态

- `gitai-cli`：
  - `gitai-cli mcp`：以 stdio 形式启动 MCP 服务（支持 `--once` 单次消息调试）。
  - `gitai-cli web`：启动 Axum Web 服务（健康检查、扫描与架构结果展示、SSE）。
  - `gitai-cli guard`：本地/CI 守护执行器（变更→扫描→结构→需求→决策），可选写回 PR comment / Check Run。

### 2.2 MCP（协议与工具箱）

- 已实现握手、`tools/list`、`tools/call` 的 MCP 最小闭环。
- 已提供工具：
  - `echo`：连通性测试
  - `scan_opengrep`：opengrep/semgrep-rules 扫描（不可用时回退 mock 规则）
  - `architecture_summary`：依赖影响摘要（支持输入 edges/files 或 auto 扫描）
  - `architecture_graph`：依赖图构建（同上）
  - `github_issue_context`：读取 GitHub Issue 并抽取验收标准（AC/checklist）
  - `validate_jsonl`：校验 JSONL 持久化文件
  - `suggest_fix`：把漏洞结果组装为可直接投喂 LLM 的修复提示词/上下文 JSON

### 2.3 Scanner（安全扫描引擎）

- `gitai-scanner` 具备两种路径：
  - `OpengrepScanner`：调用外部 opengrep/semgrep 输出 JSON（支持超时控制）。
  - `MockScanner`：基于关键词规则的演示级扫描（并在真实扫描不可用时作为兜底）。

### 2.4 Web（结果存储与可视化）

- 具备 `/health`、`/scan/submit`、`/scan/results`、`/scan/events`（SSE）、`/scan/dashboard` 等。
- 架构侧具备 `/arch/graph`、`/arch/events`（SSE）、`/arch/dashboard`（Mermaid 本地页面，使用 CDN 加载）。
- 支持 JSONL 持久化、基础 token 鉴权（部分接口）、并发/速率/超时限制（可选）。

## 3. PRD 需求达成矩阵（核心差距一眼看清）

说明：
- **Done**：基本实现并可运行验证
- **Partial**：有雏形/替代实现，但与 PRD 有偏差或缺关键能力
- **Missing**：未实现或仅占位

| 模块 | 需求 | 目标摘要 | 当前状态 | 备注（差距点） |
| --- | --- | --- | --- | --- |
| MCP Core | FR-1.1 | stdio 接入 Claude/Cursor | Done | 基本可用 |
| MCP Core | FR-1.2 | Tools/Resources/Prompts 注册 | Done | 支持 `resources/list/read` 与 `prompts/list/get`，并提供默认资源与模板 |
| MCP Core | FR-1.3 | 并发路由多个 Tool Call | Partial | 逻辑可并发（spawn_blocking/异步 webhook），但服务端处理模型偏“单条消息串行” |
| MCP Core | FR-1.4 | 错误标准化映射 JSON-RPC | Partial | 大体具备，但需系统化（错误码、上下文、可观测性） |
| Scanner | FR-2.1 | Diff/片段毫秒级扫描（opengrep） | Done | opengrep 可用时走真实扫描；不可用回退 mock |
| Scanner | FR-2.2 | 异步全项目扫描 + 内存缓存 | Partial | MCP 支持目录扫描；但“全量异步任务 + 缓存/分页”未形成产品化闭环 |
| Scanner | FR-2.3 | 远程 SAST 兜底（可配置） | Done | 支持 `GITAI_REMOTE_SAST_URL` 远程兜底；提供 `gitai-devtools serve-sast` mock 服务 |
| Scanner | FR-2.4 | `.gitaiignore` 误报管理 | Done | 支持按 `id/path/severity` 忽略，并在 guard 报告中可解释原因 |
| Arch | FR-3.1 | tree-sitter 多语言 AST 解析 | Missing | 依赖已声明，但未形成 AST/语义解析落地 |
| Arch | FR-3.2 | Function/Class 级图谱（Call/Inherit） | Missing | 目前更接近“文件/模块 import 依赖图” |
| Arch | FR-3.3 | 增量更新（只更新变更文件） | Missing | 目前按请求重建/重扫 |
| Arch | FR-3.4 | 影响分析（上下游链路） | Partial | 已实现“传递依赖闭包影响”，但粒度与语义不达标 |
| Req | FR-4.1 | 解析 Story ID（DEV-123） | Missing | 未落地 |
| Req | FR-4.2 | 模拟连接 DevOps 拉验收标准 | Missing | `gitai-devtools` 已提供 mock SAST；DevOps Story/AC provider 仍未实现 |
| Req | FR-4.3 | Prompt 模板注入验收标准 | Done | MCP prompts 已落地（`requirements_alignment`/`secure_fix`）可注入验收标准 |
| Web | FR-5.1 | Web Server + React/Vue 前端 | Partial | Web Server 有；前端为内嵌 HTML（非 Vue/React 工程） |
| Web | FR-5.2 | D3/Cytoscape 拓扑图 | Missing | 目前为 Mermaid 手动渲染 |
| Web | FR-5.3 | WebSocket 高亮变更与波及 | Partial | 当前主要是 SSE；Guard Dashboard 已展示 changed/affected/findings/decision，WebSocket 未实现 |

## 4. 关键问题（从“Agent 视角”看为什么没达成设想）

### P0：已补齐“守护闭环执行器”（从“工具箱”到“可执行 Agent”）

PRD 描述的是“提交前拦截并扫描”，本质需要一个**可被调用/可自动运行**的执行模式，把：

`git diff / changed_files → 扫描 → 架构影响 → 策略决策（提醒/阻断/降级） → 结果写入 Web/日志`

闭环跑通。

现状：已通过 `gitai-cli guard` 落地编排与策略（并支持 GitHub Issue 需求注入、PR Comment/Check Run 写回），整体形态更接近“可执行 Agent”。

### P0：需求对齐已落地 GitHub v0（但 PRD 的 DevOps Story 路线仍缺）

当前已支持 GitHub Issue 作为需求来源，并可抽取验收标准（AC/checklist）注入 guard/LLM 上下文。
但 PRD 里“DevOps Story ID / 模拟平台”路线仍未实现（可作为后续扩展 Provider）。

### P0：架构引擎与 PRD 的语义要求差距大

PRD 需要 tree-sitter AST、Function/Class 级图谱、增量更新；目前已补齐 **Rust symbol graph v1**
与增量缓存（只重解析变更文件），但多语言语义图谱与更丰富的架构规则仍有差距。

### P1：文档承诺与实现不一致，影响可信度与协作成本

README/PROJECT_BRIEF 已与当前实现对齐（内嵌 Dashboard + SSE，远程 SAST mock 等）；PRD 中的 Vue/WebSocket
等更偏长期目标，建议保持“目标/实现”分层描述，避免外部预期落空。

### P1：Web API 与 Dashboard JS 存在契约不一致风险

`/scan/results` 与 Dashboard 字段已对齐，并补齐历史/过滤；后续重点是持续用集成测试防回归。

## 5. 建议结论（最小成本把项目推到“像一个 Agent”）

1. **先做一次目标对齐**：明确 v0.1 的真实范围（工具箱+看板）或按 PRD 补齐；避免“写得很大/做得很小”持续消耗信任。
2. **优先补齐“守护闭环执行器”**：新增 `gitai-cli guard`（或同类模式）把 diff/变更编排起来，并输出结构化报告与 exit code，立刻把“概念”变成“行为”。
3. **随后补两块决定性能力**：需求对齐（FR-4）与语义级架构（FR-3 tree-sitter），再去追求 Vue/WS 的完整体验。
