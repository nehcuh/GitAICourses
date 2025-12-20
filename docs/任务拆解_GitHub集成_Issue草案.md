# GitHub 集成任务拆解（Issue 草案）

> 创建时间：2025-12-18  
> 目标：把 `GITAI-GH-*` 任务进一步细化为可直接创建到 GitHub 的 Issue 文本  
> 约束：GitHub.com；先 PR Comment；需求来源以 Issue 为主；编号形态 `#123`

## 0. 建议的标签与里程碑（先建好，后续好统计）

> 可直接运行脚本自动创建：`scripts/bootstrap_github_issues.sh`

### Labels（建议）

- `priority:P0` / `priority:P1` / `priority:P2`
- `area:github` `area:cli` `area:mcp` `area:core` `area:docs` `area:test`
- `type:feature` `type:fix` `type:chore` `type:docs`
- `milestone:M3` `milestone:M3.5`

### Milestones（建议）

- `M3 - GitHub Read (Issue Context)`
- `M3.5 - GitHub Writeback (PR Comment)`

## 1. Issue 草案列表

### [GITAI-GH-001] GitHub REST Client 基础能力（auth/headers/error/rate-limit）

**Labels**: `priority:P0`, `area:github`, `type:feature`, `milestone:M3`  
**依赖**: 无

#### 目标
- 提供一个可复用的 GitHub REST Client（基于 `reqwest`），支持 GitHub.com（默认 `https://api.github.com`）。
- 统一封装鉴权、请求头、错误模型、限流信息解析，供 CLI/MCP/未来 Web 复用。

#### Scope（Checklist）
- [x] 读取 token：`GITHUB_TOKEN`（空则进入“未鉴权模式”，仅允许公开仓库/或直接报错，由上层决定）
- [x] 默认 headers：`User-Agent`、`Accept: application/vnd.github+json`、`X-GitHub-Api-Version`
- [x] 基础错误模型（当前实现：`GitHubError`）：
  - `MissingRepo` / `MissingToken` / `InvalidRepo`
  - `Http { status, message }`（覆盖 401/403/404/5xx 等非 2xx）
  - `RateLimited { remaining, reset }`（403 且 `x-ratelimit-remaining<=0`；429 直接视为限流，缺省用 `-1`）
  - `Json` / `Transport`
- [x] 解析 rate limit headers（若存在）：`X-RateLimit-Remaining`、`X-RateLimit-Reset`
- [x] 结构化日志（tracing fields）：`owner`、`repo`、`endpoint`、`status`、`rate_remaining`
- [x] 支持注入 `base_url`（用于 GHES/测试替身）

#### 非目标
- GraphQL
- 自动重试（先只提供 rate limit 信息；重试策略由上层决定）

#### 验收标准
- 在无外网测试环境下，通过纯单测覆盖：401/403/404/429/5xx 与正常 200 JSON 的解析与错误模型。

#### 测试建议
- 单测：对响应解析函数（status + headers + body）做 table-driven tests（无需外网/无需起监听端口）。

---

### [GITAI-GH-002] Repo 识别：从 git remote / env 推断 `owner/repo`

**Labels**: `priority:P0`, `area:cli`, `area:github`, `type:feature`, `milestone:M3`  
**依赖**: `GITAI-GH-001`

#### 目标
- 在本地与 GitHub Actions 两种环境下稳定得到 `owner/repo`。

#### Scope（Checklist）
- [x] 优先读取 `GITHUB_REPOSITORY`（Actions 环境）
- [x] 本地 fallback：执行 `git remote get-url origin` 解析 repo
- [x] 支持常见 remote 形态：
  - `https://github.com/OWNER/REPO.git`
  - `git@github.com:OWNER/REPO.git`
  - `https://github.com/OWNER/REPO`
- [x] 提供显式参数兜底：`--github-repo owner/repo`

#### 验收标准
- 输入上述 3 种 remote 形态，输出 `owner/repo` 一致且去掉 `.git`。

#### 测试建议
- 单测：对解析函数做 table-driven tests，不依赖真实 git。

---

### [GITAI-GH-003] 需求编号解析：从输入/branch/commit/PR body 提取 `#123`

