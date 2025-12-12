# Repository Guidelines

## Project Structure & Module Organization
- Workspace root (`Cargo.toml`) aggregates crates: `gitai-core` (domain models/algorithms), `gitai-mcp` (MCP protocol + tools), `gitai-scanner` (security engine), `gitai-web` (Axum server), `gitai-cli` (CLI entry), `gitai-devtools` (mock DevOps).
- Shared settings live at the root (`rustfmt.toml`, `deny.toml`); docs in `docs/`; each crate keeps integration tests under `tests/`.
- Build artifacts land in `target/`; keep it untracked.

## Build, Test, and Development Commands
- `cargo fmt` — apply shared Rustfmt rules (100 cols, grouped imports, 4-space indent).
- `cargo clippy --workspace -- -D warnings` — lint everything; no warnings in CI.
- `cargo build --workspace` — debug build; add `--release` for perf checks.
- `cargo test --workspace` — unit + integration suites; narrow with `--package <crate>` when needed.
- `cargo bench` — Criterion benches (reports in `target/criterion`).
- `cargo doc --workspace --open` — generate API docs; document new public items.

## Coding Style & Naming Conventions
- Rust 2024 Edition; formatting locked by `rustfmt.toml` (100-char max, grouped imports, block indent).
- Modules/files stay `snake_case`; types `UpperCamelCase`; functions/vars `snake_case`; constants `SCREAMING_SNAKE`.
- Keep pure logic in `gitai-core`; handle I/O and side effects in `gitai-cli`/`gitai-web` entry points.
- Prefer `Result` + `thiserror`; log structured fields with `tracing` instead of string concatenation.
- Mirror module paths with tests (e.g., `src/scanner/mod.rs` → `tests/scanner_*.rs` or inline `mod tests`).

## Testing Guidelines
- Run `cargo test --workspace` before pushing; use `#[tokio::test]` for async paths.
- Cover new public APIs with unit tests; add cross-crate integration tests under each crate’s `tests/`.
- Extend Criterion benches for perf-sensitive logic; flag regressions in PRs.
- Prioritize coverage on security flows (token detection, dependency graph checks); note any gaps.

## Commit & Pull Request Guidelines
- Use conventional commits as in history: `feat(scope): ...`, `fix(scope): ...`, `chore: ...`; scope per crate/subsystem.
- PR checklist: concise summary + rationale, test commands run, linked issues/tasks, screenshots for UI-facing work.
- Keep PRs small and focused; prefer follow-ups over grab-bag changes.
- Call out config updates (`deny.toml`, `rustfmt.toml`) explicitly in the description.

## Security & Configuration Tips
- Do not commit secrets; load tokens via env vars and keep `.env` out of git.
- Run `cargo clippy` and `cargo test` before using MCP or scanner tools to reduce noisy failures.
- When changing scanner rules or MCP tools, document expected behavior in `docs/` and add regression tests with the rule change.
