# AI Agent 视角实现评审：重复与“简易实现”清单（v0.1）

> 目的：从“AI Agent 可用性/可信度”的角度，审视 GitAI 当前实现是否达成其宣传目标；并把 **重复实现**、**演示级/简易实现** 与 **一致性风险** 先落盘，便于后续系统性优化。  
> 评审时间：2025-12-23  
> 范围：本仓库当前工作区代码 + `README.md` / `docs/PROJECT_BRIEF.md` / `docs/GitAI项目说明.md` / `docs/评审报告_GitAI现状与差距分析.md` / `docs/开发规划_GitAI路线图与任务拆解.md`

## 0. TL;DR（结论先行）

- 作为“面向外部 LLM 的工具箱 + 守护执行器（guard）+ 结果看板”的 **v0.1 形态**：已经能形成可运行闭环（CLI/MCP/Web/GitHub 写回）。
- 作为宣传里“生产级 Agent”（高并发路由、语义级多语言架构图、实时高亮/可视化、DevOps 需求对齐）：仍明显偏 **演示/教学驱动**，尤其在 **扫描编排一致性**、**fallback/兜底策略**、**Web SSE 事件模型**、**架构语义范围** 上差距较大。
- 当前最影响“像 Agent”的不是功能数量，而是 **契约一致性** 与 **重复实现导致的行为分叉**：同一能力在 CLI/MCP/Web 三条路径上存在不同的引擎组合与错误表达，容易让人/LLM 得到冲突结论。

---

## 1. 宣传目标 vs 真实能力（以“可验证行为”为准）

### 1.1 宣传/设想来源（摘要）

来自 `README.md` / `docs/GitAI项目说明.md`（PRD）/ `docs/PROJECT_BRIEF.md` 的共同叙事可概括为：

1) 安全风险防护：硬编码密钥、SQLi/XSS 等；支持 diff 级快扫；opengrep/semgrep 规则；不可用时兜底。  
2) 架构质量守护：依赖图 + 爆炸半径；更长期是 tree-sitter AST → Function/Class 符号级图谱 + 增量更新。  
3) 需求对齐验证：追溯到工单/需求（PRD 偏 DevOps story；当前路线偏 GitHub Issue）。  
4) Agent 接入形态：MCP Tools/Resources/Prompts + Web 实时看板（PRD 偏 Vue/WebSocket；当前更多是内嵌 Dashboard + SSE）。  
5) 工程承诺：性能、并发、稳定契约、可观测性。

### 1.2 当前可验证能力（“能跑通”的部分）

- **CLI：`gitai-cli guard`** 能把“变更发现 → 扫描 → 架构/需求上下文 → 决策 →（可选）写回 GitHub”串起来，并产出结构化 `GuardReport`。
- **MCP：`gitai-cli mcp`** 可对外暴露工具（scan/arch/validate_jsonl/suggest_fix/github_issue_context 等）并可通过 webhook 把结果推送 Web。
- **Web：`gitai-cli web`** 提供 scan/arch/guard 的 ingest、分页查询与 SSE 看板（内嵌 HTML/JS）。
- **远程兜底扫描（mock）**：支持 `GITAI_REMOTE_SAST_URL` + `gitai-devtools serve-sast`，在本地 opengrep 不可用或失败时追加远程结果。

### 1.3 “是否达成宣传效果”的判定（Agent 视角）

如果把“宣传效果”拆成三个层次：

- **L0：可调用工具箱**（LLM 能调用工具拿到结果）→ 基本达成。
- **L1：可执行守护闭环**（能在 CI/本地稳定跑并给出阻断/告警决策）→ 基本达成（guard 已落地）。
- **L2：可信 Agent（行为一致 + 结果可解释 + 可演进）** → 目前仍偏“演示级”，核心阻碍是：
  - 同一能力在不同入口（CLI/MCP/Web）行为不同；
  - fallback/remote/ignore 的表达与契约不统一；
  - Web SSE/前端事件模型还是“快照广播”；
  - 语义架构与 DevOps 需求对齐仍与 PRD 目标差距明显。

---

## 2. 关键差距（以“Agent 体验”为中心）

### 2.1 一致性（Consistency）差距：同一输入，不同入口得到不同结论

典型场景：同样一段代码/路径

- MCP `scan_opengrep`：Native(Tree-sitter) + Mock(关键词) **总是运行**，opengrep 可用则追加；opengrep 不可用/失败则追加 `SCAN_FALLBACK`，并在满足条件时追加远程 SAST 结果。
- CLI `guard`：Native + Mock **总是运行**；opengrep 不可用时只给 warning + `used_fallback=true`（但不一定产出 `SCAN_FALLBACK` finding）；远程 SAST 失败只给 warning（不产生 `REMOTE_SAST_FALLBACK` finding）。
- Web `/scan/submit`：只跑 opengrep（成功）或 Mock + `SCAN_FALLBACK`（失败）；**不跑 NativeScanner**；远程 SAST 失败会产生 `REMOTE_SAST_FALLBACK` finding。

