#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'EOF'
bootstrap_github_issues.sh

Create GitAI GitHub integration labels, milestones, and issues via GitHub CLI (gh).

Usage:
  bash scripts/bootstrap_github_issues.sh [--repo owner/repo] [--dry-run]

Examples:
  bash scripts/bootstrap_github_issues.sh
  bash scripts/bootstrap_github_issues.sh --repo nehcuh/gitai
  bash scripts/bootstrap_github_issues.sh --dry-run

Requirements:
  - gh CLI installed and authenticated: gh auth login
  - Repo permissions to create labels/milestones/issues
EOF
}

REPO=""
DRY_RUN="0"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --repo)
      REPO="${2:-}"
      shift 2
      ;;
    --dry-run)
      DRY_RUN="1"
      shift
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

require_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "Missing command: $1" >&2
    exit 1
  fi
}

run() {
  if [[ "$DRY_RUN" == "1" ]]; then
    printf '+ '
    printf '%q ' "$@"
    printf '\n'
    return 0
  fi
  "$@"
}

require_cmd gh

if [[ "$DRY_RUN" != "1" ]]; then
  if ! gh auth status -h github.com >/dev/null 2>&1; then
    echo "gh is not authenticated for GitHub.com. Run: gh auth login" >&2
    exit 1
  fi
fi

parse_owner_repo() {
  local url="$1"
  url="${url%/}"
  url="${url%.git}"
  if [[ "$url" =~ github\.com[:/]+([^/]+)/([^/]+)$ ]]; then
    echo "${BASH_REMATCH[1]}/${BASH_REMATCH[2]}"
    return 0
  fi
  return 1
}

infer_repo_from_git_remote() {
  if ! command -v git >/dev/null 2>&1; then
    return 1
  fi
  local url
  url="$(git remote get-url origin 2>/dev/null || true)"
  if [[ -z "$url" ]]; then
    return 1
  fi
  parse_owner_repo "$url"
}

if [[ -z "$REPO" ]]; then
  if [[ -n "${GITHUB_REPOSITORY:-}" ]]; then
    REPO="$GITHUB_REPOSITORY"
  else
    REPO="$(infer_repo_from_git_remote || true)"
  fi
fi

if [[ -z "$REPO" ]]; then
  cat >&2 <<'EOF'
Unable to infer target repo.

Provide one of:
  - --repo owner/repo
  - env: GITHUB_REPOSITORY=owner/repo
  - a git remote named "origin" pointing to GitHub.com
EOF
  exit 1
fi

echo "Target repo: $REPO"
echo "Dry-run: $DRY_RUN"

create_label() {
  local name="$1"
  local color="$2"
  local description="$3"
  run gh label create "$name" --repo "$REPO" --color "$color" --description "$description" --force
}

ensure_milestone() {
  local title="$1"

  if [[ "$DRY_RUN" == "1" ]]; then
    run gh api -X POST "repos/${REPO}/milestones" -f title="$title"
    echo "Milestone (dry-run): $title"
    return 0
  fi

  if gh api "repos/${REPO}/milestones?state=all&per_page=100" --paginate --jq '.[].title' \
    | grep -Fxq "$title"; then
    echo "Milestone exists: $title"
    return 0
  fi

  run gh api -X POST "repos/${REPO}/milestones" -f title="$title" >/dev/null
  echo "Milestone created: $title"
}

issue_key_exists() {
  local key="$1"
  if [[ "$DRY_RUN" == "1" ]]; then
    return 1
  fi
  local query="in:title \"${key}\""
  local count
  count="$(gh issue list --repo "$REPO" --state all --search "$query" --limit 1 --json number --jq 'length' \
    2>/dev/null || echo "0")"
  [[ "$count" != "0" ]]
}

create_issue() {
  local key="$1"
  local title="$2"
  local labels_csv="$3"
  local milestone_title="$4"
  local body_file="$5"

  if issue_key_exists "$key"; then
    echo "Issue exists, skip: $title"
    return 0
  fi

  run gh issue create \
    --repo "$REPO" \
    --title "$title" \
    --label "$labels_csv" \
    --milestone "$milestone_title" \
    --body-file "$body_file"
}

echo
echo "==> Creating labels"

create_label "priority:P0" "b60205" "Must-have / highest priority"
create_label "priority:P1" "d93f0b" "Should-have / medium priority"
create_label "priority:P2" "fbca04" "Nice-to-have / low priority"

create_label "area:github" "0366d6" "GitHub API integration"
create_label "area:cli" "0e8a16" "CLI (gitai-cli)"
create_label "area:mcp" "5319e7" "MCP server/tools"
create_label "area:core" "0052cc" "Core domain models/logic"
create_label "area:docs" "0075ca" "Documentation"
create_label "area:test" "c2e0c6" "Tests"

