# GitAI 架构深潜（基于代码阅读）

> 目标：给后续开发一个“对照用”的架构认知——静态依赖骨架 + 运行时数据流 + 核心节点与上下游。
>
> 范围：workspace 内 7 个 crate（`gitai-core`/`gitai-scanner`/`gitai-mcp`/`gitai-web`/`gitai`/`gitai-github`/`gitai-devtools`）。

---

## 1. 核心结论（先读这个）

GitAI 的“核心节点”可以压缩为 6 个：

1. **统一输出契约：`ScanEnvelopeV1`**（跨 CLI/MCP/Web 一致）  
   - 定义：`gitai-core/src/report.rs`
   - 生产者：`gitai-scanner::scan_pipeline`、`gitai-web` ingest/submit、`gitai-mcp::scan_opengrep`
   - 消费者：Web Dashboard、Guard（CLI）、MCP 下游工具（`suggest_fix`）

2. **统一扫描编排：`gitai-scanner::scan_pipeline`**  
   - 实现：`gitai-scanner/src/pipeline.rs`
   - 行为：Native + Mock（必跑）→ Opengrep（可选）→ Remote SAST（按策略）→ `.gitaiignore` 抑制 → 组装 `ScanEnvelopeV1`

3. **门禁业务编排：`gitai guard`（GuardReport）**  
   - 实现：`gitai/src/guard.rs`
   - 产物：`GuardReport`（包含 scan/requirements/architecture/suggest_fix/decision）
   - 下游：可写回 GitHub（PR comment / check run）或推送到 Web（`/guard/ingest`）

4. **依赖/影响分析：`gitai-core::graph`（SourceGraph/ImpactAnalyzer + Auto Discovery）**  
   - 实现：`gitai-core/src/graph/*`
   - 被用在：MCP `architecture_summary` / `architecture_graph`、`suggest_fix` 的可选 downstream 解析

5. **MCP 工具系统：`ToolRegistry + Tool`**  
   - 实现：`gitai-mcp/src/tool.rs` + `gitai-mcp/src/server.rs`
   - 对外：`tools/list`、`tools/call`（stdio JSONL RPC）

6. **Web（Axum）作为可视化/存储层：`gitai-web`**  
   - 实现：`gitai-web/src/lib.rs`
   - 提供：HTTP API、SSE、Dashboard（Scan/Guard/Arch），以及持久化 JSONL/JSON 存储（可选）。

---

## 2. Workspace 静态依赖图（crate-level）

```mermaid
graph LR
  core[gitai-core<br/>domain models + graph] --> github[gitai-github<br/>GitHub API client]
  core --> devtools[gitai-devtools<br/>mock devops + remote SAST]

  core --> scanner[gitai-scanner<br/>scan pipeline]
  devtools --> scanner

  core --> mcp[gitai-mcp<br/>MCP server + tools]
  scanner --> mcp
  github --> mcp
  devtools --> mcp

  core --> web[gitai-web<br/>HTTP/SSE/Dashboard]
  scanner --> web
  mcp --> web
  devtools --> web

  core --> cli[gitai<br/>entrypoint]
  scanner --> cli
  mcp --> cli
  web --> cli
  github --> cli
  devtools --> cli
```

解读：
- `gitai-core` 是“模型与算法底座”，所有上层都依赖它。
- `gitai` 是“一体化入口”（能起 MCP/Web，也能跑 Guard），所以依赖最多。

---

## 2.1 模块级依赖图（crate 内部）

说明：
- 这里的“模块级”按 crate 的 `mod` 划分（或按 `src/*.rs` 关键文件归类），用于开发对照。
- 不追求穷举所有 helper；只画能解释“核心路径”的结构。

### 2.1.1 `gitai-core`（domain + graph）

关键文件/模块：`gitai-core/src/lib.rs`、`gitai-core/src/report.rs`、`gitai-core/src/security.rs`、`gitai-core/src/provider.rs`、`gitai-core/src/process.rs`、`gitai-core/src/graph/*`

