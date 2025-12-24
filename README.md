# GitAI (AI-Guardian)

> 🦀 Rust 全栈架构实战：从零构建 AI 代码守护者

## 📖 项目简介

**GitAI** 是一个基于 MCP (Model Context Protocol) 协议的智能代理系统，专为 AI 编程助手（如 Claude、Cursor）设计，扮演"副驾驶与审计员"的角色。

### 核心价值

在 AI 辅助编程时代，本项目解决三大关键问题：

1. **🔒 安全风险防护**
   - 检测硬编码密钥、API Token
   - 识别 SQL 注入、XSS 等常见漏洞
   - 提供实时安全扫描反馈

2. **🏗️ 架构质量守护**
   - 构建项目级依赖关系图
   - 检测循环依赖和分层违规
   - 可视化代码变更的"爆炸半径"

3. **🎯 需求对齐验证**
   - 追溯代码变更到业务需求
   - 集成 DevOps 平台（Jira/Azure DevOps）
   - 确保 AI 生成代码符合产品目标

## 🎓 双重定位

### 1. 生产级工具

- MCP 协议集成，无缝接入 AI 工作流
- 高性能 Rust 实现（内存 < 500MB，响应 < 500ms）
- 实时 Web Dashboard 可视化

### 2. 教学载体

完整的 **"Rust 全栈架构师实战课程"**，涵盖：

- Clean Architecture 分层设计
- 异步编程与并发（Tokio）
- 图算法与依赖分析（Petgraph）
- Web 开发（Axum + WebSocket）
- 前端可视化（内嵌 Dashboard（HTML/JS）+ SSE；Vue 3 + Vite 可选扩展）

## 🏗️ 架构设计

### Monorepo 结构

```
gitai-monorepo/
├── Cargo.toml              # Workspace 根配置
├── gitai-core/             # 领域模型与核心算法（无 I/O）
├── gitai-github/           # GitHub API 集成（Issue/PR 读写封装）
├── gitai-mcp/              # MCP 协议层与 Tool 定义
├── gitai-scanner/          # 安全扫描引擎（Opengrep 集成）
├── gitai-web/              # Axum Web 服务器 + WebSocket
├── gitai-cli/              # CLI 入口（main.rs）
└── gitai-devtools/         # Mock DevOps API 工具
```

### 技术栈

- **语言**: Rust 2024 Edition
- **异步运行时**: Tokio 1.x
- **Web 框架**: Axum 0.8.x
- **代码解析**: Tree-sitter (AST 默认)
- **图计算**: Petgraph
- **前端**: 内嵌 HTML/JS Dashboard（SSE）；可扩展 Vue 3 + TypeScript + Vite

## 🚀 快速开始

### 前置要求

- Rust 1.90+ (2024 Edition)
- Node.js 18+ (可选：独立前端开发)
- Git 2.30+
- Python 3.8+ (用于环境初始化脚本)

### 安装步骤

