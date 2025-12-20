# GitAI GitHub 接口对接设计（优先主线）

> 创建时间：2025-12-18  
> 目的：把“需求对齐 + 守护结果写回”优先落到 GitHub（Issues/PR/Checks/Actions）  
> 对应规划：`docs/开发规划_GitAI路线图与任务拆解.md`

## 0. 约束确认（已确认输入）

- 目标平台：GitHub.com
- 写回优先级：先 PR Comment；同时支持可选 Check Run（用于 required checks）
- 需求来源：以 Issue 为主（guard/LLM 需要能拿到 Issue 的验收标准/目标描述）
- 需求编号约定：通常为 `#123`

## 1. 背景与目标

### 背景

GitAI 的“需求对齐”与“守护闭环”要在开发者日常工作流里生效。对多数团队而言，GitHub 是最直接的需求与交付载体（Issue/PR/CI）。

### 本阶段目标（优先级从高到低）

1. **Read（只读）**：拉取 Issue/PR 内容，抽取验收标准/目标描述，注入到 guard 报告与 MCP 工具输出中。
2. **Write（写回）**：把扫描/影响/决策写回 PR Comment（优先）与可选 Check Run，形成反馈闭环。
3. **CI（自动化）**：在 GitHub Actions 中运行 guard，把 guard 的 exit code 作为 job 成败，从而实现“拦截”。

### 非目标（先不做）

- GitHub Projects/Discussions 等扩展域。
- 完整的需求管理/工作项双向同步（先单向读、再必要时写）。
- GraphQL 优化（先用 REST，等稳定后再切换）。
- Check Run 的“行级 annotations / actions buttons / richer UI”等产品化（后续里程碑再补）。

## 2. 使用场景（User Stories）

### S1：本地开发者运行 guard（Read-only）

- 开发者在本地运行 `gitai-cli guard`（可选 `--github-issue "#123"` 或 `--github-issue-auto`）。
- guard 自动从 git remote 推断 `owner/repo`；启用 `--github-issue-auto` 时，从 PR body/commit message/branch name 提取 `#123`（多候选可用 `--github-issue-strategy first|fail` 控制）。
- guard 拉取 Issue 内容，抽取验收标准（AC），把 AC 摘要加入报告。

### S2：PR 场景写回（Comment）

- CI 或开发者运行 `gitai-cli guard --github-pr 123 --github-comment --github-check`。
- guard 生成报告后，向 PR 发送/更新一条带标记的评论，包含摘要与关键链接。

### S3：PR 场景拦截（CI exit code）

- 在 GitHub Actions 中运行 guard。
- 当策略触发（例如发现 High/Critical），guard 返回非 0 exit code，从而让 workflow 失败并阻断合并。
- 示例 workflow：`.github/workflows/gitai_guard.yml`。

## 3. 配置与鉴权

### 环境变量（建议）

- `GITHUB_TOKEN`：GitHub API Token（优先）；本地可用 PAT，Actions 可用默认 token。
- `GITHUB_API_BASE`：可选，默认 `https://api.github.com`；当前目标 GitHub.com 可不配置（保留用于未来扩展）。
- `GITHUB_REPOSITORY`：可选，形如 `owner/repo`（Actions 默认提供）。
- `GITHUB_SHA`：可选（Actions 默认提供）。
- `GITAI_GITHUB_USER_AGENT`：可选，默认 `gitai/<version>`。

### Token scopes（建议文档化）

Read-only：
- 公共仓库：`public_repo`（或无需，取决于 endpoint 与访问方式）
- 私有仓库：`repo`（最简单）

Write-back（PR comment / checks）：
- PR comment：`repo`（包含 issues/PR 写入能力）
- Check Run：需要 `checks:write`（Actions token 通过 `permissions` 配置）

### GitHub Actions permissions（示例）

- `contents: read`
- `pull-requests: write`（评论）
- `issues: write`（PR comment 走 issues comments endpoint）
- `checks: write`（Check Run 写回）

## 4. 接口设计（REST API）

> 说明：所有请求必须带 `User-Agent`；建议带 `Accept: application/vnd.github+json` 与 `X-GitHub-Api-Version`。

### 4.1 Repo/PR/Issue 获取（Read）

- 获取 Issue（含 PR 的“issue 视图”）
  - `GET /repos/{owner}/{repo}/issues/{issue_number}`
- 获取 PR（PR 专属字段）
  - `GET /repos/{owner}/{repo}/pulls/{pull_number}`
- 获取 PR 修改文件（CI 场景可替代本地 git diff）
  - `GET /repos/{owner}/{repo}/pulls/{pull_number}/files`

### 4.2 写回（Write）

- PR comment（通过 issues comments endpoint）
  - `POST /repos/{owner}/{repo}/issues/{issue_number}/comments`
  - 幂等策略：评论内容包含 marker（见 6.3），重复运行时先 list comments 再 `PATCH` 更新。
- 更新 issue comment（用于幂等更新）
  - `PATCH /repos/{owner}/{repo}/issues/comments/{comment_id}`
- 获取 issue comments（用于幂等查找）
  - `GET /repos/{owner}/{repo}/issues/{issue_number}/comments?per_page=100&page=1`