```mermaid
graph LR
  subgraph core[gitai-core]
    core_lib[lib.rs<br/>re-export + RequirementContext]
    report[report.rs<br/>ScanEnvelopeV1 / GuardReport]
    security[security.rs<br/>Vulnerability/Severity/...]
    provider[provider.rs<br/>RequirementProvider]
    process[process.rs<br/>output_with_timeout]

    subgraph core_graph[graph::*]
      graph_mod[graph/mod.rs<br/>SourceGraph/ImpactAnalyzer]
      discovery[graph/discovery.rs<br/>DiscoveryEngine + git status]
      parser[graph/parser.rs<br/>LanguageParser + regex parsing]
      ast[graph/ast_parser.rs<br/>AstParser (tree-sitter)]
      queries[graph/queries.rs<br/>read_query]
      rust_sem[graph/rust_semantic.rs<br/>symbol graph + cache]
      sym[graph/symbol_graph.rs<br/>SymbolGraphV1]
    end
  end

  core_lib --> report
  core_lib --> security
  core_lib --> provider
  core_lib --> graph_mod
  core_lib --> process

  graph_mod --> discovery
  graph_mod --> parser
  graph_mod --> ast
  graph_mod --> rust_sem
  graph_mod --> sym

  discovery --> parser
  discovery --> process
  rust_sem --> queries
  rust_sem --> sym
```

开发对照要点：
- `report.rs`/`security.rs` 是“数据面契约核心”（全平台共享）。
- `graph::*` 是“依赖发现 + 影响分析”能力底座；上层（MCP/Guard/SuggestFix）会复用它。

### 2.1.2 `gitai-scanner`（统一扫描编排）

关键文件/模块：`gitai-scanner/src/lib.rs`、`gitai-scanner/src/pipeline.rs`、`gitai-scanner/src/native.rs`、`gitai-scanner/src/mock.rs`、`gitai-scanner/src/gitai_ignore.rs`、`gitai-scanner/src/setup.rs`

```mermaid
graph LR
  subgraph scanner[gitai-scanner]
    scanner_lib[lib.rs<br/>OpengrepScanner + re-exports]
    pipeline[pipeline.rs<br/>scan_pipeline]
    native[native.rs<br/>NativeScanner]
    mock[mock.rs<br/>MockScanner]
    ignore_mod[gitai_ignore.rs<br/>GitAiIgnore]
    setup[setup.rs<br/>ensure_opengrep_available]
    path_utils[path_utils.rs<br/>~/$HOME expand]
  end

  pipeline --> native
  pipeline --> mock
  pipeline --> scanner_lib
  pipeline --> ignore_mod
  pipeline --> devtools_sast[gitai-devtools::sast<br/>Remote SAST client]
  pipeline --> core_env[gitai-core::ScanEnvelopeV1]

  scanner_lib --> pipeline
  scanner_lib --> ignore_mod
  setup --> path_utils
  setup --> scanner_lib
```

开发对照要点：
- `pipeline.rs` 是“唯一应该被三入口复用”的扫描编排。
- `.gitaiignore` 抑制在 pipeline 里发生（并产出 `suppressed`），Web ingest 也会二次应用（见后文）。

### 2.1.3 `gitai-mcp`（MCP server + tools）

关键文件/模块：`gitai-mcp/src/server.rs`、`gitai-mcp/src/tool.rs`、`gitai-mcp/src/transport.rs`、`gitai-mcp/src/tools/*`

```mermaid
graph TB
  subgraph mcp[gitai-mcp]
    server[server.rs<br/>McpServer handle_request]
    transport[transport.rs<br/>StdioTransport]
    tool[tool.rs<br/>Tool + ToolRegistry]
    prompts[prompt/prompts.rs]
    resources[resource.rs]
    protocol[protocol.rs]

    subgraph tools[tools::*]
      t_scan[tools/mock_scan.rs<br/>scan_opengrep]
      t_arch[tools/architecture.rs<br/>architecture_*]
      t_fix[tools/suggest_fix.rs<br/>suggest_fix]
      t_issue[tools/github_issue.rs<br/>github_issue_context]
      t_jsonl[tools/jsonl.rs<br/>validate_jsonl]
      t_echo[tools/echo.rs<br/>echo]
    end
  end

  server --> transport
  server --> protocol
  server --> tool
  server --> resources
  server --> prompts

  tool --> tools

  t_scan --> scanner_pipeline[gitai-scanner::scan_pipeline]
  t_arch --> core_graph[gitai-core::graph::*]
  t_fix --> core_graph
  t_issue --> github_client[gitai-github::GitHubClient]
  t_jsonl --> core_models[gitai-core models]
```

