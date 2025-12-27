# P0 Decoupling (Services + SAST) Implementation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Fix the two P0 architecture issues without changing external behavior: (1) entrypoints (`gitai`, `gitai-web`) must not depend on MCP tools for reusable logic; (2) `gitai-scanner` must not depend on `gitai-devtools`.

**Architecture:** Introduce a shared “services” crate that owns reusable orchestration utilities (suggest-fix context gathering, architecture execution helpers, snippet building) and is called by MCP tools + Web + CLI. Introduce a scanner-local (or dedicated) SAST client trait/types so scanner can call remote SAST without depending on devtools; devtools becomes a provider/mock implementation only.

**Tech Stack:** Rust 2024 workspace; `tokio`, `axum`, `serde`, `thiserror`, `tracing`.

---

## Scope & Non-goals

**In scope**
- Create a new crate `gitai-services` and migrate reusable logic out of `gitai-mcp::tools` where it is currently consumed by Web/CLI.
- Rewire:
  - `gitai-web` to use `gitai-services` directly (remove `gitai-web -> gitai-mcp` dependency).
  - `gitai` (CLI Guard) to use `gitai-services` and `gitai-core` (remove guard’s direct dependency on MCP tools).
- Decouple remote SAST:
  - Remove `gitai-scanner -> gitai-devtools` dependency by moving SAST client + DTOs to a scanner-owned module/crate.
  - Keep `gitai-devtools` as mock server + optional client implementation used by tests/demos.

**Non-goals (explicitly deferred)**
- No public API redesign for MCP protocol or Web endpoints.
- No behavioral changes to scan findings/guard outcomes beyond incidental formatting.
- No “big refactor” of stores, auth, or UI templates.

## Success Criteria (must all hold)
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` passes.
- `cargo test --workspace --all-features` passes.
- Workspace path deps become:
  - `gitai-web` no longer depends on `gitai-mcp`.
  - `gitai-scanner` no longer depends on `gitai-devtools`.
- CLI `gitai guard` and Web `/scan/suggest_fix` still return the same JSON payload shape for `suggest_fix` (the MCP tool should remain compatible).

---

## Task 1: Add new crate `gitai-services`

**Files:**
- Create: `gitai-services/Cargo.toml`
- Create: `gitai-services/src/lib.rs`
- Modify: `Cargo.toml` (workspace members)

**Step 1: Create crate skeleton**
- Add `gitai-services` to workspace members.
- Dependencies (initial): `gitai-core`, `gitai-scanner`, `serde`, `serde_json`, `thiserror`, `tracing`.
- No dependency on `gitai-mcp`, `gitai-web`, `gitai-devtools`.

**Step 2: Add minimal public API surface**
Create modules (empty or minimal) in `gitai-services/src/lib.rs`:
- `pub mod suggest_fix;`
- `pub mod architecture;`
- `pub mod snippets;`

**Step 3: Add compilation-only test**
- Add a tiny `#[test]` in `gitai-services/src/lib.rs` asserting crate loads (prevents accidental unused crate).

**Verification**
- Run: `cargo check -p gitai-services`
- Expected: exit 0.

---

## Task 2: Extract shared “two-text payload” helpers + snippet builder into services

**Files:**
- Create: `gitai-services/src/snippets.rs`
- Create: `gitai-services/src/util.rs` (optional)
- Modify: `gitai/src/guard.rs`
- Modify: `gitai-web/src/lib.rs`

**Step 1: Write failing tests (services)**
Add unit tests in `gitai-services/src/snippets.rs`:
- `build_snippet_window` returns correct context around a given 1-based line.
- Handles bounds (beginning/end of file) deterministically.

Expected: tests fail until implementation exists.

**Step 2: Implement minimal snippet utility**
Implement in services:
- `pub fn snippet_from_source(source: &str, line: u32, context: usize) -> String`
- `pub fn read_snippet(path: &Path, line: u32, context: usize) -> Option<String>` (I/O helper; keep small and pure)

