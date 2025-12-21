# 第12课：需求对齐与 GitHub 集成 (M3)

## 背景
代码变更必须服务于需求。在 GitAI 中，我们将“需求”定义为 GitHub Issue 中的验收标准（Acceptance Criteria, AC）。
本课介绍如何使用 GitAI 的 M3 能力，将 GitHub Issue 自动对齐到 Guard 流程中，确保“不仅代码写对了（Scan），而且写准了（Requirement）”。

## 核心功能

### 1. 自动识别需求
`gitai-cli guard` 会尝试从以下来源推断关联的 Issue：
- **Git Branch**: `feat/issue-123-login` -> `#123`
- **Commit Message**: `feat: login (fixes #123)` -> `#123`
- **GitHub PR Body**: `Closes #123` (仅在 GitHub Actions 环境或提供 `--github-pr` 时)

### 2. 获取验收标准 (AC)
一旦识别到 Issue ID，GitAI 会调用 GitHub API 获取正文，并提取 AC：
- 识别 `## Acceptance Criteria` 或 `## 验收标准` 段落。
- 识别 `- [ ]` 形式的任务列表。

### 3. 注入 Guard 报告
扫描报告将包含：
- **GitHub Issue**: 标题、链接、AC 摘要。
- **Decision**: 如果有未完成的 AC（需结合人工确认，目前主要作为上下文展示），会体现在报告中。

### 4. 写回 GitHub (Feedback Loop)
支持将 Guard 结果写回：
- **PR Comment**: 摘要扫描结果和架构影响。
- **Check Run**: 在 CI Pipeline 中作为 Checks 显示 pass/fail。

## 使用指南

### 本地运行 (需 GitHub Token)
```bash
export GITHUB_TOKEN=ghp_...
# 显式指定 repo 和 issue
gitai-cli guard --github-repo owner/repo --github-issue 123

# 或自动推断（需在 git 仓库内）
gitai-cli guard --github-issue-auto
```

### MCP 工具集成
Agent 可以直接调用 `github_issue_context` 工具：
```json
{
  "name": "github_issue_context",
  "args": {
    "issue": 123,
    "repo": "owner/repo"
  }
}
```
返回：包含 AC 列表的结构化 JSON。

### GitHub Actions 集成
在 `.github/workflows/guard.yml` 中：
```yaml
steps:
  - uses: actions/checkout@v3
  - name: Run GitAI Guard
    run: |
      # 假设已下载 gitai-cli
      ./gitai-cli guard \
        --github-issue-auto \
        --github-comment \
        --fail-on high
    env:
      GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
```

## 实现原理
- **Crate**: `gitai-github` 封装了 API 调用和 AC 提取逻辑。
- **Heuristic**: `extract_acceptance_criteria` 使用正则和 Markdown 解析来提取关键信息。
- **Writeback**: 实现了幂等的 Comment 更新（寻找已有 Comment 并编辑）和 Check Run 创建。

## 课后练习
1. 尝试修改一个 Issue 的 body，添加 `## Acceptance Criteria` 和 `- [ ] item 1`，然后运行 `guard` 查看报告变化。
2. 研究 `gitai-github/src/lib.rs` 中的 `extract_acceptance_criteria`，尝试为其添加对“编号列表”支持的单元测试。
