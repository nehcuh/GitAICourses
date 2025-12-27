# GitAI Architecture Deep Dive Documentation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** 生成一份基于代码阅读的架构深潜文档，包含架构图、业务逻辑图、核心节点与上下游依赖，便于后续开发对照。

**Architecture:** 以 workspace crate 依赖为“静态骨架”，再结合入口（CLI/Web/MCP）到核心域模型（gitai-core）与扫描编排（gitai-scanner）的“运行时数据流”，输出 Mermaid 图与关键节点清单。

**Tech Stack:** Rust workspace (`cargo metadata`)、Mermaid（Markdown 图）、ripgrep/grep（离线检索）、Cargo tests（本地验证）。

---

### Task 1: 收集 workspace 依赖骨架（crate-level）

**Files:**
- Create: `docs/ARCHITECTURE_DEEP_DIVE.md`
- Reference: `Cargo.toml`, `ARCHITECTURE.md`

**Step 1: 输出 workspace 元数据（离线）**

Run: `cargo metadata --no-deps --format-version 1 > /tmp/gitai-metadata.json`
Expected: `/tmp/gitai-metadata.json` 生成成功，包含 7 个 workspace members。

**Step 2: 归纳 crate 依赖关系并画 Mermaid 图**

Expected: `graph TD`/`graph LR` 形式的 crate 依赖图，包含：
- `gitai-core` 为底座
- `gitai-scanner` 依赖 `gitai-core`（与 `gitai-devtools`）
- `gitai-mcp` 依赖 `gitai-core`/`gitai-scanner`/`gitai-github`/`gitai-devtools`
- `gitai-web` 依赖 `gitai-mcp`/`gitai-scanner`/`gitai-core`/`gitai-devtools`
- `gitai` 依赖上述多数 crate（作为统一入口）

---

### Task 2: 深读核心域模型与关键数据结构（core nodes）

**Files:**
- Read: `gitai-core/src/lib.rs`
- Read: `gitai-core/src/report.rs`
- Read: `gitai-core/src/security.rs`
- Read: `gitai-core/src/provider.rs`
- Read: `gitai-core/src/graph/*`

**Step 1: 列出核心“业务对象/协议对象”**

Expected: 文档中至少覆盖：
- `ScanEnvelopeV1`（扫描输出 envelope）
- `Vulnerability`/`Location`/`Severity`
- `GuardReport`（变更门禁输出）
- `SourceGraph`/`SourceEdge`、`ImpactAnalyzer`/`ImpactResult`
- `RequirementContext`（需求上下文）

**Step 2: 画“核心对象关系图”**

Expected: Mermaid `classDiagram` 或 `flowchart`，标注字段/关系与主要产出面（Web/MCP/CLI）。

---

### Task 3: 深读扫描编排与工具入口（runtime flows）

**Files:**
- Read: `gitai-scanner/src/pipeline.rs`
- Read: `gitai-scanner/src/native.rs`
- Read: `gitai-scanner/src/mock.rs`
- Read: `gitai-scanner/src/lib.rs`
- Read: `gitai-mcp/src/tool.rs`
- Read: `gitai-mcp/src/server.rs`
- Read: `gitai-mcp/src/tools/*`
- Read: `gitai-web/src/lib.rs`
- Read: `gitai/src/main.rs`
- Read: `gitai/src/guard.rs`

**Step 1: 输出“统一扫描 pipeline”业务流图**

Expected: Mermaid `sequenceDiagram` 或 `flowchart`，覆盖：
- 输入：`ScanInputs::{Snippet, Files, Path}`
- 引擎：native/mock/opengrep/remote 的选择与 fallback
- 输出：`ScanEnvelopeV1` + `findings` + `suppressed`

**Step 2: 输出 “MCP tools” 调用路径**

Expected: 工具清单与每个 tool 的上下游：
- `scan_opengrep`
- `architecture_graph`/`architecture_summary`
- `suggest_fix`
- `github_issue_context`
- `jsonl_validate`

**Step 3: 输出 “Web API” 业务流图**

Expected: `/scan/submit`、`/guard/ingest`、`/arch/graph` 等路由到存储/事件推送（SSE）的路径。

---

### Task 4: 汇总核心节点、边界与风险点（后续开发对照）

**Files:**
- Modify: `docs/ARCHITECTURE_DEEP_DIVE.md`

**Step 1: “核心节点清单”与“上下游依赖矩阵”**

Expected: 表格化输出：
- 节点（类型/模块/职责/产出）
- 上游输入（谁调用/数据来源）
- 下游输出（写入/返回/事件）

**Step 2: 维护性关注点（超大文件/耦合/测试）**

Expected: 结合代码行数与边界现状，给出可执行的拆分方向（不做实现）。

---

### Task 5: 校验与交付

**Files:**
- Modify: `docs/ARCHITECTURE_DEEP_DIVE.md`

**Step 1: 本地验证（不需要联网）**

Run: `cargo fmt --all -- --check`
Expected: PASS

Run: `cargo test --workspace --all-features`
Expected: PASS（若本机环境导致 platform-specific 失败，需在文档中明确记录）

**Step 2: 交付说明**

Expected: 给出文档入口路径与快速阅读顺序（先看 crate 图，再看 3 条业务流）。