开发对照要点：
- `server.rs` 只做协议路由；业务能力都在 `tools::*`（实现 `Tool` trait）。
- `tools/architecture.rs` 支持两种粒度：`file`（多语言 imports 图）和 `symbol`（Rust 符号调用图）。

### 2.1.4 `gitai-web`（HTTP + SSE + Dashboard + Store）

`gitai-web` 当前主要集中在单文件 `gitai-web/src/lib.rs`：路由、handler、store、SSE、HTML Dashboard 都在一个模块内。

```mermaid
graph TB
  subgraph web[gitai-web (lib.rs)]
    router[router()<br/>/scan /guard /arch]
    handlers[handlers<br/>submit/ingest/list/...]
    auth[auth helpers<br/>extract_*_token + verify_auth]
    middleware[limit/rate/timeout + log middleware]
    stores[ScanStore / GuardStore / ArchStore<br/>memory + optional persistence]
    sse[SSE endpoints<br/>scan_events/guard_events/arch_events]
    dashboards[HTML dashboards<br/>scan/guard/arch]
  end

  router --> middleware
  router --> handlers
  handlers --> auth
  handlers --> stores
  stores --> sse
  dashboards --> sse

  handlers --> scanner_pipeline[gitai-scanner::scan_pipeline<br/>(/scan/submit)]
  handlers --> svc_fix[gitai-services::suggest_fix<br/>(/scan/suggest_fix)]
  handlers --> core_models[gitai-core models]
```

开发对照要点：
- `/scan/submit` 会直接调用 `scan_pipeline` 并把完整 `ScanEnvelopeV1` 落到 `ScanStore`。
- `/scan/ingest` 会接受外部推送的 envelope，并在 Web 侧再应用一次 `.gitaiignore`（用来保证“push 进来的结果也有 suppress 语义”）。

### 2.1.5 `gitai`（一体化入口 + Guard 编排）

关键文件/模块：`gitai/src/main.rs`、`gitai/src/guard.rs`、`gitai/src/github_writeback.rs`

```mermaid
graph TB
  subgraph cli[gitai]
    main[main.rs<br/>Commands::Mcp/Web/Guard/Setup]
    guard[guard.rs<br/>execute_guard]
    writeback[github_writeback.rs<br/>PR comment/check run]
  end

  main --> guard
  guard --> scanner_pipeline[gitai-scanner::scan_pipeline]
  guard --> svc_arch[gitai-services::architecture]
  guard --> svc_fix[gitai-services::suggest_fix]
  guard --> github_client[gitai-github::GitHubClient]
  guard --> writeback
  main --> web[gitai-web::serve]
  main --> mcp_server[gitai-mcp::McpServer]
  main --> scanner_setup[gitai-scanner::setup::ensure_opengrep_available]
```

开发对照要点：
- `guard.rs` 不是“扫描器”，它是“编排器”（Scan + Arch + Requirements + SuggestFix + Decide + Writeback）。
- `main.rs` 里注册的 MCP tools 与 prompts/resources，决定了 MCP server 的对外能力集合。

### 2.1.6 `gitai-github`（GitHub API client）

关键文件：`gitai-github/src/lib.rs`

```mermaid
graph LR
  subgraph gh[gitai-github (lib.rs)]
    reporef[RepoRef parse/normalize]
    client[GitHubClient<br/>get_issue / comments / check runs]
    extract[remote URL helpers]
  end

  client --> reporef
```

### 2.1.7 `gitai-devtools`（DevOps Mock + Remote SAST）

关键文件/模块：`gitai-devtools/src/lib.rs`、`gitai-devtools/src/sast.rs`、`gitai-devtools/src/devops_mock.rs`、`gitai-devtools/src/story.rs`、`gitai-devtools/src/server.rs`