这种“入口分叉”会导致：
- LLM 在 MCP 里看到一组 findings，但 guard 决策里另一组；
- Web 看板展示的“实时扫描”与 guard 推送的扫描统计不一致；
- `.gitaiignore` 与 fallback 的解释口径不同，降低信任。

### 2.2 契约（Contract）差距：可被机器消费的稳定结构不足

虽然 `GuardReport`/`SymbolGraphV1` 已有结构化契约，但仍存在：
- scan 侧在 MCP/Web 主要返回“文本 + JSON 数组”，缺少统一 envelope（engine、fallback、remote_used、warnings、suppressed 等元信息的稳定字段）。
- Web SSE 直接广播完整数组（或列表快照），事件 schema 非版本化，难以做增量 UI 与兼容升级。

### 2.3 “生产级”承诺缺口：缺少可量化验证与治理闭环

README/PRD 里出现的性能/并发目标目前缺少：
- 基准/压测脚本与结果；
- 指标（成功率/P99/拒绝率）；
- 明确的并发模型（尤其 MCP stdio 单线程消息循环）。

---

## 3. 重复实现清单（建议优先消灭：它们会制造行为分叉）

> 目标：把“重复代码”当作“行为分叉的根源”来处理。优先级按对一致性影响排序。

### P0：扫描编排/兜底策略重复（且互相不一致）

1) **fallback_error / remote_error 生成逻辑重复**  
   - `gitai-mcp/src/tools/mock_scan.rs`：`fallback_error` / `remote_error`  
   - `gitai-web/src/lib.rs`：`fallback_error` / `remote_error`  
   - `gitai-cli/src/guard.rs`：`fallback_error`（以及 used_fallback/fallback_reason 生成）
   - 影响：同一错误在不同入口的严重度/描述/是否生成 finding 可能不一致；后续改文案或策略要改三处。
   - 建议：在 `gitai-scanner` 提供统一的 `ScanFallbackEvent`（或构造函数）+ `to_vulnerability()`，三处共享。

2) **扫描引擎组合重复（Native/Mock/Opengrep/Remote 的组合不同）**  
   - MCP：`gitai-mcp/src/tools/mock_scan.rs`（Native+Mock always；opengrep optional；remote conditional）  
   - CLI：`gitai-cli/src/guard.rs`（Native+Mock always；opengrep optional；remote mode=off/auto/always）  
   - Web：`gitai-web/src/lib.rs`（Opengrep or Mock；无 Native）  
   - 影响：核心能力跨入口不一致，导致“守护结果”不可预测。
   - 建议：把“扫描编排”抽到单点（如 `gitai-scanner::pipeline`），入口只做 I/O 与参数映射。

3) **.gitaiignore root 推断与 apply 逻辑重复**  
   - `gitai-mcp/src/tools/mock_scan.rs`: `infer_ignore_root` + apply  
   - `gitai-web/src/lib.rs`: `infer_ignore_root` + `apply_gitaiignore`  
   - CLI guard 内也有 load/apply/统计 suppressed 的逻辑  
   - 影响：忽略规则的边界（root、路径前缀匹配）容易不一致；抑制统计口径不同。
   - 建议：在 `gitai-scanner`/`gitai-core` 提供统一 `IgnoreContext`（root+warnings+apply）API。

4) **远程 SAST client/env 解析重复**  
   - `gitai-devtools/src/sast.rs`: `SastClient::from_env()`（env 入口）  
   - `gitai-cli/src/guard.rs`: `build_remote_sast_client`（CLI flag + env 混合）  
   - 影响：超时/token/url 归一化逻辑可能分叉；后续加 header/重试要改多处。
   - 建议：把 CLI 覆盖项抽成 `SastClientConfig { url, token, timeout }`，复用一个构造流程。

### P1：依赖/架构解析链路存在“同名但不同实现/选择”

5) **DiscoveryEngine 的 parser 注册顺序在不同工具里不一致**  
   - `gitai-mcp/src/tools/architecture.rs`: `BasicRegexParser` 后注册 `AstParser`（Rust 会被 AST 覆盖）  
   - `gitai-mcp/src/tools/suggest_fix.rs`: `AstParser` 后注册 `BasicRegexParser`（Rust 会被 regex 覆盖）  
   - 影响：同一 repo 的依赖图可能在不同 tool 里不一致，导致“影响分析/依赖上下文”分叉。
   - 建议：把 parser 选择策略（按语言/稳定性）固化为单函数，禁止调用侧随意排列。

6) **git status 变更发现逻辑重复**  
   - `gitai-core/src/graph/discovery.rs`: `discover_git_changes(root: &str) -> Vec<String>`  
   - `gitai-cli/src/guard.rs`: 自己实现了一套 `git status --porcelain=v1` 解析  
   - 影响：边界行为（rename/删除/特殊字符）处理可能不一致。
   - 建议：合并为 `gitai-core` 的一个可复用实现（可返回 warnings/错误信息）。

### P2：Mock/规则集重复（可暂缓，但要有规划）