**Step 3: Rewire Web**
Replace Web’s local snippet logic in `gitai-web/src/lib.rs` `scan_suggest_fix` to call services snippet helper.

**Step 4: Rewire CLI Guard**
Replace CLI Guard’s `build_snippets` logic in `gitai/src/guard.rs` to call services helper.

**Verification**
- Run: `cargo test -p gitai-services`
- Run: `cargo test -p gitai-web --all-features`
- Run: `cargo test -p gitai --all-features`

---

## Task 3: Extract “architecture execution” out of MCP tool usage (CLI)

**Problem**
- Today: `gitai/src/guard.rs` calls `gitai_mcp::ArchitectureTool` directly.
- Target: `gitai-services` owns “run architecture auto discovery + analyzer” function; CLI calls services.

**Files:**
- Create: `gitai-services/src/architecture.rs`
- Modify: `gitai/src/guard.rs`
- Modify: `gitai/Cargo.toml`

**Step 1: Add failing tests for deterministic inputs**
In `gitai-services/src/architecture.rs` add tests:
- Given explicit `edges`, `target`, returns stable impact summary shape (use `gitai-core` analyzer).
- For `auto` mode, restrict to fixture directory with known tiny dependency set.

**Step 2: Implement `run_architecture_summary`**
In `gitai-services`:
- Input: `root: &Path`, `changed_files: &[String]`, `include_git_changes: bool`, `granularity: enum {file,symbol}`
- Implementation:
  - Use `gitai-core` discovery engine (same as MCP tool) to build graph/symbol graph.
  - Return a structured Rust type (not MCP `ToolContent`).

**Step 3: Replace CLI Guard call-site**
In `gitai/src/guard.rs`:
- Delete `ArchitectureTool` usage.
- Call `gitai_services::architecture::run_architecture_summary` and keep existing report JSON shape by serializing returned struct into the same `payload` fields currently expected.

**Verification**
- Run: `cargo clippy -p gitai --all-features -- -D warnings`
- Run: `cargo test -p gitai --all-features`

---

## Task 4: Extract SuggestFix “prompt assembly + context gathering” into services

**Problem**
- Today: `SuggestFixTool` (in `gitai-mcp`) contains substantial reusable logic (auto snippet read, imports, downstream impact analysis).
- Web and CLI should not need to depend on MCP tools for this.

**Files:**
- Create: `gitai-services/src/suggest_fix.rs`
- Modify: `gitai-mcp/src/tools/suggest_fix.rs`
- Modify: `gitai-web/src/lib.rs`
- Modify: `gitai/src/guard.rs`
- Modify: `gitai-mcp/Cargo.toml` (add `gitai-services`)
- Modify: `gitai-web/Cargo.toml` (remove `gitai-mcp`, add `gitai-services`)
- Modify: `gitai/Cargo.toml` (add `gitai-services`)

**Step 1: Services API design (minimal)**
Define in `gitai-services`:
- Input struct `SuggestFixInput`:
  - `vulnerabilities: Vec<Vulnerability>`
  - `code_snippets: Option<HashMap<String,String>>`
  - `dependencies: Option<HashMap<String, DepContext>>`
  - `requirements: Option<RequirementContext>`
  - `language: Option<String>`
  - `resolve_downstream: bool`
  - `root: Option<PathBuf>`
  - `mode: enum {Text, Json, Both}`
- Output struct `SuggestFixOutput`:
  - `summary: String`
  - `payload_json: serde_json::Value` (must include `prompt` and any other fields currently emitted)

**Step 2: Golden tests for payload compatibility**
Add tests in `gitai-services/src/suggest_fix.rs`:
- Construct 1-2 fake vulnerabilities + snippets and assert `payload_json["prompt"]` exists and summary is non-empty.
- Optional: add snapshot-like stable assertions on key fields (avoid full string snapshots).