```mermaid
graph LR
  subgraph devtools[gitai-devtools]
    sast[sast.rs<br/>SastClient + remote fallback finding]
    devops[devops_mock.rs<br/>DevOpsMockProvider]
    story[story.rs<br/>DevOpsStory store]
    server[server.rs<br/>mock servers]
  end

  devops --> story
  server --> story
  sast --> core_models[gitai-core models]
```

---

## 3. 运行时组件图（入口与数据面）

```mermaid
flowchart TB
  subgraph EntryPoints[入口]
    CLI[gitai<br/>Commands::Guard/Web/Mcp/Setup]
    MCPClient[MCP client / LLM host<br/>stdio JSONL]
    Browser[Browser]
    CI[GitHub Actions / local]
  end

  subgraph MCP[gitai-mcp]
    McpServer[McpServer<br/>initialize/tools/list/tools/call]
    ToolRegistry[ToolRegistry]
    ToolScan[scan_opengrep]
    ToolArch[architecture_summary / architecture_graph]
    ToolFix[suggest_fix]
    ToolIssue[github_issue_context]
  end

  subgraph ScanEngine[gitai-scanner]
    Pipeline[scan_pipeline]
    Native[NativeScanner<br/>tree-sitter rules]
    Mock[MockScanner<br/>keyword rules]
    OpenG[OpengrepScanner<br/>optional]
    Remote[Remote SAST<br/>optional via gitai-devtools]
    Ignore[.gitaiignore apply]
  end

  subgraph Web[gitai-web]
    WebAPI[Axum Router<br/>/scan/* /guard/* /arch/*]
    Store[ScanStore/GuardStore/ArchStore]
    SSE[SSE events]
    Dash[Dashboards]
  end

  subgraph Core[gitai-core]
    Models[ScanEnvelopeV1 / GuardReport / Vulnerability ...]
    Graph[graph::*<br/>DiscoveryEngine/ImpactAnalyzer/SymbolGraph]
  end

  CLI -->|guard| Pipeline
  CLI -->|mcp| McpServer
  CLI -->|web| WebAPI

  MCPClient --> McpServer
  McpServer --> ToolRegistry
  ToolRegistry --> ToolScan
  ToolRegistry --> ToolArch
  ToolRegistry --> ToolFix
  ToolRegistry --> ToolIssue

  ToolScan --> Pipeline
  ToolArch --> Graph
  ToolFix --> Graph

  Pipeline --> Native --> Models
  Pipeline --> Mock --> Models
  Pipeline --> OpenG --> Models
  Pipeline --> Remote --> Models
  Pipeline --> Ignore --> Models

  WebAPI --> Store --> SSE --> Dash --> Browser
  CI -->|optional webhook| WebAPI
```

解读：
- “扫描”是统一的：无论 CLI/MCP/Web，最终都应该落到 `scan_pipeline`（并产出 `ScanEnvelopeV1`）。
- “架构分析”与“修复建议”主要是 MCP 工具层的能力：既可以被 MCP client 调用，也可以被 Guard 内部直接调用（通过 `Tool` trait 调用实现）。

---

## 3.1 跨 crate 关键模块交互图（B）

这里聚焦 “Guard（CLI）全链路” 在不同 crate 的模块之间如何传递数据（模块级，而非进程级）。

```mermaid
flowchart LR
  subgraph CLI[gitai]
    guard_mod[guard.rs<br/>execute_guard]
    writeback_mod[github_writeback.rs<br/>PR comment/check]
  end

  subgraph CORE[gitai-core]
    core_models[report.rs/security.rs<br/>ScanEnvelopeV1/GuardReport/Vulnerability]
    core_graph[graph::*<br/>SourceGraph/ImpactAnalyzer/DiscoveryEngine]
  end

  subgraph SCANNER[gitai-scanner]
    pipeline_mod[pipeline.rs<br/>scan_pipeline]
    native_mod[native.rs]
    mock_mod[mock.rs]
    ignore_mod[gitai_ignore.rs]
  end

  subgraph SERVICES[gitai-services]
    arch_svc[architecture.rs<br/>run_architecture_summary]
    fix_svc[suggest_fix.rs<br/>suggest_fix]
    snippets_svc[snippets.rs]
  end

  subgraph GITHUB[gitai-github]
    gh_client[lib.rs<br/>GitHubClient]
  end

  subgraph WEB[gitai-web]
    web_ingest[/guard/ingest<br/>stores + SSE]
  end

  guard_mod --> pipeline_mod
  pipeline_mod --> native_mod
  pipeline_mod --> mock_mod
  pipeline_mod --> ignore_mod
  pipeline_mod --> core_models

  guard_mod --> arch_svc
  arch_svc --> core_graph
  arch_svc --> core_models

  guard_mod --> fix_svc
  fix_svc --> core_graph
  fix_svc --> core_models

  guard_mod --> writeback_mod
  writeback_mod --> gh_client
  guard_mod --> gh_client

  guard_mod -.optional webhook.-> web_ingest
```

