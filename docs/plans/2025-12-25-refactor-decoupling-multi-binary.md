# GitAI Decoupling + Multi-Binary Refactor Implementation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** 将 GitAI 重构为“并列三入口（CLI/Web/MCP）+ 多二进制发布”，共享同一套核心契约与编排层，做到解耦清晰、工具可靠、扩展简单。

**Architecture:** 建立严格分层：`gitai-core` 仅承载领域模型/纯算法；新增 `gitai-services` 作为业务编排层（Scan/Guard/Arch/SuggestFix/Requirements），并通过 trait 注入 IO（FS/Git/HTTP/Clock）；`gitai`/`gitai-web`/`gitai-mcp` 变为 thin adapter（二进制 + 少量 glue）。迁移以“契约不变 + 回归基线先行”为原则，分阶段替换，避免大爆炸重写。

**Tech Stack:** Rust workspace、`thiserror`、`tracing`、`cargo test/clippy`、Mermaid（docs）、现有一致性脚本（`scripts/test_cross_entry_consistency.sh`）。

---

## Scope（必须长期支持的能力）

你确认的能力集合（保持行为/输出兼容，允许内部实现替换）：
1. Scan（统一扫描契约 `ScanEnvelopeV1`）
2. Guard（门禁编排 `GuardReport`）
3. Architecture（`architecture_graph` + `architecture_summary`，file/symbol）
4. Suggest Fix（输出 prompt+payload；Web 可选代调用 LLM）
5. GitHub Issue Context（提取 AC/checklist）
6. JSONL Validate（流水线工具）
7. Devtools（mock devops/remote SAST，用于测试/演示）

非核心但可保留：`echo`（仅测试/演示，默认不承诺稳定性）。

---

## Target Layout（目标 crate 拆分）

> 这里强调“依赖方向”，避免入口互相依赖。

- **Keep:** `gitai-core`（只放 domain models + algorithms；禁止网络/进程/文件 IO）
- **New:** `gitai-services`（业务编排层：Scan/Guard/Arch/SuggestFix/Requirements）
- **New:** `gitai-io`（或 `gitai-runtime`）：跨平台 IO 抽象与实现（FS/Git/Clock/HTTP client wrapper）
- **Refine:** `gitai-scanner`（扫描引擎实现；不直接依赖 devtools）
- **Refine:** `gitai-mcp`（MCP 协议与 server；tools 变 thin adapter 调 services）
- **Refine:** `gitai-web`（HTTP/SSE/Store/UI；handler 调 services；Web store 独立于 core）
- **Refine:** `gitai`（仅 CLI；不再依赖 `gitai-web`/`gitai-mcp` crate）
- **Refine:** `gitai-github`（GitHub client；只做 API 适配，不含业务编排）
- **Refine:** `gitai-devtools`（只保留 mock server + fixtures；Remote SAST client 移到 `gitai-io` 或 `gitai-scanner`）

### Dependency Rules（硬约束）

1. `gitai-core` 不依赖任何会触发 IO 的 crate（包含 `tokio::process::Command`、`reqwest`、`std::fs` 等）。
2. 入口（cli/web/mcp）禁止互相依赖；它们只依赖 `gitai-services`（以及少量 adapter 需要的 crate）。
3. 所有“对外输出契约”只来自 `gitai-core`（`ScanEnvelopeV1`/`GuardReport`/`Vulnerability`/...）。
4. `gitai-services` 是唯一允许“组合多个能力形成业务流”的地方。

---

## Reliability Contract（工具可靠性标准）

所有 tool/入口应满足：
- **无 panic**：任何外部依赖失败（网络/代理/文件不存在/解析失败）必须转换为结构化错误或 warnings。
- **输出稳定**：`ScanEnvelopeV1.version` 固定；字段语义不变；新字段必须 `#[serde(default)]` 向后兼容。
- **资源有界**：架构/符号发现必须保留 guardrails（limit/max bytes/max parse time）。
- **一致性**：CLI/Web/MCP 对同一输入，至少在 `engine/used_fallback/fallback_reason/remote_used/findings/suppressed/stats` 上一致（忽略 run_id/ts）。

---

## Migration Plan（分阶段迁移）

### Task 1: 建立“可回归”基线（先锁定行为）

**Files:**
- Modify: `scripts/test_cross_entry_consistency.sh`
- Modify: `scripts/test_unified_pipeline.sh`
- Test: `gitai/tests/mcp_integration.rs`
- Test: `gitai-web/tests/api_test.rs`

**Step 1: 给一致性脚本增加“可选多二进制入口”参数**
- Add env: `GITAI_CLI_BIN`, `GITAI_MCP_BIN`, `GITAI_WEB_BIN`
- Expected: 既能跑现有单 bin，也能跑未来拆分后的多 bin。

**Step 2: 新增一个最小“黄金输入”fixture**
- Create: `gitai-scanner/tests/fixtures/golden_input.rs`
- Expected: 同时触发 mock + native（必要时加 TODO/unsafe/Command::new("sh")）。

**Step 3: 运行基线**
- Run: `cargo test --workspace --all-features`
- Expected: 当前结果作为基线记录到 `docs/plans/...`（若 macOS 上 devtools 测试不稳定，记录已知差异）。

---

### Task 2: 把 `gitai-core` 纯化（移除 IO）

**Files:**
- Modify: `gitai-core/src/lib.rs`
- Modify: `gitai-core/src/process.rs` (move out)
- Modify: `gitai-core/src/graph/discovery.rs` (move out git command)
- Create: `gitai-io/Cargo.toml`
- Create: `gitai-io/src/lib.rs`
- Create: `gitai-io/src/git.rs`
- Create: `gitai-io/src/process.rs`