```bash
# 1. 克隆仓库
git clone https://github.com/yourusername/gitai.git
cd gitai

# 2. 初始化环境（安装 opengrep，配置 rules 和 queries）
# 这将自动配置 ~/.cache/gitai/ 下的扫描规则和 Tree-sitter 查询（也支持用 $GITAI_QUERIES_DIR 覆盖 queries 目录）
# v3 Rust 语义图谱会读取 `queries/rust/symbols.scm` 与 `queries/rust/calls.scm`（优先查找项目根目录下 `.gitai/queries/`）
python3 scripts/setup_env.py
# 推荐方式：
# cargo run -p gitai-cli -- setup

# 3. 构建项目
cargo build --release

# 4. 运行测试
cargo test

# 启动 MCP 服务器（stdio）
cargo run -p gitai-cli -- mcp
# 如无需自动采集 git 变更供架构分析，可关闭：
# cargo run -p gitai-cli -- mcp --include-git-changes=false
# Cherry/Cursor MCP 配置示例（使用已编译二进制）：
# {
#   "mcpServers": {
#     "gitai": {
#       "command": "/path/to/repo/target/debug/gitai-cli",
#       "args": ["mcp", "--include-git-changes"],
#       "env": {
#         "cwd": "/path/to/repo",
#         "OPENGREP_BIN": "/path/to/opengrep",
#         "SEMGREP_RULES_PATH": "/path/to/semgrep-rules",
#         "SCAN_WEBHOOK_URL": "http://127.0.0.1:8080/scan/ingest",
#         "SCAN_INGEST_TOKEN": "your_token_if_needed"
#       }
#     }
#   }
# }
# 仅处理一条消息（便于调试/测试）
cargo run -p gitai-cli -- mcp --once
# MCP Resources/Prompts（供外部 LLM 客户端拉取文档与模板）
# 详见：docs/使用_MCP资源与提示词.md

# 启动 Web 服务
cargo run -p gitai-cli -- web --addr 0.0.0.0:8080

# 运行 Guard（扫描→结构→（可选）GitHub Issue→修复提示→决策）
# 默认从 `git status` 自动发现变更文件；输出 human + JSON；默认 fail-on=high
cargo run -p gitai-cli -- guard
# 需求对齐：支持 123 / #123 / owner/repo#123（repo 也可用 env: GITHUB_REPOSITORY）
# export GITHUB_TOKEN=...
cargo run -p gitai-cli -- guard --github-issue "#123"
# 写回 PR Comment（幂等更新；默认 best-effort，失败不影响 exit code；可加 --github-comment-strict）
# export GITHUB_TOKEN=...
cargo run -p gitai-cli -- guard --github-pr 123 --github-comment --github-issue "#123"
# 写回 Check Run（用于 required checks；默认 best-effort；可加 --github-check-strict）
# export GITHUB_TOKEN=...
cargo run -p gitai-cli -- guard --github-check --github-issue "#123"
# GitHub Actions（PR 自动评论 + Check Run + exit code 拦截）示例：.github/workflows/gitai_guard.yml

# 误报管理（.gitaiignore）
# 在仓库根目录放置 `.gitaiignore`（或设置 GITAI_ROOT），支持按规则 id / 路径前缀 / 严重度忽略：
# 详见：docs/使用_.gitaiignore误报管理.md

# 启用真实扫描（需本地安装 opengrep/semgrep，并拉取 semgrep-rules）
# export OPENGREP_BIN=/path/to/opengrep   # 支持 ~/$HOME，但部分启动器/JSON 配置不会自动展开，建议用绝对路径
# export SEMGREP_RULES_PATH=/path/to/semgrep-rules   # 可缺省，默认读取 ~/.cache/gitai/semgrep-rules（也会探测 ~/.cache/semgrep-rules）
# 示例：git clone https://github.com/semgrep/semgrep-rules ~/.cache/gitai/semgrep-rules
# 推荐使用 scripts/setup_env.py 自动完成上述配置。
# 远程兜底扫描（可选，opengrep 不可用/超时时）：
# 1) 启动 mock 远程 SAST（一个终端）：
#    cargo run -p gitai-devtools -- serve-sast --addr 127.0.0.1:9090 --token secret
# 2) 配置 GitAI 使用远程兜底：
#    export GITAI_REMOTE_SAST_URL=http://127.0.0.1:9090/sast/scan
#    export GITAI_REMOTE_SAST_TOKEN=secret
#    # guard 可选：--remote-sast=auto|always|off
# Web API：
# - Scan：`/scan/submit`（POST 提交 code/path），`/scan/results?offset=&limit=`（如配置 `SCAN_INGEST_TOKEN` 则需 `auth=<token>`），`/scan/runs`（扫描 Run 列表），`/scan/history?scan_id=`（按 Run 查看历史），`/scan/suggest_fix`（POST 生成 LLM 修复提示），SSE `/scan/events`，Dashboard `/scan/dashboard`（View: Latest/History）
# - Guard：`/guard/ingest`（POST GuardReport JSON），`/guard/results?offset=&limit=`（如配置 `GUARD_INGEST_TOKEN` 则需 `auth=<token>`），SSE `/guard/events`，Dashboard `/guard/dashboard`
# - Arch：`/arch/graph` + `/arch/dashboard`（本地 SVG 预览 + Mermaid 源码），SSE `/arch/events`
# Guard→Web 使用说明：docs/使用_Web接收Guard报告.md
# 如果希望 MCP 扫描结果自动写入 Web 存储，可设置：
# export SCAN_WEBHOOK_URL=http://127.0.0.1:8080/scan/ingest
# 如果希望 `gitai-cli guard` 把报告自动写入 Web 存储，可设置：
# export GUARD_WEBHOOK_URL=http://127.0.0.1:8080/guard/ingest
# 如需持久化扫描结果到文件（JSON Lines），可设置：
# export SCAN_STORE_PATH=/tmp/scan_results.jsonl
# 如需持久化 Guard 报告到文件（JSON Lines），可设置：
# export GUARD_STORE_PATH=/tmp/guard_reports.jsonl
# 如需持久化架构分析结果（JSON Lines），可设置：
# export ARCH_STORE_PATH=/tmp/arch_graph.jsonl
# 如需保护架构接口（/arch/graph, /arch/events），可设置：
# export ARCH_TOKEN=your_token
# 如需让 MCP 自动推送架构图到 Web（`/arch/graph`），可设置：
# export ARCH_WEBHOOK_URL=http://127.0.0.1:8080/arch/graph
# export ARCH_WEBHOOK_AUTH=your_token_if_needed  # 可选，作为 body.auth
# 如需保护 ingest 接口，开启 token（请求头需携带 Authorization: Bearer <token> 或 x-scan-token）：
# export SCAN_INGEST_TOKEN=your_token  # MCP 端同样需设置该变量以通过校验
# 如需保护 Guard ingest 接口，开启 token（请求头需携带 Authorization: Bearer <token> 或 x-guard-token）：
# export GUARD_INGEST_TOKEN=your_token
# 如需限制并发/速率（可选，0 或缺省为不限）：
# export SCAN_CONCURRENCY_LIMIT=8
# export ARCH_CONCURRENCY_LIMIT=4
# export SCAN_RATE_LIMIT_PER_SEC=20
# export ARCH_RATE_LIMIT_PER_SEC=10
# 如需设置请求超时（毫秒，可选，0 或缺省为不限）：
# export SCAN_TIMEOUT_MS=10000
# export SCAN_TIMEOUT_MS=10000
# export ARCH_TIMEOUT_MS=10000
# 如需启用 AI 自动修复（Web 端点击修复时调用 LLM）：
# export GITAI_LLM_KEY=sk-...
# export GITAI_LLM_BASE=https://api.openai.com/v1  # 可选，默认 OpenAI
# export GITAI_LLM_MODEL=gpt-3.5-turbo             # 可选，默认 gpt-3.5-turbo

### 运行 SOP（MCP → Web → 查看结果）

> 目标：让外部 MCP 客户端调用 tools 后，结果自动写入 Web，并在 Dashboard 中查看。

1) **启动 Web（一个终端）**
```bash
export SCAN_STORE_PATH=/tmp/scan_results.jsonl
export ARCH_STORE_PATH=/tmp/arch_graph.jsonl
export GUARD_STORE_PATH=/tmp/guard_reports.jsonl