读图要点：
- `scan_pipeline` 是唯一“产出扫描契约”的地方：`ScanEnvelopeV1` 来自 `gitai-core`，但由 `gitai-scanner` 组装。
- Guard 直接调用 `gitai-services`（不需要依赖 MCP tools，也不需要启动 MCP server 进程）。
- GitHub 写回分两条路径：Guard 内部直接用 `gitai-github::GitHubClient`，或通过 `github_writeback.rs` 做“Upsert comment / check run”。

---

## 4. 关键业务逻辑流（业务图）

### 4.1 Scan：统一扫描 Pipeline（跨入口一致性）

对应实现：`gitai-scanner/src/pipeline.rs`

```mermaid
flowchart LR
  In[ScanInputs<br/>Snippet/Files] --> Prep[准备输入 files[]]
  Prep --> Native[NativeScanner<br/>Tree-sitter AST]
  Prep --> Mock[MockScanner<br/>keywords]
  Native --> Merge[merge findings + warnings]
  Mock --> Merge

  Merge --> OpenG{Opengrep 可用?}
  OpenG -->|是| RunOpenG[opengrep scan (per file)]
  OpenG -->|否| FallbackFinding[追加 SCAN_FALLBACK finding]
  RunOpenG -->|失败| FallbackFinding
  RunOpenG --> AfterOpenG[继续]
  FallbackFinding --> AfterOpenG

  AfterOpenG --> Remote{RemoteScanMode<br/>Off/Auto/Always}
  Remote -->|需要| RunRemote[Remote SAST scan]
  Remote -->|不需要| Ignore
  RunRemote --> Ignore[apply .gitaiignore]

  Ignore --> Env[ScanEnvelopeV1.new<br/>engine+fallback+remote+warnings+suppressed+stats+findings]
```

关键点（对照后续开发）：
- `engine` 是拼接标签：`opengrep`/`remote`/`native`/`mock`（见 `build_engine_label`）。
- `used_fallback/fallback_reason` 描述了“是否发生退化”以及原因（用于可观测性与对齐）。
- `.gitaiignore` 的抑制会产生 `suppressed`（结构化记录），并保留 `warnings`。

---

### 4.2 Guard：扫描→结构→需求→修复提示→决策（一次编排）

对应实现：`gitai/src/guard.rs`

```mermaid
flowchart TB
  Start[guard cmd] --> Changed[discover_changed_files<br/>git status / PR files API]
  Changed --> Filter[筛选可扫描文件]
  Filter --> Scan[scan_files -> scan_pipeline]
  Scan --> Req[fetch_requirements_unified<br/>story/github issue/auto]
  Scan --> Arch{有 scanned_files?}
  Arch -->|是| RunArch[run_architecture<br/>gitai-services::architecture]
  Arch -->|否| Decide
  RunArch --> Decide[decide(stats, fail_on, requirements)]
  Decide --> Fix{findings > 0?}
  Fix -->|是| Suggest[run_suggest_fix<br/>gitai-services::suggest_fix]
  Fix -->|否| Report
  Suggest --> Report[GuardReport 组装]
  Report --> Output[stdout JSON/Human + file]
  Report --> Writeback{github_comment/check?}
  Writeback --> Webhook{GUARD_WEBHOOK_URL?}
  Webhook --> End
```