**Labels**: `priority:P0`, `area:cli`, `area:github`, `type:feature`, `milestone:M3`  
**依赖**: `GITAI-GH-002`

#### 目标
- 在尽量不误判的前提下，拿到“本次变更对应的 Issue #”。

#### Scope（Checklist）
- [x] 显式参数优先：`--github-issue 123`
- [x] 可选自动解析（可开关）：`--github-issue-auto`
  - [x] branch name（如 `feature/#123-...`）
  - [x] 最近一次 commit message（如 `Fix: ... #123`）
  - [x] PR body（如 `Closes #123` / `Fixes #123` / `Resolves #123`）
- [x] 支持多候选时的策略：
  - 默认选第一个，并在报告里提示“多候选，已选择 X”
  - 或提供 `--github-issue-strategy=first|fail`（可选）

#### 验收标准
- 对典型文本样例可稳定提取 `123`；遇到多候选可解释。

#### 测试建议
- 单测：正则/解析函数样例覆盖（包含 `closes #123`、`close #123`、`#123`、`owner/repo#123`）。

---

### [GITAI-GH-004] 验收标准抽取：从 Issue body 提取 AC/Checklist

**Labels**: `priority:P0`, `area:core`, `area:github`, `type:feature`, `milestone:M3`  
**依赖**: `GITAI-GH-001`

#### 目标
- 从 Issue Markdown 中抽取结构化验收标准（AC），为 guard 决策与 LLM 提示提供“对题”上下文。

#### Scope（Checklist）
- [x] section 标题识别：`Acceptance Criteria` / `AC` / `验收标准` / `验收条件`（大小写不敏感）
- [x] checklist 提取：`- [ ]` / `- [x]`
- [x] 兜底：`body_excerpt`（限制长度，避免输出过大）
- [x] 输出结构：
  - `acceptance_criteria: Vec<String>`
  - `truncated: bool` + `truncated_reason`

#### 验收标准
- 至少覆盖 3 类模板：
  - 有 `## Acceptance Criteria` 且下面是列表
  - 没有 section，但有 checklist
  - 都没有 → `acceptance_criteria=[]` 且 `body_excerpt` 非空

#### 测试建议
- 单测：Markdown 样例输入输出断言（table-driven）。

---

### [GITAI-GH-005] guard 报告注入 GitHub Issue 上下文（RequirementContext）

**Labels**: `priority:P0`, `area:cli`, `area:github`, `type:feature`, `milestone:M3`  
**依赖**: `GITAI-003`（guard runner）、`GITAI-GH-003`、`GITAI-GH-004`

#### 目标
- guard 报告里包含 GitHub Issue 的标题/链接/labels/AC 摘要，并在决策解释中引用（可审计）。

#### Scope（Checklist）
- [x] guard 增加参数：
  - `--github-issue 123`（或 `--github-issue-auto`）
  - `--github-repo owner/repo`（可选）
- [x] guard 报告 schema 增加字段 `requirements`（或 `requirement_context`）
- [x] human 输出新增区块：
  - Issue 链接 + 标题
  - AC 列表（最多 N 条，更多折叠/省略）
- [x] 决策解释引用 AC（至少能做到 “本次变更目标：…；验收标准：…”）

#### 验收标准
- 给定 issue body，guard 输出能稳定显示 AC；当 GitHub 拉取失败时降级且不崩溃。

#### 测试建议
- 集成测试：mock GitHub server + guard 执行（不依赖外网）。

---

### [GITAI-GH-006] MCP Tool：`github_issue_context`（GitHub Issue）

**Labels**: `priority:P1`, `area:mcp`, `area:github`, `type:feature`, `milestone:M3`  
**依赖**: `GITAI-GH-001`、`GITAI-GH-004`

#### 目标
- 让 LLM 在对话中可主动拉取 Issue 上下文（尤其是 AC），用于“对题”提示注入。

#### Scope（Checklist）
- [x] Tool 输入：
  - `repo?: "owner/repo"`（缺省用 env: `GITHUB_REPOSITORY`）
  - `issue: 123`
  - `api_base?: string`（可选，便于测试/GHES）