# 可选：保护 ingest/results（示例使用同一个 token）
export SCAN_INGEST_TOKEN=secret
export GUARD_INGEST_TOKEN=secret
export ARCH_TOKEN=secret

cargo run -p gitai-cli -- web --addr 127.0.0.1:8080
```

2) **启动 MCP（Cursor/Claude Code/Codex 等 MCP 客户端配置）**
- 将 MCP server 指向 `gitai-cli mcp`
- 建议同时设置 webhook，把 MCP 执行结果推送到 Web：
  - `SCAN_WEBHOOK_URL=http://127.0.0.1:8080/scan/ingest`（可选 `SCAN_INGEST_TOKEN=secret`）
  - `ARCH_WEBHOOK_URL=http://127.0.0.1:8080/arch/graph`（可选 `ARCH_WEBHOOK_AUTH=secret`，对应 Web 的 `ARCH_TOKEN`）
  - （可选）`GITAI_ROOT=/path/to/your/repo`（用于 `.gitaiignore` 与资源读取）

3) **查看 MCP 执行结果（Web / MCP 客户端）**
- MCP 客户端：tool 调用返回的 Text/JSON 就是结果（可直接复制 JSON）。
- Web Dashboard：
- `http://127.0.0.1:8080/scan/dashboard`（可切换 View: Latest/History；若设置了 `SCAN_INGEST_TOKEN`，可用 `?auth=secret` 或在页面输入 token）
  - `http://127.0.0.1:8080/arch/dashboard`（若设置了 `ARCH_TOKEN`，可用 `?auth=secret` 或在页面输入 token 后 Connect）
  - `http://127.0.0.1:8080/guard/dashboard`（需要 `gitai-cli guard` 推送；若设置了 `GUARD_INGEST_TOKEN`，Reload 时需 `?auth=secret`）

4) **（可选）Guard 报告也写入 Web**
```bash
export GUARD_WEBHOOK_URL=http://127.0.0.1:8080/guard/ingest
export GUARD_INGEST_TOKEN=secret
cargo run -p gitai-cli -- guard
```

### AI 工作流示例（快速体验）

> 需先启动 Web：`cargo run -p gitai-cli -- web --addr 127.0.0.1:8080`，本地已安装 `curl`、`jq`。

```bash
# 生成变更列表 + architecture_summary 请求样例，提交一次漏洞扫描并拉取结果
bash scripts/demo_workflow.sh
# 查看仪表盘
open http://127.0.0.1:8080/scan/dashboard
open http://127.0.0.1:8080/arch/dashboard
```

脚本会：
- 收集 `git status` 中的变更文件（缺省示例 `src/lib.rs`）。
- 生成 `/tmp/arch_req.json` 作为 `architecture_summary` MCP 调用示例（自动解析、可选 git 变更）。
- 通过 `/scan/submit` 触发一次扫描（若未配置 `OPENGREP_BIN` 会落回 mock）。
- 读取 `/scan/results` 展示最新结果（若配置 `SCAN_INGEST_TOKEN` 会附带 `auth` 查询参数）。

