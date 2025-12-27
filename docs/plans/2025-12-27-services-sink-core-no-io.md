# Services Sink + `gitai-core` No-IO Implementation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Continue TODO #1/#2 by pushing orchestration into `gitai-services` and removing all non-test IO from `gitai-core`.

**Architecture:** Split current `gitai-core::graph::*` modules into (a) pure parsing/analysis and (b) IO adapters (filesystem traversal, file reads, cache reads/writes, query-pack file reads). Put adapters in `gitai-io`, then have `gitai-services` orchestrate and expose workflows for CLI/MCP/Web.

**Tech Stack:** Rust 2024 workspace, `tree-sitter`, `serde`, `tracing`; new IO lives in `gitai-io`.

---

### Task 1: Baseline inventory (IO hotspots + call sites)

**Files:**
- Inspect: `gitai-core/src/graph/discovery.rs`
- Inspect: `gitai-core/src/graph/queries.rs`
- Inspect: `gitai-core/src/graph/rust_semantic.rs`
- Inspect: `gitai-services/src/architecture.rs`
- Inspect: `gitai-mcp/src/tools/architecture.rs`

**Step 1: Locate IO in core**
- Run: `rg -n "std::fs|read_dir\\(|read_to_string\\(|File::open\\(" gitai-core/src/graph -S`
- Expected: matches only in the three target modules + tests.

**Step 2: Locate call sites**
- Run: `rg -n "DiscoveryEngine::|read_query\\(|discover_rust_symbol_graph" -S`
- Expected: `gitai-services` + MCP/web callers show current entrypoints.

---

### Task 2: Move filesystem discovery IO from core → `gitai-io`

**Files:**
- Create: `gitai-io/src/discovery.rs`
- Modify: `gitai-io/src/lib.rs`
- Modify: `gitai-core/src/graph/discovery.rs`
- Modify: `gitai-services/src/architecture.rs`
- Modify: `gitai-mcp/src/tools/architecture.rs`

**Step 1: Add `gitai_io::discovery::discover_file_deps(...)`**
- Implement traversal, guardrails, file-size/total-bytes/time truncation, and file reads in `gitai-io`.
- Return the existing `gitai_core::graph::discovery::DiscoveryResult` (or the types moved into core and re-used).

**Step 2: Make `gitai-core::graph::discovery` pure**
- Remove `std::fs` usage.
- Keep types (`DiscoveryResult`, `FileDeps`, `DiscoverySummary`, guardrails) + parsing-only helpers.

**Step 3: Update callers**
- Switch `gitai-services` and MCP architecture paths to call `gitai_io::discovery`.

**Step 4: Verify**
- Run: `cargo test -p gitai-core`
- Expected: PASS

---

### Task 3: Move query-pack file reads from core → `gitai-io`

**Files:**
- Create: `gitai-io/src/queries.rs`
- Modify: `gitai-io/src/lib.rs`
- Modify: `gitai-core/src/graph/queries.rs`
- Modify: any caller of `read_query`

**Step 1: Introduce pure dir resolution in core**
- Keep `candidate_query_dirs(root)` and constants in core (pure path building).

**Step 2: Add `gitai_io::queries::read_query(...)`**
- IO wrapper calls `gitai_core::graph::queries::candidate_query_dirs` and does `read_to_string`.

**Step 3: Switch core code that reads queries**
- `gitai-core` should no longer call `std::fs::read_to_string` directly.
- Update call sites to use `gitai_io::queries::read_query`.

**Step 4: Verify**
- Run: `cargo test -p gitai-core`
- Expected: PASS

---

### Task 4: Move Rust semantic graph IO (file reading + walking + cache) from core → `gitai-io`

**Files:**
- Create: `gitai-io/src/rust_semantic.rs`
- Modify: `gitai-io/src/lib.rs`
- Modify: `gitai-core/src/graph/rust_semantic.rs`
- Modify: `gitai-services/src/architecture.rs`
- Modify: `gitai-mcp/src/tools/architecture.rs`

**Step 1: Refactor core into in-memory APIs**
- Add core entrypoints that accept file contents / in-memory file list (no filesystem access).
- Keep symbol-graph construction and analysis pure.

**Step 2: Add IO wrapper in `gitai-io`**
- Implement file discovery + `read_to_string` + cache read/write in `gitai-io`.
- Call the new core in-memory APIs.

**Step 3: Update service/MCP call sites**
- Use `gitai_io::rust_semantic::discover_rust_symbol_graph(...)` (new) instead of core’s IO-bound function.

**Step 4: Verify**
- Run: `cargo test -p gitai-core`
- Run: `cargo test -p gitai-services`
- Expected: PASS

---

### Task 5: Services downshift (architecture orchestration)

**Files:**
- Modify: `gitai-services/src/architecture.rs`
- Modify: `gitai-mcp/src/tools/architecture.rs`
- Modify: `gitai-web/src/lib.rs` (if it has architecture endpoints)

**Step 1: Move orchestration into `gitai-services`**
- Export a single “architecture summary” function that callers can reuse.
- Keep MCP/Web as adapters (input shaping + output formatting).

**Step 2: Verify**
- Run: `cargo test -p gitai-services`

---

### Task 6: Full workspace verification

**Step 1: Format**
- Run: `cargo fmt`

**Step 2: Test**
- Run: `cargo test --workspace --all-features`

**Step 3: Clippy**
- Run: `cargo clippy --workspace --all-targets --all-features -- -D warnings`

**Optional Step 4: Cross-entry consistency**
- Run: `bash scripts/test_cross_entry_consistency.sh`
- Note: requires local port binds and may need escalation approval.