7) **MockScanner 与 devtools mock SAST 的规则高度重复**  
   - `gitai-scanner/src/lib.rs`: `MockScanner`（G-xxx）  
   - `gitai-devtools/src/sast.rs`: `mock_scan`（REMOTE-xxx）  
   - 影响：同一关键字产生两套 ID/严重度；后续扩规则要同步两处。
   - 建议：把“演示规则集”抽成共享 rulepack（同一套规则可输出不同前缀/engine）。

---

## 4. 简易/演示实现清单（必须承认它们是“课程/演示取舍”）

> 这些不一定是“错”，但需要在文档/契约里明确边界，避免被误当作“生产级能力”。

### P0：MCP 并发与主循环是“演示版”

- `gitai-mcp/src/server.rs`：`run_once` 明确标注“简化版，用于演示”，消息处理是串行的。  
  风险：PRD 的“并发处理多个 tool call”在服务端模型上并未真正成立；长耗时 tool 会阻塞后续请求。

### P0：Web SSE 事件模型是“快照广播”

- `gitai-web/src/lib.rs`：`ScanStore/GuardStore/ArchStore` 使用 `watch` 广播完整列表快照；前端也按“全量替换渲染”。  
  风险：数据量增大时性能下降；无法做增量 UI；事件契约不版本化。

### P1：安全扫描的“兜底规则”仍然偏关键字/启发式

- `gitai-scanner/src/lib.rs`：`MockScanner`（关键词 + 极少量简单 pattern）。  
- `gitai-scanner/src/native.rs`：规则数量有限，且部分仍是启发式（例如 Python `shell=True` 是字符串扫描）。  
- `gitai-devtools/src/sast.rs`：远程 mock 规则与本地 mock 高度相似。  
  风险：误报/漏报都很高；“真实扫描”严重依赖 opengrep + semgrep-rules 的外部环境。

### P1：架构分析的语义范围与 PRD 仍有距离

- `gitai-core` 当前主要提供：
  - import/文件级依赖图（regex + 部分 AST 解析）；  
  - Rust 的符号图谱 v1（query + cache）。  
  - 多语言 Function/Class 级 call/inherit 图谱仍未形成统一能力。  
  风险：对“爆炸半径”的解释粒度有限；跨语言一致性不足。

### P2：前端实现路线是“内嵌 HTML/JS + CDN”

- 内嵌 Dashboard 易于演示，但对“生产部署”（CSP、离线、审计、资产版本）不友好；CDN 依赖也会影响离线/企业环境。

---

## 5. 这是否真的“像一个 Agent”？（更具体的判据）

从 AI Agent 工程视角，一个“像 Agent 的系统”通常至少满足：

1) **入口一致**：同样输入在不同触发点（CLI/MCP/Web/CI）得到一致的结论与解释。  
2) **可被机器消费的稳定契约**：schema 版本化；错误/兜底可结构化表达；可增量升级。  
3) **可观测性与可回归**：关键路径能测；行为变化能被测试捕获；性能/并发有证据。  
4) **策略可配置且可解释**：阻断/降级/兜底逻辑对人/LLM 都透明。  

现状：1) 与 2) 是最主要短板（由重复实现带来的行为分叉放大）。

---

## 6. 优化路线图（按“先一致性→再能力→再体验”排序）

### P0（建议优先做，成本不高但收益极大）

1) **抽出统一扫描编排（pipeline）**：在 `gitai-scanner` 建立单一入口函数  
   - 输入：`ScanInputs { files/snippet, mode, remote, ignore_root, limits }`  
   - 输出：`ScanEnvelope { engine, findings, suppressed, warnings, fallback }`（版本化）  
   - CLI/MCP/Web 只负责参数映射与 I/O。

2) **统一 fallback/remote/ignore 的结构化表达**  
   - 让 UI/LLM 不靠“从 findings 数组里找特殊 id”去推断状态；而是靠 envelope 字段。

3) **统一 DiscoveryEngine parser 选择策略**  
   - 固化“哪些语言用 AST/哪些用 regex；注册顺序不允许调用侧随意排列”，并加测试保证一致。

### P1（中期补齐，让“宣传目标”更可信）

4) **MCP 处理模型升级**：从 demo loop 走向可控并发（至少：tool call 并发 + 统一超时/取消）。  
5) **Web 事件模型升级**：从快照广播 → 增量事件（envelope + event_type + version）。  
6) **NativeScanner 规则包规划**：明确“哪些规则由 native 承担、哪些依赖 opengrep、哪些作为演示”；避免 mock/native/remote 三套重复增长。

### P2（长线能力）

7) **DevOps story provider**：补齐 PRD 的 FR-4.1/4.2（可先 mock，再抽象 provider）。  
8) **多语言符号级图谱**：从 Rust 扩展到 1 门主流语言（TS/Python）形成真正“语义级爆炸半径”。

---

## 7. 建议的后续工作方式（避免再次“写得很大/做得很小”）

- 文档层：继续坚持“目标/实现分层描述”，并在 README 明确 v0.1 的真实边界。  
- 工程层：优先消灭重复实现（让行为一致），再扩能力（规则/图谱），最后追求 UI 体验（Vue/WS）。  
- 测试层：把“跨入口一致性”写成回归测试（同一输入在 CLI/MCP/Web 的 envelope 关键字段一致）。