create_label "type:feature" "1d76db" "New feature"
create_label "type:fix" "d73a4a" "Bug fix"
create_label "type:chore" "6f42c1" "Maintenance/refactor"
create_label "type:docs" "0075ca" "Docs changes"

create_label "milestone:M3" "a2eeef" "Roadmap milestone M3"
create_label "milestone:M3.5" "a2eeef" "Roadmap milestone M3.5"

echo
echo "==> Creating milestones"

M3_TITLE="M3 - GitHub Read (Issue Context)"
M35_TITLE="M3.5 - GitHub Writeback (PR Comment)"
ensure_milestone "$M3_TITLE"
ensure_milestone "$M35_TITLE"

echo
echo "==> Creating issues"

tmp_dir="$(mktemp -d)"
cleanup() {
  rm -rf "$tmp_dir"
}
trap cleanup EXIT

body_gh_001="$tmp_dir/GITAI-GH-001.md"
cat >"$body_gh_001" <<'EOF'
**Labels**: `priority:P0`, `area:github`, `type:feature`, `milestone:M3`

## 目标
- 提供一个可复用的 GitHub REST Client（基于 `reqwest`），支持 GitHub.com（默认 `https://api.github.com`）。
- 统一封装鉴权、请求头、错误模型、限流信息解析，供 CLI/MCP/未来 Web 复用。

## Scope（Checklist）
- [ ] 读取 token：`GITHUB_TOKEN`（空则进入“未鉴权模式”，仅允许公开仓库/或直接报错，由上层决定）
- [ ] 默认 headers：`User-Agent`、`Accept: application/vnd.github+json`、`X-GitHub-Api-Version`
- [ ] 基础错误模型：
  - `Unauthorized(401)` / `Forbidden(403)` / `NotFound(404)` / `RateLimited(403/429)` / `ServerError(5xx)` / `Deserialize` / `Transport`
- [ ] 解析 rate limit headers（若存在）：`X-RateLimit-Remaining`、`X-RateLimit-Reset`
- [ ] 结构化日志（tracing fields）：`owner`、`repo`、`endpoint`、`status`、`rate_remaining`
- [ ] 支持注入 `base_url`（测试用 mock server）

## 非目标
- GraphQL
- 自动重试（先只提供 rate limit 信息；重试策略由上层决定）

## 验收标准
- 在无外网测试环境下，通过纯单测覆盖：401/403/404/429/5xx 与正常 200 JSON 的解析与错误模型。

## 测试建议
- 单测：对响应解析函数（status + headers + body）做 table-driven tests（无需外网/无需起监听端口）。
EOF

create_issue \
  "[GITAI-GH-001]" \
  "[GITAI-GH-001] GitHub REST Client 基础能力（auth/headers/error/rate-limit）" \
  "priority:P0,area:github,type:feature,milestone:M3" \
  "$M3_TITLE" \
  "$body_gh_001"

body_gh_002="$tmp_dir/GITAI-GH-002.md"
cat >"$body_gh_002" <<'EOF'
**Labels**: `priority:P0`, `area:cli`, `area:github`, `type:feature`, `milestone:M3`

## 目标
- 在本地与 GitHub Actions 两种环境下稳定得到 `owner/repo`。

## Scope（Checklist）
- [ ] 优先读取 `GITHUB_REPOSITORY`（Actions 环境）
- [ ] 本地 fallback：执行 `git remote get-url origin` 解析 repo
- [ ] 支持常见 remote 形态：
  - `https://github.com/OWNER/REPO.git`
  - `git@github.com:OWNER/REPO.git`
  - `https://github.com/OWNER/REPO`
- [ ] 提供显式参数兜底：`--github-repo owner/repo`

## 验收标准
- 输入上述 3 种 remote 形态，输出 `owner/repo` 一致且去掉 `.git`。

## 测试建议
- 单测：对解析函数做 table-driven tests，不依赖真实 git。
EOF

create_issue \
  "[GITAI-GH-002]" \
  "[GITAI-GH-002] Repo 识别：从 git remote / env 推断 owner/repo" \
  "priority:P0,area:cli,area:github,type:feature,milestone:M3" \
  "$M3_TITLE" \
  "$body_gh_002"

body_gh_003="$tmp_dir/GITAI-GH-003.md"
cat >"$body_gh_003" <<'EOF'
**Labels**: `priority:P0`, `area:cli`, `area:github`, `type:feature`, `milestone:M3`

## 目标
- 在尽量不误判的前提下，拿到“本次变更对应的 Issue #”（形态通常为 `#123`）。

