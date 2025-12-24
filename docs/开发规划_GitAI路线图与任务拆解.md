# GitAI 后续开发规划：路线图与任务拆解（Roadmap）

> 创建时间：2025-12-18  
> 用途：把“评审结论 → 可执行开发计划”固化为可跟踪的任务清单  
> 建议更新节奏：每周回顾一次（补充 owner、状态、阻塞点与验收结果）
> v0.2+ 课程关联的细化任务清单：`docs/开发计划_v0.2+_一致性与工程化_课程关联任务清单.md`

## 0. 总目标与推进原则

### 总目标

把 GitAI 从“可调用的工具箱”推进为“真正的守护 Agent”：

- 能自动/半自动编排：变更发现 → 扫描 → 架构影响 → 策略决策 → 结果沉淀（Web/JSONL/日志）。
- 能把需求对齐落地：GitHub Issue/PR → 验收标准/目标描述 → Prompt/上下文注入。
- 能逐步升级架构感知：从 import 依赖 → 语义级（AST/符号）图谱与增量更新。

### 优先方向：先对接 GitHub（Read → Write → CI）

近期优先把需求对齐与交付链路与 GitHub 打通，按三步走：

1. **Read（只读）**：拉取 Issue/PR 内容，抽取验收标准/变更目标，注入到 guard 报告与 MCP 工具输出中。
2. **Write（写回）**：先以 PR comment（幂等更新）的形式写回 GitHub，形成可审计反馈回路。
3. **CI（自动化）**：在 GitHub Actions 中运行 guard，以 exit code 触发拦截（可选写回 Check Run 以便 required checks）。

### 推进原则（避免跑偏）

1. **先闭环后升维**：先让“守护”可用（有执行器与策略），再追求更细粒度语义与更炫 UI。
2. **先对齐再扩张**：文档承诺与实现能力保持一致；每个里程碑都要更新 README/Docs。
3. **契约优先**：MCP Tool 入参/出参、Web API schema、持久化 JSONL schema 统一并可验证（`validate_jsonl` 扩展）。
4. **可回归**：每个里程碑必须有最低限度的自动化回归（单测/集成脚本）。

## 1. 路线选择（必须先定）

### 方案 A：v0.1 产品化（推荐作为近期主线）

定位为“工具箱 + 可视化看板 + 基础守护闭环”，先把体验做扎实：

- 重点交付：`guard` 执行模式、策略决策、结果一致性、可观测性。
- tree-sitter/需求对齐做最小可用版本，不追求一次到位。

### 方案 B：快速追 PRD v1.0 全量能力

直接攻 tree-sitter 语义图谱 + 需求对齐 + Vue/WS，周期更长、风险更高，但最终形态更贴 PRD。

**建议**：先做 A（1~2 个里程碑），保证“可用 + 可演示 + 可迭代”，再逐步切到 B 的核心能力补齐。

## 2. 里程碑（Milestones）

> 里程碑的状态建议只用：Planned / In Progress / Done / Deferred

### M0：范围对齐 + 体验修复（1 周）

**目标**：让“文档、API、Demo”一致可靠，为后续开发打地基。

**交付物**
- 一份明确的 v0.1 范围说明（README/PROJECT_BRIEF 同步）。
- 修复 Web API 与 Dashboard 的契约不一致问题。
- `.gitaiignore` 的最小落地方案设计完成（可先只支持 rule id / path 前缀）。

**验收标准**
- `scripts/demo_workflow.sh` 与 `examples/integration_smoke.sh` 跑通且输出可理解。
- Web Dashboard 不再因为字段缺失报错（历史加载、详情展示、过滤一致）。

### M1：守护闭环执行器（Guard Runner）（1~2 周）

**目标**：把“工具箱”提升为“可执行的守护 Agent”。

**交付物**
- `gitai-cli guard`（或同名子命令）：
  - 自动收集变更（git diff / git status changed_files）。
  - 调用扫描与架构影响分析（本地直接调用 crate 能力，不依赖外部 MCP 客户端）。
  - 输出统一 JSON 报告（可写入 JSONL），并支持基于策略返回 exit code。
- 策略配置：例如 `--fail-on=critical` / `--max-high=0` / `--print=human|json`。

**验收标准**
- 在本仓库示例变更下，能稳定给出：扫描摘要、影响摘要、最终决策（allow/warn/block）。
- 结果可选推送到 Web（沿用 ingest/arch webhook 或新增统一 ingest）。

### M2：误报管理（.gitaiignore）+ 远程兜底（2 周）

**目标**：让安全扫描从“演示可用”走向“工程可用”。

**交付物**
- `.gitaiignore`：
  - 支持按规则 id / 文件路径 / 严重度进行忽略（最小集合即可）。
  - MCP + Web + Guard 统一生效。
