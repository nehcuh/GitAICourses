# GitAI 架构与依赖严格评审（2025-12-25）

本文件是对当前仓库（workspace）做的一次“严格架构评审”：以“核心能力可复用、入口层仅做适配”为目标，检查项目结构、依赖方向、解耦程度、重复实现、以及功能完成度，并给出可执行的整改建议与分期。

> 评审基准：`gitai-core` 负责纯逻辑与领域模型；`gitai-scanner` 负责扫描引擎与编排；`gitai-mcp`/`gitai-web`/`gitai` 为入口/适配层，理想情况下不应反向承载可复用业务逻辑。

## Update（2025-12-26）

本仓库已完成一次 P0 解耦修复（不改外部行为，主要调整依赖方向）：

- 新增 `gitai-services`：承载可复用编排/辅助逻辑（`suggest_fix`、`architecture_summary`、snippets 等），供 Web/CLI/MCP 共同调用。
- `gitai-web` 不再依赖 `gitai-mcp`：`/scan/suggest_fix` 直接调用 `gitai-services`。
- CLI Guard 不再依赖 MCP tools：架构分析与修复建议均直接调用 `gitai-services`。
- `gitai-scanner` 不再依赖 `gitai-devtools`：remote SAST client/DTO 下沉到 `gitai-scanner::remote_sast`；`gitai-devtools` 仅作为 mock server/provider 并复用 scanner 类型。

## 1. Workspace 结构与职责边界（现状）

- `gitai-core`：领域模型 + 算法（依赖图/影响分析、契约结构、provider trait 等）。
- `gitai-scanner`：统一扫描 pipeline（native/mock/opengrep/remote + `.gitaiignore` 抑制），输出 `ScanEnvelopeV1`。
- `gitai-services`：共享业务编排层（架构分析/修复建议/snippets 等），入口层只做 adapter。
- `gitai-mcp`：MCP 协议栈（JSON-RPC/stdio/registry）+ tools（scan/arch/suggest_fix/github/jsonl/devops_story）。
- `gitai-web`：Axum Web 服务，包含 scan/guard/arch 的存储、鉴权、SSE、Dashboard，以及 `suggest_fix` + 可选 LLM 完成。
- `gitai-github`：GitHub API 客户端与结构化错误，产出 `RequirementContext`。
- `gitai-devtools`：DevOps mock + remote SAST mock server/client + story store（用于演示/集成测试）。
- `gitai`：顶层 CLI（二进制）聚合入口：`mcp`/`web`/`guard`/`setup`，以及 GitHub writeback。

## 2. Crate 级依赖图（严格评审重点）

以下边来自 workspace `Cargo.toml` path 依赖（只画 workspace 内部边）：

```mermaid
graph TD
  gitai[gitai (CLI bin)] --> gitai-core
  gitai --> gitai-web
  gitai --> gitai-mcp
  gitai --> gitai-scanner
  gitai --> gitai-services
  gitai --> gitai-github
  gitai --> gitai-devtools

  gitai-web --> gitai-core
  gitai-web --> gitai-scanner
  gitai-web --> gitai-services
  gitai-web --> gitai-devtools

  gitai-mcp --> gitai-core
  gitai-mcp --> gitai-scanner
  gitai-mcp --> gitai-services
  gitai-mcp --> gitai-github
  gitai-mcp --> gitai-devtools

  gitai-scanner --> gitai-core

  gitai-github --> gitai-core
  gitai-services --> gitai-core
  gitai-services --> gitai-scanner

  gitai-devtools --> gitai-core
  gitai-devtools --> gitai-scanner
```

### 2.1 结论（按严重度）

**P0（已修复：依赖方向纠正）**

1) ~~`gitai-web -> gitai-mcp`~~：Web 入口不再依赖 MCP tools（`/scan/suggest_fix` 调 `gitai-services`）。

2) ~~`gitai/src/guard.rs` 直接调用 `ArchitectureTool` / `SuggestFixTool`~~：Guard 已改为调用 `gitai-services`（MCP tools 仅保留 schema + 适配层）。

3) ~~`gitai-scanner -> gitai-devtools`~~：remote SAST client/DTO 已迁到 `gitai-scanner::remote_sast`；devtools 仅作为 mock server/provider。

**P1（可维护性/一致性风险）**

- “同一能力在三入口重复实现”的倾向：如 snippet 构建、根目录推断、鉴权与限流配置、错误包装与 payload 解析。