## Scope（Checklist）
- [ ] 显式参数优先：`--github-issue 123`
- [ ] 可选自动解析（可开关）：`--github-issue-auto`
  - [ ] branch name（如 `feature/#123-...`）
  - [ ] 最近一次 commit message（如 `Fix: ... #123`）
  - [ ] PR body（如 `Closes #123` / `Fixes #123` / `Resolves #123`）
- [ ] 支持多候选时的策略：
  - 默认选第一个，并在报告里提示“多候选，已选择 X”
  - 或提供 `--github-issue-strategy=first|fail`（可选）

## 验收标准
- 对典型文本样例可稳定提取 `123`；遇到多候选可解释。

## 测试建议
- 单测：正则/解析函数样例覆盖（包含 `closes #123`、`close #123`、`#123`、`owner/repo#123`）。
EOF

create_issue \
  "[GITAI-GH-003]" \
  "[GITAI-GH-003] 需求编号解析：从输入/branch/commit/PR body 提取 #123" \
  "priority:P0,area:cli,area:github,type:feature,milestone:M3" \
  "$M3_TITLE" \
  "$body_gh_003"

body_gh_004="$tmp_dir/GITAI-GH-004.md"
cat >"$body_gh_004" <<'EOF'
**Labels**: `priority:P0`, `area:core`, `area:github`, `type:feature`, `milestone:M3`

## 目标
- 从 Issue Markdown 中抽取结构化验收标准（AC），为 guard 决策与 LLM 提示提供“对题”上下文。

## Scope（Checklist）
- [ ] section 标题识别：`Acceptance Criteria` / `AC` / `验收标准` / `验收条件`（大小写不敏感）
- [ ] checklist 提取：`- [ ]` / `- [x]`
- [ ] 兜底：`body_excerpt`（限制长度，避免输出过大）
- [ ] 输出结构：
  - `acceptance_criteria: Vec<String>`
  - `truncated: bool` + `truncated_reason`

## 验收标准
- 至少覆盖 3 类模板：
  - 有 `## Acceptance Criteria` 且下面是列表
  - 没有 section，但有 checklist
  - 都没有 → `acceptance_criteria=[]` 且 `body_excerpt` 非空

## 测试建议
- 单测：Markdown 样例输入输出断言（table-driven）。
EOF

create_issue \
  "[GITAI-GH-004]" \
  "[GITAI-GH-004] 验收标准抽取：从 Issue body 提取 AC/Checklist" \
  "priority:P0,area:core,area:github,type:feature,milestone:M3" \
  "$M3_TITLE" \
  "$body_gh_004"

body_gh_005="$tmp_dir/GITAI-GH-005.md"
cat >"$body_gh_005" <<'EOF'
**Labels**: `priority:P0`, `area:cli`, `area:github`, `type:feature`, `milestone:M3`

## 目标
- guard 报告里包含 GitHub Issue 的标题/链接/labels/AC 摘要，并在决策解释中引用（可审计）。

## Scope（Checklist）
- [ ] guard 增加参数：
  - `--github-issue 123`（或 `--github-issue-auto`）
  - `--github-repo owner/repo`（可选）
- [ ] guard 报告 schema 增加字段 `requirements`（或 `requirement_context`）
- [ ] human 输出新增区块：
  - Issue 链接 + 标题
  - AC 列表（最多 N 条，更多折叠/省略）
- [ ] 决策解释引用 AC（至少能做到 “本次变更目标：…；验收标准：…”）

## 验收标准
- 给定 issue body，guard 输出能稳定显示 AC；当 GitHub 拉取失败时降级且不崩溃。

## 测试建议
- 集成测试：mock GitHub server + guard 执行（不依赖外网）。
EOF

create_issue \
  "[GITAI-GH-005]" \
  "[GITAI-GH-005] guard 报告注入 GitHub Issue 上下文（RequirementContext）" \
  "priority:P0,area:cli,area:github,type:feature,milestone:M3" \
  "$M3_TITLE" \
  "$body_gh_005"

body_gh_006="$tmp_dir/GITAI-GH-006.md"
cat >"$body_gh_006" <<'EOF'
**Labels**: `priority:P1`, `area:mcp`, `area:github`, `type:feature`, `milestone:M3`

## 目标
- 让 LLM 在对话中可主动拉取 Issue 上下文（尤其是 AC），用于“对题”提示注入。

## Scope（Checklist）
- [ ] Tool 输入：
  - `repo?: "owner/repo"`（缺省用 env 或从 `cwd` 的 git remote 推断）
  - `issue: 123`
- [ ] Tool 输出：
  - 人类可读摘要（标题、链接、AC 数量、是否缺失）
  - 结构化 JSON（RequirementContext）
- [ ] 降级：无 token/权限不足/404 时给出清晰错误与建议

## 验收标准
- MCP `tools/call` 可返回完整结构化上下文；单测覆盖 200/404。
EOF