关键点：
- Guard 的“核心产物”是 `GuardReport`（`gitai-core/src/report.rs`），它把多个子系统的输出拼起来。
- 架构分析默认走 `granularity: "symbol"`（Rust 符号级），用于更贴近“改动影响”的解释。
- `decide` 目前是 severity 阈值策略（`fail_on`），需求上下文只参与 `reason`（后续可扩展为“按 AC/label 提升/降低策略”）。

---

### 4.2.1 Guard 全链路“核心函数调用链图”（C(1)）

对应实现：`gitai/src/guard.rs`

```mermaid
flowchart TB
  entry[execute_guard(cmd)<br/>gitai/src/guard.rs:188] --> changed[discover_changed_files<br/>gitai/src/guard.rs:311]
  changed --> scanned[scanned_files = filter(is_scannable_path)]
  scanned --> scan[scan_files<br/>gitai/src/guard.rs:670]
  scan --> pipeline[scan_pipeline<br/>gitai-scanner/src/pipeline.rs:135]
  pipeline --> scan_report[ScanReport (from ScanEnvelopeV1)<br/>gitai/src/guard.rs:725]

  scan_report --> reqs[fetch_requirements_unified<br/>gitai/src/guard.rs:1309]
  scan_report --> arch{scanned_files empty?}
  arch -->|no| arch_tool[run_architecture -> run_architecture_summary<br/>gitai-services]
  arch -->|yes| decide
  arch_tool --> decide[decide(stats, fail_on, requirements)<br/>gitai/src/guard.rs:770]

  decide --> fix{scan.findings empty?}
  fix -->|no| fix_tool[run_suggest_fix -> suggest_fix<br/>gitai-services]
  fix -->|yes| report
  fix_tool --> report[GuardReport assemble<br/>gitai/src/guard.rs:200]

  report --> output[render_human/render_json + optional file write]
  report --> gh_comment{github_comment?}
  gh_comment -->|yes| comment[write_pr_comment<br/>gitai/src/guard.rs:245]
  report --> gh_check{github_check?}
  gh_check -->|yes| check[write_check_run<br/>gitai/src/guard.rs:465]
  report --> webhook{GUARD_WEBHOOK_URL?}
  webhook -->|yes| post[post_guard_webhook<br/>gitai/src/guard.rs:285]
```

调用链解读（用于排查/扩展时定位）：
- “扫描”只在 `scan_files -> scan_pipeline` 发生；Guard 自身不写扫描规则。
- “架构分析/修复建议”通过直接构造 tool 并调用 `Tool::call` 实现（不依赖 MCP server 进程）。
- “需求上下文”先走 story provider（`--story/--story-provider`），其次走 GitHub issue（`--github-issue/--github-issue-auto`），最后可能为空（Guard 仍可运行）。

---

### 4.3 Architecture：从源代码抽依赖图→做影响分析

对应实现：
- Auto 发现：`gitai-core/src/graph/discovery.rs`（`DiscoveryEngine`）
- 影响分析：`gitai-core/src/graph/mod.rs`（`ImpactAnalyzer`）
- Rust 语义符号图：`gitai-core/src/graph/rust_semantic.rs`
- MCP 暴露：`gitai-mcp/src/tools/architecture.rs`

```mermaid
flowchart TB
  Req[Tool call: architecture_summary] --> Mode{granularity}

  Mode -->|file| DiscoverFiles[DiscoveryEngine<br/>AstParser parse_imports]
  DiscoverFiles --> BuildGraph[SourceGraph edges]
  BuildGraph --> Analyzer[ImpactAnalyzer]
  Analyzer --> Impacts[ImpactResult*<br/>target/upstream/downstream]

  Mode -->|symbol| DiscoverSymbols[discover_rust_symbol_graph<br/>tree-sitter queries + cache]
  DiscoverSymbols --> BuildGraph2[SourceGraph edges (symbol)]
  BuildGraph2 --> Analyzer2[ImpactAnalyzer]
  Analyzer2 --> SymbolImpacts[SymbolImpact*<br/>symbol & file dimension]

  Impacts --> Payload[summary + JSON payload]
  SymbolImpacts --> Payload
```

