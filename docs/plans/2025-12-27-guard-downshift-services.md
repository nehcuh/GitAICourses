# Guard Downshift to `gitai-services` Design + Implementation Plan

**Goal:** Complete TODO #1 by moving the full `gitai guard` orchestration (current `gitai/src/guard.rs::execute_guard`) into `gitai-services`, leaving `gitai` CLI as a thin adapter (arg parsing + formatting + exit codes + optional writeback/webhook).

**Architecture:** Introduce `gitai_services::guard` as the single reusable orchestration entrypoint. It accepts a serializable `GuardParams` (no Clap) and returns `GuardOutcome { report, exit_code }`. CLI stays responsible for network writeback side-effects (`github_comment`, `github_check`, `GUARD_WEBHOOK_URL`) and output formatting.

**Tech Stack:** Rust 2024 workspace; reuse existing services modules (`scan`, `architecture`, `suggest_fix`, `snippets`); requirements provider implementations live in `gitai-services` (GitHub + devops mock).

---

### Task 1: Define services API for guard

**Files:**
- Create: `gitai-services/src/guard.rs`
- Modify: `gitai-services/src/lib.rs`
- Modify: `gitai-services/Cargo.toml`

**Step 1: Add public types**
- `GuardParams` (root, changed/no_git_auto, fail_on, max_findings, snippet_context, resolve_downstream, remote_sast config, requirement config)
- `GuardOutcome` (report + exit_code)
- `GuardError` (invalid params + internal)

**Step 2: Implement `run_guard(params) -> GuardOutcome`**
- Move orchestration from CLI: changed files → scan → requirements → architecture → suggest_fix → decision → assemble `GuardReport`.
- Reuse `gitai-services` helpers where possible.
- Keep behavior compatible: same `GuardReport` fields and decision semantics.

**Verification**
- Run: `cargo test -p gitai-services`
- Expected: PASS

---

### Task 2: Migrate requirements providers into services

**Files:**
- Modify: `gitai-services/src/guard.rs`

**Step 1: Move GitHub issue auto-inference helpers**
- `extract_issue_numbers`, `parse_issue_ref`, `infer_issue_ref` (uses `GITHUB_EVENT_PATH` + `git` commands)

**Step 2: Move provider factory**
- `GitHubIssueProvider` implementing `gitai_core::RequirementProvider`
- `DevOpsMockProvider` wiring (keep as-is for now)

**Verification**
- Run: `cargo test -p gitai-services`
- Expected: PASS

---

### Task 3: Thin the CLI adapter

**Files:**
- Modify: `gitai/src/guard.rs`
- Modify: `gitai/Cargo.toml` (if needed)

**Step 1: Replace `execute_guard` body**
- Convert `GuardCmd` → `gitai_services::guard::GuardParams`
- Call `gitai_services::guard::run_guard(...)`

**Step 2: Keep side effects in CLI**
- Keep `write_pr_comment`, `write_check_run`, `post_guard_webhook` in `gitai/src/guard.rs` and apply them after services returns the report.

**Step 3: Move tests**
- Move tests that cover provider/issue parsing to `gitai-services` (leave CLI-only tests in `gitai`).

**Verification**
- Run: `cargo test -p gitai`
- Expected: PASS

---

### Task 4: Guard-focused verification

**Step 1: Workspace checks**
- Run: `cargo fmt`
- Run: `cargo test -p gitai-services -p gitai --all-features`
- Run: `cargo clippy --workspace --all-targets --all-features -- -D warnings`

**Optional Step 2: End-to-end smoke**
- Run: `cargo run -p gitai -- guard --root . --no-git-auto --changed gitai/src/main.rs --fail-on none`
- Expected: exit 0 and prints report.

---

## Execution options

Plan saved. Two execution options:
1) **Subagent-Driven (this session)** — I dispatch small tasks and verify each step.
2) **Parallel Session** — run `executing-plans` in a fresh session/worktree and execute with checkpoints.

Which approach?
