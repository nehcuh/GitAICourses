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
- 前端可视化（Vue 3 + TypeScript）

## 🏗️ 架构设计

### Monorepo 结构

```
gitai-monorepo/
├── Cargo.toml              # Workspace 根配置
├── gitai-core/             # 领域模型与核心算法（无 I/O）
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
- **代码解析**: Tree-sitter
- **图计算**: Petgraph
- **前端**: Vue 3 + TypeScript + Vite

## 🚀 快速开始

### 前置要求

- Rust 1.90+ (2024 Edition)
- Node.js 18+ (前端开发)
- Git 2.30+

### 安装步骤

```bash
# 克隆仓库
git clone https://github.com/yourusername/gitai.git
cd gitai

# 构建项目
cargo build --release

# 运行测试
cargo test

# 启动 MCP 服务器（stdio）
cargo run -p gitai-cli -- mcp
# 如无需自动采集 git 变更供架构分析，可关闭：
# cargo run -p gitai-cli -- mcp --include-git-changes=false
# Cherry/Cursor MCP 配置示例（使用已编译二进制）：
# {
#   "mcpServers": {
#     "gitai": {
#       "command": "/Users/huchen/Projects/Exercise/GitAICourses/target/debug/gitai-cli",
#       "args": ["mcp", "--include-git-changes"],
#       "env": {
#         "cwd": "/Users/huchen/Projects/Exercise/GitAICourses",
#         "OPENGREP_BIN": "/Users/huchen/.cargo/bin/opengrep",
#         "SEMGREP_RULES_PATH": "/Users/huchen/.cache/semgrep-rules",
#         "SCAN_WEBHOOK_URL": "http://127.0.0.1:8080/scan/ingest",
#         "SCAN_INGEST_TOKEN": "your_token_if_needed"
#       }
#     }
#   }
# }
# 仅处理一条消息（便于调试/测试）
cargo run -p gitai-cli -- mcp --once

# 启动 Web 服务（当前提供 /health）
cargo run -p gitai-cli -- web --addr 0.0.0.0:8080

# 启用真实扫描（需本地安装 opengrep/semgrep，并拉取 semgrep-rules）
# export OPENGREP_BIN=/path/to/opengrep
# export SEMGREP_RULES_PATH=/path/to/semgrep-rules   # 可缺省，默认读取 ~/.cache/semgrep-rules
# 示例：git clone https://github.com/semgrep/semgrep-rules ~/.cache/semgrep-rules
# Web API：`/scan/submit`（POST 提交 code/path），`/scan/results?offset=&limit=`（支持持久化 JSONL 读取与过滤；如配置 `SCAN_INGEST_TOKEN` 则需 `auth=<token>`），SSE `/scan/events`，Dashboard `/scan/dashboard`（历史+实时、过滤、详情），架构可视化 `/arch/graph` + `/arch/dashboard`（本地 mermaid 渲染）
# 如果希望 MCP 扫描结果自动写入 Web 存储，可设置：
# export SCAN_WEBHOOK_URL=http://127.0.0.1:8080/scan/ingest
# 如需持久化扫描结果到文件（JSON Lines），可设置：
# export SCAN_STORE_PATH=/tmp/scan_results.jsonl
# 如需保护 ingest 接口，开启 token（请求头需携带 Authorization: Bearer <token> 或 x-scan-token）：
# export SCAN_INGEST_TOKEN=your_token  # MCP 端同样需设置该变量以通过校验
```

## 🛠️ MCP 工具集

GitAI 提供以下 MCP Tools：

| 工具名称                      | 功能描述               | 响应时间 |
| ----------------------------- | ---------------------- | -------- |
| `scan_current_change`         | 扫描代码片段的安全漏洞 | < 50ms   |
| `analyze_project_impact`      | 分析文件变更的影响范围 | < 500ms  |
| `check_requirement_alignment` | 验证代码与需求的对齐性 | < 200ms  |
| `get_architecture_summary`    | 获取项目架构依赖摘要（auto 扫描 Rust/JS/TS/Python/Java，git 变更可控 `--include-git-changes`） | < 100ms  |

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