关键点：
- `DiscoveryEngine` 是“守护型解析”：有 `limit/max_file_bytes/max_total_bytes/max_parse_ms`，避免大型仓库拖垮工具调用。
- `symbol` 粒度会忽略手动传入的 `edges/files`（避免混用导致语义不一致），并可输出 `symbol_graph`（供 UI/工具消费）。

---

### 4.4 Suggest Fix：把 findings + 上下游 + 代码片段拼成 LLM-ready prompt

对应实现：`gitai-mcp/src/tools/suggest_fix.rs`

```mermaid
flowchart TB
  In[vulnerabilities[]] --> Sanitize[截断/去噪 code_snippets]
  In --> MaybeDeps[dependencies?]
  In --> MaybeReq[requirements?]

  Sanitize --> AutoCtx{resolve_downstream?}
  AutoCtx -->|是| Discover[DiscoveryEngine + ImpactAnalyzer]
  Discover --> Downstream[补齐 downstream]
  AutoCtx -->|否| Render

  MaybeDeps --> Render[render_prompt + render_summary]
  MaybeReq --> Render
  Downstream --> Render

  Render --> Out[ToolContent: summary(text) + payload(json)]
```

关键点：
- `suggest_fix` 不直接调用 LLM；它输出“prompt + 结构化 payload”，便于由外部 LLM host 或 Web 的 `LlmClient` 来完成真正 completion。
- Web 的 `/scan/suggest_fix` 会再把 prompt 交给 `gitai-web/src/llm.rs` 的 `LlmClient`（如果配置了 `GITAI_LLM_KEY` 或 `~/.config/gitai/llm.toml`）。

---

## 5. 核心数据结构与上下游（对照表）

### 5.1 数据结构（Core Models）

| 节点 | 定义位置 | 生产者（上游） | 消费者（下游） | 说明 |
|---|---|---|---|---|
| `Vulnerability` | `gitai-core/src/security.rs` | Native/Mock/Opengrep/Remote SAST | `ScanEnvelopeV1`、Web UI、Guard、SuggestFix | 单条发现（id/severity/title/location） |
| `SuppressedFinding` | `gitai-core/src/security.rs` | `.gitaiignore` apply | `ScanEnvelopeV1`、Web/Guard | 结构化抑制记录 |
| `ScanEnvelopeV1` | `gitai-core/src/report.rs` | `scan_pipeline`、Web ingest/submit、MCP scan_opengrep | Web UI、Guard、jsonl_validate、SuggestFix | “跨入口一致性”的契约核心 |
| `GuardReport` | `gitai-core/src/report.rs` | `gitai guard` | Web guard ingest、GitHub writeback | 一次 Guard 的复合报告 |
| `SourceGraph/SourceEdge` | `gitai-core/src/graph/mod.rs` | DiscoveryEngine、`gitai-services::architecture` | ImpactAnalyzer、Web ArchStore | 依赖图的通用表示 |
| `ImpactAnalyzer/ImpactResult` | `gitai-core/src/graph/mod.rs` | build_analyzer | Architecture summary、SuggestFix downstream | 下游/上游影响计算 |
| `RequirementContext` | `gitai-core/src/lib.rs` | GitHub Issue / DevOps provider | Guard/SuggestFix | 需求上下文（含 AC） |

### 5.2 上下游依赖矩阵（按“业务能力”）

| 能力 | 上游输入 | 核心处理节点 | 下游输出 |
|---|---|---|---|
| 扫描 | Snippet/Files + env(可选) | `gitai-scanner::scan_pipeline` | `ScanEnvelopeV1`（含 warnings/suppressed/stats） |
| 门禁 | git changes + scan + (req) + (arch) | `gitai guard::execute_guard` | `GuardReport` + exit code + (GitHub writeback / webhook) |
| 架构影响 | root + target + (changed_files) | `gitai-services::architecture` → `DiscoveryEngine`/`ImpactAnalyzer` | summary + JSON（impacts/auto_summary/symbol_graph） |
| 修复建议 | vulns + (snippets) + (deps) + (reqs) | `gitai-services::suggest_fix` | summary + prompt payload（供 LLM） |
| 可视化 | ingest/submit/graph + stores | `gitai-web` | API + SSE + Dashboard |