**Step 3: Implement services suggest_fix**
Move logic from MCP tool into services, including:
- snippet sanitization (MAX_SNIPPET_LEN)
- `resolve_downstream` path normalization
- import extraction (if still needed)

**Step 4: Slim MCP tool**
Modify `gitai-mcp/src/tools/suggest_fix.rs`:
- Keep MCP argument parsing + validation.
- Call `gitai_services::suggest_fix::suggest_fix(...)`.
- Convert to `CallToolResult` as before.

**Step 5: Rewire Web endpoint**
Modify `gitai-web/src/lib.rs` `scan_suggest_fix`:
- Remove `gitai_mcp::{SuggestFixTool, Tool, ToolContent}` usage entirely.
- Call services and return `{summary, payload, ai_answer}` as today.

**Step 6: Rewire CLI Guard**
Modify `gitai/src/guard.rs`:
- Remove `SuggestFixTool` usage.
- Call services; keep the same report fields.

**Verification**
- Run: `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- Run: `cargo test --workspace --all-features`

---

## Task 5: Decouple remote SAST from `gitai-devtools` (remove `gitai-scanner -> gitai-devtools`)

**Problem**
- `gitai-scanner` imports `gitai_devtools::sast::{SastClient,...}`.
- Target: scanner owns remote SAST interface/types; devtools is only an implementation/mock.

**Files (Option A: keep inside scanner)**
- Create: `gitai-scanner/src/remote_sast.rs`
- Modify: `gitai-scanner/src/pipeline.rs`
- Modify: `gitai-scanner/src/lib.rs`
- Modify: `gitai-scanner/Cargo.toml` (remove dep on `gitai-devtools`)
- Modify: `gitai-devtools/src/sast.rs` (either move to scanner or re-implement against new types)
- Modify tests referencing old path.

**Step 1: Define scanner-owned remote SAST types**
In `gitai-scanner/src/remote_sast.rs`:
- `pub struct RemoteSastClient { ... }` or `pub trait RemoteSast { async fn scan(...) -> ... }`
- DTOs: request/response/input, plus `remote_sast_fallback_finding(...)`

**Step 2: Add failing tests**
In `gitai-scanner/src/remote_sast.rs` tests:
- Ensure fallback finding has stable ID and severity.
- Ensure request serialization (if used) matches existing devtools contract.

**Step 3: Update pipeline**
In `gitai-scanner/src/pipeline.rs`:
- Replace imports with scanner-owned module.
- Ensure pipeline still supports `RemoteScanMode::{Off,Auto,Always}`.

**Step 4: Update devtools**
In `gitai-devtools`:
- Keep mock server endpoints stable.
- Either:
  - re-export scanner remote_sast client types for compatibility, or
  - implement devtools-specific client that implements scanner trait (preferred).

**Verification**
- Run: `cargo metadata` and confirm `gitai-scanner` has no path dep on `gitai-devtools`.
- Run: `cargo test --workspace --all-features`.

---

## Task 6: Update documentation & diagrams to reflect new boundaries

**Files:**
- Modify: `docs/ARCHITECTURE_REVIEW.md`
- Modify: `ARCHITECTURE.md` / `docs/ARCHITECTURE_DEEP_DIVE.md` (as needed)

**Steps**
- Update crate dependency graph.
- Add explicit “services layer” description and a “no entrypoint depends on MCP tools” rule.

---

## Verification Matrix (run in this order)

1) Format: `cargo fmt --all`
2) Lint: `cargo clippy --workspace --all-targets --all-features -- -D warnings`
3) Tests: `cargo test --workspace --all-features`

Expected: all exit 0.

---

## Execution options

Plan complete and saved to `docs/plans/2025-12-26-p0-decoupling-services-and-sast.md`.

Two execution options:
1) **Subagent-Driven (this session)** — I dispatch fresh subagent per task, review between tasks.
2) **Parallel Session (separate)** — Open a new session and run superpowers:executing-plans.

Which approach?