create_issue \
  "[GITAI-GH-006]" \
  "[GITAI-GH-006] MCP Tool：github_issue_context（GitHub Issue）" \
  "priority:P1,area:mcp,area:github,type:feature,milestone:M3" \
  "$M3_TITLE" \
  "$body_gh_006"

body_gh_007="$tmp_dir/GITAI-GH-007.md"
cat >"$body_gh_007" <<'EOF'
**Labels**: `priority:P1`, `area:cli`, `area:github`, `type:feature`, `milestone:M3.5`

## 目标
- 把 guard 结果写回 PR Comment，且可重复运行不刷屏（幂等更新）。

## Scope（Checklist）
- [ ] 获取 PR number：
  - 显式参数：`--github-pr 123`
  - Actions fallback：从 `GITHUB_EVENT_PATH` 解析（可选）
- [ ] Comment marker：`<!-- gitai:guard sha=<SHA> ... -->`
- [ ] 幂等更新逻辑：list comments → find marker → `PATCH` 更新 → else `POST` 创建
- [ ] Markdown 模板：
  - Summary（scan/arch/decision）
  - Requirement（Issue + AC 摘要，可选）
  - Details（折叠的 JSON）
- [ ] 失败降级：写回失败不影响 guard 的 exit code（默认 best-effort，可提供 `--github-comment-strict`）

## 验收标准
- 同一 PR 重复运行多次，只保留/更新 1 条 GitAI 评论。

## 测试建议
- 单测：mock server + 预置 comments 列表，验证 patch/post 分支。
EOF

create_issue \
  "[GITAI-GH-007]" \
  "[GITAI-GH-007] PR Comment 写回（幂等更新 + Markdown 模板）" \
  "priority:P1,area:cli,area:github,type:feature,milestone:M3.5" \
  "$M35_TITLE" \
  "$body_gh_007"

body_gh_008="$tmp_dir/GITAI-GH-008.md"
cat >"$body_gh_008" <<'EOF'
**Labels**: `priority:P2`, `area:cli`, `area:github`, `type:feature`, `milestone:M3.5`

## 目标
- 把 guard 决策写回为 GitHub Check Run（便于配置 required checks）。

## Scope（Checklist）
- [ ] guard 增加参数：
  - `--github-check`
  - `--github-check-strict`
- [ ] GitHub API：
  - list check runs for ref（按 `check_name` 过滤）
  - create check run
  - update check run
- [ ] 幂等策略：同一 commit sha + 同名 check run 优先更新最新一条（避免刷屏）。
- [ ] 结论映射：
  - `ALLOW/WARN` → `success`
  - `BLOCK` → `failure`
- [ ] 安全输出：check run 默认只写摘要与指标，不写 `suggest_fix` 的 prompt/snippets。

## 验收标准
- 在 PR/CI 场景下，能看到名为 `GitAI Guard` 的 Check Run，且结论随策略变化（block 时失败）。

## 测试建议
- 单测：解析响应 + 幂等更新策略；不依赖外网/不启监听端口。
EOF

create_issue \
  "[GITAI-GH-008]" \
  "[GITAI-GH-008] GitHub 写回：Check Run（用于 required checks）" \
  "priority:P2,area:cli,area:github,type:feature,milestone:M3.5" \
  "$M35_TITLE" \
  "$body_gh_008"

body_gh_009="$tmp_dir/GITAI-GH-009.md"
cat >"$body_gh_009" <<'EOF'
**Labels**: `priority:P1`, `area:docs`, `area:github`, `type:docs`, `milestone:M3.5`

## 目标
- 提供可 copy/paste 的 workflow，让用户开箱即用：
  - PR 触发
  - 运行 guard
  - 写回 PR comment
  - guard 决策触发时让 job 失败（拦截）

## Scope（Checklist）
- [ ] 新增文档：需要的 `permissions`
- [ ] 示例 workflow：
  - `on: pull_request`
  - `permissions: contents: read, pull-requests: write, issues: write, checks: write`
  - build + run guard（可用 `cargo run -p gitai-cli -- guard --github-comment --github-check ...`）
  - 传入 PR number（从 event JSON 或 env）
- [ ] 常见问题：token 权限不足、fork PR 权限限制、限流

## 验收标准
- 文档与示例可在 GitHub.com 上跑通（至少在本仓库的 PR 场景可用）。
EOF

create_issue \
  "[GITAI-GH-009]" \
  "[GITAI-GH-009] GitHub Actions 工作流示例（PR：运行 guard + 写回评论）" \
  "priority:P1,area:docs,area:github,type:docs,milestone:M3.5" \
  "$M35_TITLE" \
  "$body_gh_009"

echo
echo "Done."