---

## 6. 入口对照（“从哪儿进/到哪儿去”）

### 6.1 CLI（`gitai`）

入口：`gitai/src/main.rs`

- `gitai mcp`：启动 MCP stdio server（注册 tools/resources/prompts）
- `gitai web`：启动 Axum Web（Scan/Guard/Arch 三面板）
- `gitai guard`：执行 Guard 编排，输出 `GuardReport`，可选 GitHub writeback 与 webhook
- `gitai setup`：检查/安装 opengrep/规则（扫描能力可用性）

### 6.2 MCP（`gitai-mcp`）

入口：`gitai-mcp/src/server.rs`（initialize/tools/list/tools/call）

关键 tools（对照实现文件）：
- `scan_opengrep`：`gitai-mcp/src/tools/mock_scan.rs`（实际走统一 pipeline）
- `architecture_graph`/`architecture_summary`：`gitai-mcp/src/tools/architecture.rs`
- `suggest_fix`：`gitai-mcp/src/tools/suggest_fix.rs`
- `github_issue_context`：`gitai-mcp/src/tools/github_issue.rs`
- `validate_jsonl`：`gitai-mcp/src/tools/jsonl.rs`

### 6.3 Web（`gitai-web`）

入口：`gitai-web/src/lib.rs`

核心路由：
- `POST /scan/submit`：直接跑 pipeline 并落 `ScanStore`（返回 `ScanEnvelopeV1`）
- `POST /scan/ingest`：接受外部推送的 envelope（并在 web 侧再次应用 `.gitaiignore`）
- `GET /scan/events`：SSE 推送最新 findings
- `POST /guard/ingest`：存 `GuardReport`
- `GET /guard/events`：SSE 推送 Guard reports
- `POST /arch/graph`：提交 edges/files 并落 `ArchStore`
- `GET /arch/events`：SSE 推送 edges（支持 token）

---

## 7. 后续开发最常用的“扩展点”

1. **新增扫描规则/引擎**
   - 优先加到 `gitai-scanner::native`（AST 规则）或 `mock`（演示/兜底）
   - 若引入第三方 scanner：保持 `scan_pipeline` 的“统一输出”，最终都落到 `ScanEnvelopeV1`

2. **新增 MCP 工具**
   - 在 `gitai-mcp/src/tools/` 新增实现并在 `gitai` 的 `register_default_tools` 注册
   - 输出建议沿用“summary + JSON payload”双段 `ToolContent::Text` 模式（便于客户端截断）

3. **新增 Web 面板/存储**
   - `gitai-web/src/lib.rs` 当前单文件偏大；建议按 `routes/`、`store/`、`ui/` 拆模块后再扩展

4. **增强 Guard 策略**
   - `decide` 目前是纯 severity 阈值；可以把 `RequirementContext`（labels/AC）引入策略（例如：某些 label 允许 warn/allow）

---

## 8. 已知“对照风险点”（不影响理解，但影响落地体验）

- `gitai-core/src/graph/*` 中存在 `clippy::items_after_test_module`（会导致 `cargo clippy -- -D warnings` 失败），需要把 `mod tests` 挪到文件末尾。
- `gitai-devtools` 在 macOS 上有平台相关依赖导致测试可能 panic（`system-configuration`）；若开发团队主要在 macOS，本地稳定性需要额外处理。

---

## 9. 阅读与对照建议（后续开发）

推荐阅读顺序（从“稳定契约”到“编排入口”）：
1. `gitai-core/src/report.rs`：先确认 `ScanEnvelopeV1` / `GuardReport` 的字段含义与稳定性要求。
2. `gitai-scanner/src/pipeline.rs`：理解三入口一致性的根：engine 组合、fallback、remote、ignore 的时机。
3. `gitai/src/guard.rs`：把 scan/arch/requirements/suggest_fix/decision 作为一次编排来对照（见 4.2.1 调用链图）。
4. `gitai-mcp/src/tools/*`：把“能力”当成可复用模块（Guard 直接调用 tool；MCP server 也调用 tool）。
5. `gitai-web/src/lib.rs`：把 Web 当成“存储 + 观测面”，不要把核心逻辑放进 handler。