- Check Run（用于 required checks）
  - `GET /repos/{owner}/{repo}/commits/{ref}/check-runs?check_name=<NAME>`
  - `POST /repos/{owner}/{repo}/check-runs`
  - `PATCH /repos/{owner}/{repo}/check-runs/{check_run_id}`

## 5. 领域模型（内部数据结构建议）

> 目标：让 GitHub 只是一个 Provider，可替换（未来可接 Jira/Azure DevOps）。

### 5.1 输入引用（Refs）

- `RepoRef { owner: String, repo: String }`
- `IssueRef { number: u64 }`
- `PullRequestRef { number: u64 }`

### 5.2 需求上下文（RequirementContext）

建议最小字段：

- `source`: `"github"`
- `repo`: `owner/repo`
- `kind`: `"issue" | "pull_request"`
- `number`: `u64`
- `title`: `String`
- `url`: `String`
- `labels`: `Vec<String>`
- `assignees`: `Vec<String>`
- `body_excerpt`: `String`（限制长度，避免输出过大）
- `acceptance_criteria`: `Vec<String>`（从 body 抽取）
- `truncated`: `bool` + `truncated_reason`

### 5.3 验收标准抽取（AC Extraction）

规则建议按“稳定优先”：

1. 优先提取标题为以下任一的 section：
   - `Acceptance Criteria` / `AC` / `验收标准` / `验收条件`
2. 若没有明确 section，则提取 Markdown checklist：
   - `- [ ] ...` / `- [x] ...`
3. 若仍不足，则生成 `body_excerpt` 并标记 `acceptance_criteria=[]`，由上层提示“缺少 AC”。

## 6. 与 GitAI 现有模块的集成点

### 6.1 guard runner（首要集成点）

- 输入：
  - 本地：git diff / git status changed_files
  - CI：PR files API（可选）
- 处理：
  - 拉取 Issue/PR → 抽取 AC → 注入报告 → 决策（allow/warn/block）
- 输出：
  - 本地：stdout human/json + JSONL
  - 可选：写回 PR comment / check run

### 6.2 MCP Tool（次要但很有价值）

最小可行做法：
- 新增 `github_issue_context` Tool（GitHub Provider），让 LLM 在需要时可主动拉取需求上下文。

更贴 PRD 做法：
- 增加 MCP `prompts/*`：提供“需求对齐提示词模板”，并允许把 `RequirementContext` 作为参数渲染。

### 6.3 PR Comment 规范（幂等、可读、可审计）

#### Marker（用于幂等更新）

建议固定 marker（便于检索与更新）：

- `<!-- gitai:guard sha=<SHA> repo=<owner/repo> pr=<PR#> issue=#<ISSUE#> -->`

#### 更新算法（建议）

1. 根据 `owner/repo` 与 `pr_number` 拉取 issue comments（最多 100 条，必要时翻页）。
2. 在评论中查找包含 `<!-- gitai:guard` 的 comment（优先匹配同 sha；否则匹配最新一条）。
3. 若找到：`PATCH` 更新该 comment（保持一个“单点真相”，避免刷屏）。
4. 若找不到：`POST` 新建 comment。

#### Comment 内容模板（建议）

- 标题行：`## GitAI Guard Report`
- 摘要块：扫描统计（按严重度）、架构影响摘要、最终决策（allow/warn/block）
- 需求对齐块：Issue 链接 + 提取到的 AC（最多 N 条，更多折叠）
- 详情折叠：原始 JSON（或链接到 artifact/JSONL）

> 安全建议：默认不在评论中贴完整代码片段；最多贴文件路径与行号；避免泄露敏感信息。

## 7. 错误处理与降级策略

### 7.1 常见错误

- `401/403`：token 无效/权限不足 → 输出清晰提示（不泄露 token）
- `404`：issue/pr 不存在或 repo 解析错误 → 降级为“无需求上下文”
- `403/429 rate limit`：达到限流 → 降级为“无需求上下文/无法写回”，并提示 retry/等待

### 7.2 降级原则

- 需求对齐失败不应导致 guard 崩溃（除非启用 `--require-requirements` 之类的强制模式）。
- 写回失败不应影响 guard 的核心决策（写回是副作用，默认 best-effort）。
- 如需在 CI 中强制写回成功，可启用 `--github-comment-strict` / `--github-check-strict`。

## 8. 测试策略（不依赖外网）

为了避免测试依赖真实 GitHub：

- GitHub Client 支持注入 `base_url`；优先用纯单测覆盖响应解析（status + headers + body），必要时再用本地 mock server 做端到端。
- 覆盖：
  - issue/pr 解析
  - AC 抽取
  - 401/403/404/限流降级
  - comment 幂等（marker 匹配）
  - check run 幂等（按 sha+check_name 查找并更新）

## 9. 任务映射（对应 Roadmap IDs）

- GitHub Client：`GITAI-GH-001`
- Repo 解析：`GITAI-GH-002`
- 引用解析：`GITAI-GH-003`
- AC 抽取：`GITAI-GH-004`
- guard 注入：`GITAI-GH-005`
- MCP tool/prompts：`GITAI-GH-006`
- PR comment：`GITAI-GH-007`
- Check Run：`GITAI-GH-008`
- Actions 文档与示例：`GITAI-GH-009`