### 架构分析限流示例（避免超大仓库上下文）
```json
{
  "name": "architecture_summary",
  "arguments": {
    "target": "app/main.py",
    "auto": true,
    "root": "/path/to/huge/repo",
    "auto_limit": 300,          // 超过 300 个源码文件即截断，返回 auto_summary 而非全量 auto_files
    "auto_max_file_bytes": 524288,
    "auto_max_total_bytes": 16777216,
    "auto_max_parse_ms": 5000,
    "include_git_changes": false // 可关闭 git 变更收集
  }
}
```

### 集成冒烟脚本
- `examples/integration_smoke.sh`：启动 web（8081）、通过 MCP webhook 写入架构图、提交一次扫描并读取结果，便于本地验证端到端链路（需 cargo、curl、jq）。
- `examples/demo_full.py`：Python 一键演示（启动 Web + MCP，调用 tools 并写入 Web，运行 guard 并展示 dashboard）。

## 🛠️ MCP 工具集

GitAI 提供以下 MCP Tools：

| 工具名称               | 功能描述 | 输出 |
| ---------------------- | -------- | ---- |
| `echo`                 | 回显 `message`（调试/连通性测试） | Text |
| `scan_opengrep`        | 扫描代码片段（优先 opengrep/semgrep-rules，失败回退 mock 关键词；`scan_file=true` 且 `code` 为空时读取 `path` 文件/目录） | Text + JSON |
| `architecture_summary` | 依赖影响摘要（支持 `edges/files` 输入，或 `auto=true` 自动扫描；可选 `granularity=file|symbol`，symbol 当前仅 Rust） | Text + JSON |
| `architecture_graph`   | 依赖图构建（支持 `edges/files` 输入，或 `auto=true` 自动扫描；可选 `granularity=file|symbol`，symbol 当前仅 Rust） | Text + JSON |
| `github_issue_context` | 拉取 GitHub Issue 并抽取验收标准（AC/checklist），用于需求对齐 | Text + JSON |
| `validate_jsonl`       | 校验 JSONL 文件（`scan`/`arch`/`guard`/`symbol_graph`/`any`） | Text + JSON |
| `suggest_fix`          | 基于扫描结果/可选代码片段/依赖上下文，生成 LLM 修复提示 | Text + JSON |

## 📚 开发路线图（进度）

- [x] **Sprint 1**: 基础架构与 MCP 协议（Echo/Mock/Opengrep、CLI/Web 启动）
- [x] **Sprint 2**: 依赖图与架构分析（ImpactAnalyzer、architecture_summary 自动解析多语言 + git 变更开关）
- [x] **Sprint 3**: 安全扫描增强（semgrep-rules 接入、ingest 鉴权、持久化存储/过滤）
- [x] **Sprint 4**: Web 可视化（Dashboard 历史+实时、过滤、详情、SSE）
- [x] **Sprint 5**: 文档同步（贡献指南、课程对照、规范补充）

## 🎯 质量标准

### 性能指标

- MCP 简单查询响应时间: < 50ms
- 复杂分析响应时间: < 500ms
- 内存占用: < 500MB (中型项目 50K 行代码)
- 并发支持: 5+ 同时 Tool Call 请求

### 代码质量

- ✅ `cargo clippy -- -D warnings` 零警告
- ✅ 单元测试覆盖率 > 80%
- ✅ 所有公共 API 完整 Rustdoc 文档

## 📖 文档

- [项目架构与工程规范](./docs/GitAI项目架构与工程规范.md)
- [课程设计规范](./docs/GitAI课程设计规范.md)
- [项目详细说明](./docs/GitAI项目说明.md)
- [评审报告：现状与差距分析](./docs/评审报告_GitAI现状与差距分析.md)
- [开发规划：路线图与任务拆解](./docs/开发规划_GitAI路线图与任务拆解.md)
- [设计：GitHub 接口对接](./docs/设计_GitHub接口对接.md)
- [课程路线图：模块化渐进建设](./docs/课程路线图_模块化渐进建设.md)
- [任务拆解：GitHub 集成 Issue 草案](./docs/任务拆解_GitHub集成_Issue草案.md)
- API 文档: `cargo doc --open`

## 🤝 贡献指南

欢迎贡献！请查看贡献指南：[AGENTS.md](./AGENTS.md)

## 📄 许可证

MIT License - 详见 [LICENSE](./LICENSE)

## 🙏 致谢

- [MCP Protocol](https://github.com/anthropics/mcp) - Model Context Protocol
- [Tree-sitter](https://tree-sitter.github.io/) - 增量解析库
- [Axum](https://github.com/tokio-rs/axum) - Rust Web 框架

---

**📧 联系方式**: [GitHub Issues](https://github.com/nehcuh/gitai/issues)

**⭐ 如果这个项目对你有帮助，欢迎 Star！**