**P2（可优化但不阻塞）**

- `gitai-web` 内部 store/persist 使用多把 `tokio::sync::Mutex`，存在锁顺序复杂度与未来死锁风险（当前逻辑基本是短锁 + 顺序一致，风险可控）。

## 3. 模块级（module-level）依赖图（概念层）

> 这里的 module-level 采用“crate 内关键模块/子系统”的粒度（而非 Rust 每个文件的 import）。

```mermaid
graph LR
  subgraph core[gitai-core]
    core_graph[graph/* (discovery/ast_parser/rust_semantic/symbol_graph)] --> core_models[contracts/report/security/provider]
    core_models --> core_error[error/config/process]
  end

  subgraph scanner[gitai-scanner]
    scan_pipeline[pipeline::scan_pipeline] --> scan_engines[native/mock/opengrep]
    scan_pipeline --> scan_ignore[gitai_ignore]
    scan_pipeline --> scan_remote[remote SAST (scanner::remote_sast)]
  end

  subgraph services[gitai-services]
    svc_arch[architecture] --> core_graph
    svc_fix[suggest_fix] --> core_models
    svc_snip[snippets]
    svc_arch --> scan_pipeline
    svc_fix --> scan_pipeline
  end

  subgraph mcp[gitai-mcp]
    mcp_server[server/transport/protocol] --> mcp_registry[tool/resource/prompt registries]
    mcp_registry --> mcp_tools[tools/* (scan/arch/suggest_fix/github/jsonl/devops)]
  end

  subgraph web[gitai-web]
    web_router[router + handlers] --> web_store[ScanStore/GuardStore/ArchStore + persistence]
    web_router --> web_scan[scan endpoints -> scan_pipeline]
    web_router --> web_suggest[suggest_fix endpoint -> services]
  end

  subgraph cli[gitai (bin)]
    cli_main[main.rs (mcp/web/guard/setup)] --> cli_guard[guard.rs (orchestration)]
    cli_guard --> cli_writeback[github_writeback.rs]
  end

  web_scan --> scan_pipeline
  cli_guard --> scan_pipeline
  mcp_tools --> scan_pipeline

  web_suggest --> svc_fix
  cli_guard --> svc_arch
  cli_guard --> svc_fix
  mcp_tools --> svc_arch
  mcp_tools --> svc_fix

  mcp_tools --> core_graph
  web_store --> core_models
  cli_guard --> core_models
```

## 4. 业务逻辑图（核心路径）

### 4.1 Guard（CLI）端到端编排

```mermaid
flowchart TD
  A[输入: root/changed files/flags] --> B[发现待扫描文件\n(git auto + 参数过滤)]
  B --> C[scan_pipeline\n(native+mock+opengrep+remote + .gitaiignore)]
  C --> D[ScanEnvelopeV1 + findings]
  D --> E[架构分析\n(通过 gitai-services::architecture)]
  E --> F[影响摘要/依赖上下游]
  D --> G[suggest_fix\n(通过 gitai-services::suggest_fix)]
  F --> G
  H[requirements\n(GitHub Issue / DevOps Story)] --> G
  G --> I[GuardReport 生成\n(阈值/失败策略)]
  I --> J[输出: human + json + 可选写文件]
  I --> K[GitHub writeback\n(comment/check-run)]
```

### 4.2 MCP（tools/call）统一能力

```mermaid
sequenceDiagram
  participant Client
  participant McpServer
  participant Tool as Tool::call
  participant Core as core/scanner/github

  Client->>McpServer: JSON-RPC Request (tools/call)
  McpServer->>Tool: dispatch by registry
  Tool->>Core: run capability (scan/arch/suggest/github/jsonl/devops)
  Core-->>Tool: structured result / envelope / graph
  Tool-->>McpServer: CallToolResult (summary + JSON payload)
  McpServer-->>Client: JSON-RPC Response
```

## 5. 功能完成度（按“1-7 能力清单”核对）