**Step 1: 在 `gitai-io` 里复刻 `output_with_timeout` 与 `discover_git_changes`**
- Keep signature stable where possible.

**Step 2: `gitai-core::graph::discovery` 改为纯解析（只保留 `parse_git_status_porcelain`）**
- Expected: `discover_git_changes` 迁移到 `gitai-io::git`。

**Step 3: 修复调用方**
- Update: `gitai/src/guard.rs`、`gitai-mcp/src/tools/architecture.rs`（由 `gitai-core` 改依赖 `gitai-io`）。

**Step 4: 校验**
- Run: `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- Expected: `gitai-core` 不再含 IO 依赖。

---

### Task 3: 引入 `gitai-services`（唯一业务编排层）

**Files:**
- Create: `gitai-services/Cargo.toml`
- Create: `gitai-services/src/lib.rs`
- Create: `gitai-services/src/scan.rs`
- Create: `gitai-services/src/guard.rs`
- Create: `gitai-services/src/arch.rs`
- Create: `gitai-services/src/suggest_fix.rs`
- Create: `gitai-services/src/requirements.rs`

**Step 1: 定义注入接口（traits）**
- Traits: `FileReader`, `FileLister`, `GitClient`, `HttpClient`, `Clock`
- Expected: services 只依赖 trait，不直接依赖 `reqwest`/`tokio::process`/`std::fs`。

**Step 2: `ScanService::scan(inputs, config)`**
- 内部调用 `gitai-scanner::scan_pipeline`
- 统一 `.gitaiignore` 规则应用策略（避免 Web ingest 二次 apply 产生差异）

**Step 3: `GuardService::run(cmd)`**
- 迁移 `gitai/src/guard.rs:execute_guard` 的核心编排逻辑到 services
- 产出：`GuardReport` + `exit_code`

**Step 4: `ArchService` 与 `SuggestFixService`**
- 复用现有 `ArchitectureTool`/`SuggestFixTool` 的核心逻辑，但把它们降级为 services 内部实现（MCP 只负责 schema 与转换）

---

### Task 4: MCP/Web/CLI 全面“变薄”（adapter only）

**Files:**
- Modify: `gitai-mcp/src/tools/*.rs`
- Modify: `gitai-web/src/lib.rs`
- Modify: `gitai/src/guard.rs`

**Step 1: MCP tools 改为调用 `gitai-services`**
- `scan_opengrep` -> `ScanService`
- `architecture_*` -> `ArchService`
- `suggest_fix` -> `SuggestFixService`
- `github_issue_context` -> `RequirementsService`（内部依赖 `gitai-github` client）
- `validate_jsonl` 保持纯工具（可以直接在 mcp crate 内）

**Step 2: Web handlers 改为调用 `gitai-services`**
- `/scan/submit`：调用 `ScanService`，返回 `ScanEnvelopeV1`
- `/scan/ingest`：只做鉴权 + 存储，不再重复 apply ignore（改为“ingest 即存原样 envelope”或由 service 提供 normalize）

**Step 3: CLI guard 改为调用 `GuardService`**
- CLI 只负责 args 解析、输出格式化、退出码。

---

### Task 5: 多二进制发布（A 方案落地）

**Files:**
- Create: `gitai-mcp/src/main.rs`
- Create: `gitai-web/src/main.rs`
- Modify: `gitai/src/main.rs`
- Modify: root `Cargo.toml`（workspace members/targets）

**Step 1: `gitai-mcp` 变为独立 bin**
- 负责：启动 MCP server，注册 tools/resources/prompts（tools 调 services）

**Step 2: `gitai-web` 变为独立 bin**
- 负责：启动 Axum server（handlers 调 services）

**Step 3: `gitai` 移除 `web/mcp` 子命令（或改为提示/exec 其他二进制）**
- 目标：入口不互相依赖；部署时按需要启动对应 bin。

---

### Task 6: Devtools “只做 devtools”（剥离生产能力）

**Files:**
- Modify: `gitai-devtools/src/sast.rs`（move out）
- Modify: `gitai-scanner/src/pipeline.rs`（Remote SAST client 依赖从 devtools 改为 `gitai-io` 或 `gitai-scanner` 子模块）

**Step 1: 将 `SastClient` 移到 `gitai-io` 或 `gitai-scanner::remote`**
- `gitai-devtools` 保留 mock server、fixtures、课程用内容。

**Step 2: 保证“默认离线可用”**
- 未配置 remote 时：不报错，只在 `warnings` 提示不可用。

---

### Task 7: 工具“有用性/可靠性”审计与最小化

**Files:**
- Modify: `docs/ARCHITECTURE_DEEP_DIVE.md`
- Create: `docs/TOOLS.md`
- Test: `gitai-mcp/tests/tools_test.rs`（补覆盖）

**Step 1: 为 1-7 能力写“存在理由 + 可靠性策略 + 失败语义”**
- 输出到 `docs/TOOLS.md`

**Step 2: 统一错误策略**
- 约定：MCP tool 永远返回 `CallToolResult`（错误时 `is_error=true` + 文本摘要），Web 返回结构化 JSON error，CLI 返回 exit code + 人类可读。

---

## Exit Criteria（完成定义）

1. `cargo clippy --workspace --all-targets --all-features -- -D warnings` 通过。
2. `scripts/test_cross_entry_consistency.sh` 在“多二进制模式”下通过。
3. 入口依赖约束满足：`gitai` 不依赖 `gitai-web`/`gitai-mcp`；`gitai-core` 无 IO。
4. 文档齐全：`docs/ARCHITECTURE_DEEP_DIVE.md` 更新 + 新增 `docs/TOOLS.md`。
