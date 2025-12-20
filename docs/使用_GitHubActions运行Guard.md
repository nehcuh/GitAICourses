# GitHub Actions：运行 `gitai-cli guard`（PR Comment + Check Run + 拦截）

本文档对应示例工作流：`.github/workflows/gitai_guard.yml`。

## 目标

- PR 触发运行 `gitai-cli guard`
- 自动发现 PR 变更文件（优先 `git status`，为空时使用 PR files API）
- 需求对齐（可选）：从 PR body / commit message / branch name 推断 `#123`，并拉取 Issue 作为 `RequirementContext`
- 写回：把 Guard 摘要写回 PR Comment（幂等更新，避免刷屏）
- 写回（可选）：把 Guard 决策写回为 GitHub Check Run（便于设置 required checks）
- 拦截：Guard 根据 `--fail-on` 返回 exit code，让 workflow 可阻断合并

## Workflow 关键点

- `permissions`（写回必需）：
  - `contents: read`
  - `pull-requests: write`
  - `issues: write`
  - `checks: write`（启用 `--github-check` 时需要）
- `GITHUB_TOKEN`：Actions 默认提供（用于 GitHub API 读取/写回）。
- 扫描引擎：示例工作流会尝试安装 `semgrep` 并拉取 `semgrep-rules`，然后通过环境变量：
  - `OPENGREP_BIN=$(command -v semgrep)`
  - `SEMGREP_RULES_PATH=$HOME/.cache/semgrep-rules`
  来启用真实扫描；若安装/拉取失败，Guard 会自动降级为 Mock 扫描并在 `warnings` 中提示。

## 常见问题

- Fork PR 不评论：示例工作流默认只对「同仓库 PR」运行（避免 fork PR 场景下 `GITHUB_TOKEN` 无写入权限导致失败）。
- 评论写回失败但不阻塞：Guard 默认 best-effort；如需强制写回成功，给 Guard 增加 `--github-comment-strict`。
- Check Run 写回失败但不阻塞：同样默认 best-effort；如需强制写回成功，给 Guard 增加 `--github-check-strict`。
- 没有自动识别到 `#123`：确保 PR title/body（或 commit message / branch name）包含 `#123`，并启用 `--github-issue-auto`；或直接传 `--github-issue "#123"`。
- Rate limit：如遇到 `403`/`rate limit`，Guard 会降级为“无需求上下文/无法推断变更文件”等，并在 `warnings` 中提示；建议稍后重试或使用权限更完整的 token。

## 自定义建议

- 改拦截阈值：`--fail-on critical|high|medium|low|none`
- 改输出：CI 默认建议用 `--format human`，避免把 `suggest_fix` 的提示词/片段打到日志里