- 远程兜底扫描通道（可用 `gitai-devtools` 模拟）：
  - 当本地 opengrep 不可用/超时/策略要求时，走远程 mock SAST API。

**验收标准**
- 给定 `.gitaiignore`，同一段代码的漏洞结果可被稳定过滤且有可解释的原因。

### M3：需求对齐最小闭环（2~3 周）

**目标**：把“需求对齐”从文档变成可演示能力。

**交付物**
- GitHub 对接（只读）：
  - Repo 识别：从 git remote 或显式参数得到 `owner/repo`。
  - 需求标识解析：从 branch/commit message/PR title/输入参数提取 `#123` 或 `owner/repo#123`。
  - 拉取 Issue/PR：标题、正文、labels、链接等（必要时包含 PR files 列表，服务 CI 场景）。
  - 验收标准抽取：从 Issue/PR body 中抽取 “Acceptance Criteria/验收标准/Checklist” 段落（不足则降级为摘要）。
- guard 关联需求：
  - guard 报告中包含 GitHub Issue/PR 的结构化字段与验收标准摘要，并在最终决策中引用（可解释 “为什么要改 / 改到什么程度算完成”）。
- MCP 能力暴露（择一先落地）：
  - Tool：例如 `github_issue_context`（GitHub），输入 issue 信息，返回结构化验收标准与摘要；
  - Prompts：实现 MCP `prompts/*`，让客户端可直接拉取“需求对齐提示词模板”（更贴 PRD）。

**验收标准**
- 输入 `owner/repo#123` 或 `--github-issue 123` 能得到可用的验收标准上下文，并能被 `suggest_fix` 或 guard 报告引用。

### M3.5：GitHub 写回（PR 评论 / Check Run）（1~2 周，可并行）

**目标**：让守护结果回到开发者最常用的界面（PR），形成可审计闭环。

**交付物**
- PR comment：以 Markdown 输出扫描摘要、影响摘要、决策与建议（支持幂等更新，避免刷屏）。
- Check Run（可选）：把决策作为 check 结论，支持 required checks（更适合“拦截”）。
- 权限与安全：
  - Token 通过 env 提供（默认 `GITHUB_TOKEN`），不打印、不落盘；
  - 文档明确 scopes 与 GitHub Actions `permissions` 配置。

**验收标准**
- 在 PR 场景下（本地或 Actions），能自动把报告写回 PR，并能在策略触发时阻断合并（required checks）。

### M4：架构引擎语义化 v1（tree-sitter）（长期主线，按语言拆）

**目标**：把架构分析从“import 依赖图”升级到“符号级图谱（Function/Class）”。

**建议分步**
- v1：Rust/Python/Java 任一语言先打通：解析定义与引用、构建 call graph、输出 impact chain。
- v2：增量更新：只重解析变更文件并更新图谱。
- v3：规则：循环依赖、分层违规、关键边变更告警等。

**验收标准**
- 给定一个小型示例工程，能输出 function/class 节点与调用/继承边，并能做影响链路查询。

### M5：Web 实时交互升级（可在 M1~M4 之间穿插）

**目标**：让人类开发者的体验与“守护”联动起来。

**交付物（按优先级）**
- 统一事件模型：changed / affected / findings / decision。
- 从 SSE → WebSocket（如需要）或保持 SSE 但支持“高亮变更/波及”。
- 架构图从 Mermaid 手动渲染 → 更可控的前端渲染（可先不引入 Vue，先实现本地静态资源打包）。

## 3. 任务清单（可直接拿来跟踪）

状态建议：TODO / Doing / Done / Blocked / Deferred