| 能力 | 核心实现位置 | CLI (`gitai`) | Web (`gitai-web`) | MCP (`gitai-mcp`) | 备注 |
|---|---|---|---|---|---|
| 1. Scan | `gitai-scanner::scan_pipeline` | Guard 中调用 | `/scan/submit`/`/scan/ingest` | `scan_opengrep`（mock/real） | 统一 envelope |
| 2. Guard | `gitai/src/guard.rs` + `gitai-core` 报告结构 | `gitai guard` | `/guard/*` ingest + list |（无单独 Guard tool） | Guard 属于入口编排 |
| 3. Architecture | `gitai-core::graph/*` | Guard 中调用（当前走 MCP tool） | `/arch/*`（如启用） | `architecture_*` tools | 核心能力已在 core |
| 4. SuggestFix | `gitai-mcp::tools::suggest_fix`（当前） | Guard 中调用 | `/scan/suggest_fix` | `suggest_fix` tool | 逻辑位置不理想（见 P0） |
| 5. GitHubIssueContext | `gitai-github` + `gitai-mcp::tools::github_issue` | Guard 可用（provider） |（可扩展） | `github_issue_context` tool | 需求上下文已结构化 |
| 6. JSONL Validate | `gitai-mcp::tools::jsonl` |（可用 MCP） |（可扩展） | `validate_jsonl` tool | 适合作为工具能力 |
| 7. Devtools | `gitai-devtools` | 独立 binary |（用于演示） | `fetch_devops_story` tool | 注意依赖方向问题 |

结论：功能“可用性层面”基本齐全；主要问题集中在**能力归属与依赖方向**，而不是缺功能。

## 6. 重复实现 & “简单实现”清单（可落地整改点）

### 6.1 明显重复/分散的逻辑

- snippet 生成：`gitai/src/guard.rs`、`gitai-web/src/lib.rs`、`gitai-mcp/src/tools/suggest_fix.rs` 三处都在做（细节不同）。
- “项目根目录推断/路径规范化”：多个入口各自实现（tool 内也有 `find_project_root` / `root` 参数处理）。
- “payload 解析 + summary/payload 两段文本抽取”：guard/web/tool 三处有相似逻辑。

### 6.2 过于简单但可接受（需明示契约/局限）

- Mock scanner（关键词/正则）属于刻意的“轻量 fallback”，建议在文档里强调它的定位：**辅助兜底**而非 SAST 准确性保证。
- Architecture 的 auto-discovery 目前混合 regex + tree-sitter：可用，但对语言/路径解析仍是启发式（应在输出里保留 guardrails/截断信息）。

## 7. 过度耦合点（严格评审结论）

### 7.1 入口层互相依赖（P0）

现状（已修复）：
- Web/CLI 已不再 `use gitai_mcp::*Tool`；复用逻辑在 `gitai-services`，入口层只做适配。
- MCP tools 变为 thin adapter：参数校验/调用 `gitai-services`/封装输出为 `ToolContent`。

### 7.2 引擎层依赖 devtools（P0）

现状（已修复）：
- `gitai-scanner` 的 remote SAST client/DTO 位于 `gitai-scanner::remote_sast`（引擎层自洽）。
- `gitai-devtools` 继续提供 mock server，并复用 scanner 的类型（devtools 作为 provider/mock，而非引擎上游依赖）。

## 8. 建议的解耦重构方向（不改功能，只改归属）

> 目标：入口层（MCP/Web/CLI）只做参数/鉴权/IO 适配；能力实现下沉到可复用层，供三入口共享。

### 8.1 推荐方案（优先级最高）

1) 抽出 `gitai-services`（已落地）：
   - `suggest_fix` 的“prompt 组装 + 自动上下游/片段/依赖上下文”逻辑放到 services/core。
   - `architecture_summary/graph` 的核心执行入口（discover + analyzer）也放到 services/core。
   - MCP tool 仅做：参数校验/调用 services/封装输出为 `ToolContent`。
   - Web/CLI 直接调用 services，不再依赖 `gitai-mcp`。

2) 拆掉 `gitai-scanner -> gitai-devtools`（已落地）：
   - 把 `SastClient` 与相关 DTO 移入 `gitai-scanner`（或新 crate `gitai-sast`）。
   - `gitai-devtools` 作为 mock server/client 的实现依赖 `gitai-sast`（或实现同 trait），而不是反过来。

### 8.2 分期建议（最小风险）

- Phase 1：只做依赖方向修复（迁移类型/函数），保持对外 API 与行为不变；保证 `cargo test --workspace --all-features` 仍通过。
- Phase 2：合并重复实现（snippet/root/payload 解析），把“入口层重复”变成“共享库单实现”。
- Phase 3：把 `gitai-mcp::tools/*` 彻底瘦身为 adapter（更容易保证稳定性与可测试性）。