- [x] Tool 输出：
  - 人类可读摘要（标题、链接、AC 数量、是否缺失）
  - 结构化 JSON（RequirementContext）
- [x] 降级：无 token/权限不足/404/限流时给出可解释错误与建议

#### 验收标准
- MCP `tools/call` 可返回完整结构化上下文；单测覆盖 200/404。

---

### [GITAI-GH-007] PR Comment 写回（幂等更新 + Markdown 模板）

**Labels**: `priority:P1`, `area:cli`, `area:github`, `type:feature`, `milestone:M3.5`  
**依赖**: `GITAI-GH-001`、`GITAI-003`（guard runner）

#### 目标
- 把 guard 结果写回 PR Comment，且可重复运行不刷屏（幂等更新）。

#### Scope（Checklist）
- [x] 获取 PR number：
  - 显式参数：`--github-pr 123`
  - Actions fallback：从 `GITHUB_EVENT_PATH` 解析
- [x] Comment marker：`<!-- gitai:guard sha=<SHA> ... -->`
- [x] 幂等更新逻辑：list comments → find marker → `PATCH` 更新 → else `POST` 创建
- [x] Markdown 模板：
  - Summary（scan/arch/decision）
  - Requirement（Issue + AC 摘要，可选）
  - Details（折叠的 JSON）
- [x] 失败降级：写回失败不影响 guard 的 exit code（默认 best-effort，可提供 `--github-comment-strict`）

#### 验收标准
- 同一 PR 重复运行多次，只保留/更新 1 条 GitAI 评论。

#### 测试建议
- 单测：对 marker 匹配与幂等更新策略（find/patch/post 分支）做 table-driven tests；可选 base_url + mock server 做 e2e。

---

### [GITAI-GH-008] GitHub 写回：Check Run（用于 required checks）

**Labels**: `priority:P2`, `area:cli`, `area:github`, `type:feature`, `milestone:M3.5`  
**依赖**: `GITAI-GH-001`、`GITAI-GH-007`

#### 目标
- 把 guard 决策写回为 GitHub Check Run（便于配置 required checks）。

#### Scope（Checklist）
- [x] guard 增加参数：
  - `--github-check`
  - `--github-check-strict`
- [x] GitHub API：
  - list check runs for ref（按 `check_name` 过滤）
  - create check run
  - update check run
- [x] 幂等策略：同一 commit sha + 同名 check run 优先更新最新一条（避免刷屏）。
- [x] 结论映射：
  - `ALLOW/WARN` → `success`
  - `BLOCK` → `failure`
- [x] 安全输出：check run 默认只写摘要与指标，不写 `suggest_fix` 的 prompt/snippets。

#### 验收标准
- 在 PR/CI 场景下，能看到名为 `GitAI Guard` 的 Check Run，且结论随策略变化（block 时失败）。

#### 测试建议
- 单测：对响应解析（status + headers + body）做 table-driven tests；对“选择更新哪个 check run”做纯逻辑测试（不依赖外网/不启监听端口）。

---

### [GITAI-GH-009] GitHub Actions 工作流示例（PR 场景：运行 guard + 写回评论/Check Run）

**Labels**: `priority:P1`, `area:docs`, `area:github`, `type:docs`, `milestone:M3.5`  
**依赖**: `GITAI-GH-007`

#### 目标
- 提供可 copy/paste 的 workflow，让用户开箱即用：
  - PR 触发
  - 运行 guard
  - 写回 PR comment
  - guard 决策触发时让 job 失败（拦截）

#### Scope（Checklist）
- [x] 新增 `docs` 说明：需要的 `permissions`
- [x] 示例 workflow：
  - `on: pull_request`
  - `permissions: contents: read, pull-requests: write, issues: write, checks: write`
  - build + run guard（可用 `cargo run -p gitai-cli -- guard --github-comment --github-check ...`）
  - 传入 PR number（从 event JSON 或 env）
- [x] 常见问题：token 权限不足、fork PR 权限限制、限流

#### 验收标准
- 文档与示例可在 GitHub.com 上跑通（至少在本仓库的 PR 场景可用）。