| ID | 优先级 | 里程碑 | 工作流 | 任务 | 状态 | 依赖 | 验收要点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| GITAI-001 | P0 | M0 | Docs | 明确 v0.1 范围并同步 README/PROJECT_BRIEF | Done | 方案选择 | 文档与实现不再明显冲突 |
| GITAI-002 | P0 | M0 | Web | 修复 `/scan/results` 返回结构与 dashboard JS 使用不一致 | Done | 无 | 历史加载/详情/过滤稳定 |
| GITAI-003 | P0 | M1 | CLI | 新增 `gitai-cli guard`（变更收集→扫描→架构→决策） | Done | GITAI-002 | 能输出 human/json 报告与 exit code |
| GITAI-004 | P1 | M1 | Core | 统一报告 schema（scan+arch+decision）并支持 JSONL 持久化 | Done | GITAI-003 | `validate_jsonl(kind=guard)` 可校验 |
| GITAI-005 | P1 | M1 | Web | 增加统一 ingest（或复用现有）接收 guard 报告并展示 | Done | GITAI-004 | Web 可查看守护运行记录（`/guard/dashboard`） |
| GITAI-006 | P0 | M2 | Scanner | `.gitaiignore` 解析与过滤（id/path/severity 最小集） | Done | GITAI-003 | 同输入可稳定过滤并可解释 |
| GITAI-007 | P1 | M2 | Devtools | mock SAST/DevOps API（先做 SAST 兜底） | Done | 无 | opengrep 不可用时可切远程 |
| GITAI-GH-001 | P0 | M3 | Infra | GitHub API Client：auth/base-url/UA/rate-limit/error model | Done | 无 | 纯单测覆盖 401/403/404/限流（不依赖外网/不启监听端口） |
| GITAI-GH-002 | P0 | M3 | CLI | Repo 识别：从 git remote 解析 `owner/repo`（支持 ssh/https） | Done | GITAI-GH-001 | 常见 remote 形态解析正确 |
| GITAI-GH-003 | P0 | M3 | CLI | 需求标识解析：`#123`/`owner/repo#123`/PR number 输入与自动识别 | Done | GITAI-GH-002 | 能从 branch/commit/参数提取并可关闭自动 |
| GITAI-GH-004 | P0 | M3 | Core | 验收标准抽取：从 Issue/PR body 提取 AC/Checklist（不足则摘要） | Done | GITAI-GH-001 | 对多种 Markdown 写法有稳定输出 |
| GITAI-GH-005 | P0 | M3 | CLI | guard 报告注入 GitHub 需求上下文（issue/pr + AC 摘要） | Done | GITAI-003 | 报告可解释“对题”与决策依据 |
| GITAI-GH-006 | P1 | M3 | MCP | `github_issue_context` Tool（GitHub）或 `prompts/*`（择一先落地） | Done | GITAI-GH-004 | LLM 可直接拿到结构化 AC 上下文 |
| GITAI-GH-007 | P1 | M3.5 | CLI | GitHub 写回：PR comment（Markdown，幂等更新） | Done | GITAI-GH-001 | 同一 PR 反复运行不会刷屏 |
| GITAI-GH-008 | P2 | M3.5 | CLI | GitHub 写回：Check Run（可选，用于 required checks） | Done | GITAI-GH-007 | 可在 Actions 中作为 required check |
| GITAI-GH-009 | P1 | M3.5 | Docs | GitHub Actions 示例：workflow + permissions + 使用说明 | Done | GITAI-GH-007 | copy/paste 可跑通 |
| GITAI-008 | P2 | Deferred | Devtools | mock DevOps：按 Story ID 返回验收标准（后续再做） | Deferred | 无 | 暂不阻塞 GitHub 主线 |
| GITAI-009 | P2 | Deferred | MCP | DevOps 需求对齐能力暴露（后续再做） | Deferred | GITAI-008 | 暂不阻塞 GitHub 主线 |
| GITAI-010 | P2 | Deferred | CLI | guard 报告关联 Story ID（非 GitHub） | Deferred | GITAI-009 | 暂不阻塞 GitHub 主线 |
| GITAI-011 | P1 | M0/M1 | MCP | 补齐 `resources/*`、`prompts/*`（最小实现） | Done | 方案选择 | 与 PRD 对齐，便于上下文注入 |
| GITAI-012 | P2 | M4 | Arch | tree-sitter 语义图谱 v1：选定 1 门语言先打通 | Done | GITAI-003 | Rust：输出符号级节点/边 + impact（`granularity=symbol`） |
| GITAI-013 | P2 | M4 | Arch | 增量更新 v1（只更新变更文件） | Done | GITAI-012 | Rust：符号图谱缓存（`.cache/gitai/rust_symbol_graph_v1.json`），复用未变更文件的解析结果 |
| GITAI-015 | P2 | M4 | Arch | SymbolGraph schema v1（版本化契约） | Done | GITAI-013 | MCP 输出 `symbol_graph`（`SymbolGraphV1`）+ `validate_jsonl(kind=symbol_graph)` |
| GITAI-014 | P2 | M5 | Web | 架构/扫描/决策统一事件模型并实时高亮 | Done | GITAI-005 | UI 能看到“改了哪、影响谁、风险如何” |

## 4. 风险与依赖（提前写清，避免中途踩坑）

- **Scope 不清导致返工**：先定方案 A/B，并同步所有对外文档。
- **tree-sitter 工程量大**：建议先单语言 v1 验证，再扩语言与增量。
- **并发与协议复杂性**：MCP 并发处理与 stdio 写回需要谨慎设计（保持可测与可回滚）。
- **Web 前端路线选择**：短期可继续内嵌 HTML，长期再引入 Vue/Vite，避免同时做“架构/需求/前端”三线拉扯。
- **GitHub 限流与权限**：需要处理 rate limit/403/404；明确 token scopes；在 Actions 中声明 `permissions`，避免默认权限不足导致失败。
- **写回幂等性**：PR comment/check-run 必须可重复运行且不刷屏（用标记或按 SHA 更新）。
