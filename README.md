# GitAI: 工业级 Rust + AI 编程实践项目

<div align="center">

**一个工业级的安全扫描平台，展示 Rust 生态与 AI 集成的最佳实践**

[![Rust](https://img.shields.io/badge/Rust-1.75+-orange.svg)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Build](https://img.shields.io/badge/Build-Passing-green.svg)](https://github.com/gitai/gitai/actions/workflows/ci.yml)
[![Docs](https://img.shields.io/badge/Docs-Latest-informational.svg)](https://gitai.gitai.dev)

[简介](#-项目简介) • [核心功能](#-核心功能) • [技术栈](#-技术栈) • [快速开始](#-快速开始) • [文档](#-文档) • [学习路径](#-学习路径) • [贡献](#-贡献)

</div>

## 📋 目录

- [项目简介](#-项目简介)
  - [设计目标](#-设计目标)
  - [适用场景](#-适用场景)
- [核心功能](#-核心功能)
- [技术栈](#-技术栈)
- [系统架构](#-系统架构)
- [快速开始](#-快速开始)
  - [环境要求](#-环境要求)
  - [安装](#-安装)
  - [配置](#-配置)
  - [运行](#-运行)
- [使用指南](#-使用指南)
  - [CLI 使用](#-cli-使用)
  - [MCP 使用](#-mcp-使用)
  - [Web 使用](#-web-使用)
- [开发指南](#-开发指南)
- [文档](#-文档)
- [学习路径](#-学习路径)
- [最佳实践](#-最佳实践)
- [故障排查](#-故障排查)
- [贡献指南](#-贡献)
- [许可证](#-许可证)

---

## 🎯 项目简介

GitAI 是一个**工业级的安全扫描平台**，展示了如何使用 **Rust** 构建**AI 原生应用**。项目采用**模块化架构**，实现了**扫描引擎**、**MCP 服务器**、**Web UI** 和 **CLI 工具**等多个组件。

### 设计目标

- **工业级代码质量**：遵循 Rust 最佳实践，使用 clippy、rustfmt 等工具
- **生产级架构**：模块化设计、错误处理、日志记录、测试覆盖
- **AI 原生集成**：通过 MCP 协议集成 AI 能力，提供智能建议
- **跨平台支持**：支持 Linux、macOS、Windows
- **可扩展性**：插件化的扫描引擎，支持自定义规则

### 适用场景

- 📚 **学习 Rust 编程**：从基础到高级的 Rust 实践示例
- 🤖 **学习 AI 集成**：了解如何构建 AI 原生应用（无需 Python）
- 🏗️ **学习系统架构**：了解工业级项目的架构设计
- 🔍 **学习安全扫描**：了解静态分析和 SAST 工具的实现
- 🚀 **学习云原生开发**：了解 Web、CLI、微服务的实现
- 📊 **学习性能优化**：了解并发、缓存、异步编程等

---

## ✨ 核心功能

### 🔍 安全扫描

- **多引擎扫描**：整合了 Opengrep、Tree-sitter（Native）、关键词（Mock）等多个扫描引擎
- **智能回退**：当主要引擎不可用时，自动回退到备用引擎
- **规则过滤**：支持 `.gitaiignore` 文件过滤误报和不需要的扫描
- **增量扫描**：基于 git 变更发现，只扫描修改的文件

### 🤖 AI 集成

- **MCP 协议**：完全支持 Model Context Protocol（MCP），与 AI 模型深度集成
- **智能建议**：`suggest_fix` 工具使用 AI 生成修复建议
- **架构分析**：`architecture` 工具分析代码架构和依赖关系
- **需求对齐**：`fetch_pr_requirements` 工具获取 PR 需求

### 🌐 Web Dashboard

- **实时监控**：SSE（Server-Sent Events）实时推送扫描结果
- **交互式 UI**：支持筛选、排序、搜索、对比等功能
- **可视化展示**：Arch 页面使用 Mermaid 展示架构图
- **状态管理**：支持处置状态（FP、已修复）的持久化

### 🛠️ CLI 工具

- **统一接口**：提供 `scan`、`guard`、`arch` 等子命令
- **灵活配置**：支持环境变量、配置文件、命令行参数
- **集成测试**：提供测试工具和验证脚本

---

## 🛠️ 技术栈

### 核心技术

| 技术 | 版本 | 用途 |
|------|------|------|
| **Rust** | 1.75+ | 主要编程语言 |
| **Tokio** | 1.35+ | 异步运行时 |
| **Axum** | 0.7+ | Web 框架 |
| **Serde** | 1.0+ | 序列化/反序列化 |
| **Tower** | 0.4+ | 中间件 |
| **Askama** | 0.12+ | 模板引擎 |
| **Tree-sitter** | 0.20+ | AST 解析 |
| **Rayon** | 1.8+ | 并行处理 |

### 依赖工具

| 工具 | 版本 | 用途 |
|------|------|------|
| **Opengrep** | 1.0+ | 规则扫描 |
| **Git** | 2.30+ | 版本控制 |
| **Docker** | 24+ | 容器化部署 |

---

## 🏗️ 系统架构

```
┌─────────────────────────────────────────────────────────────┐
│                         GitAI Platform                     │
├─────────────────────────────────────────────────────────────┤
│                                                               │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐  │
│  │   CLI       │  │   MCP       │  │   Web       │  │
│  │   (gitai-cli)│  │   (gitai-mcp)│  │   (gitai-web)│  │
│  └──────┬──────┘  └──────┬──────┘  └──────┬──────┘  │
│         │                  │                  │         │
│         └──────────────────┬──────────────────┘         │
│                            │                            │
│                  ┌───────────┴───────────┐            │
│                  │   gitai-scanner      │            │
│                  │                       │            │
│      ┌───────────┼───────────┬───────────┴───────┐    │
│      │           │           │           │           │    │
│  ┌───┴──┐  ┌───┴───┐  ┌───┴───┐  ┌───┴───┐  ┌───┴───┐│    │
│  │Native│  │ Mock   │  │Opengrep│  │Remote  │  │ Ignore ││    │
│  │Scanner│  │Scanner│  │Scanner │  │Scanner │  │Rules  ││    │
│  └───────┘  └─────────┘  └─────────┘  └─────────┘  └─────────┘│    │
│                                                    │           │    │
│                                          ┌───────────┴───────┐│    │
│                                          │   gitai-core       ││    │
│                                          │   (shared)         ││    │
│                                          └─────────────────────┘│    │
│                                                                │
└────────────────────────────────────────────────────────────────┘
```

### 模块说明

| 模块 | 描述 | 主要功能 |
|------|------|----------|
| **gitai-cli** | 命令行工具 | 提供统一的 CLI 接口 |
| **gitai-mcp** | MCP 服务器 | 实现 MCP 协议，与 AI 模型集成 |
| **gitai-web** | Web 服务 | 提供 Dashboard 和 REST API |
| **gitai-scanner** | 扫描引擎 | 整合多个扫描器，实现 Pipeline |
| **gitai-core** | 共享核心 | 提供共享的数据结构和工具函数 |

---

## 🚀 快速开始

### 环境要求

- Rust 1.75+
- Git 2.30+
- Node.js 18+ (可选，用于 Web 开发)
- Docker 24+ (可选)

### 安装

```bash
# 克隆项目
git clone https://github.com/gitai/gitai.git
cd gitai

# 构建 Release 版本
cargo build --release

# 安装到系统
cargo install --path .
```

### 配置

```bash
# 设置环境变量（可选）
export OPENGREP_BIN=/path/to/opengrep
export SEMGREP_RULES_PATH=/path/to/semgrep-rules
export SCAN_WEBHOOK_URL=http://127.0.0.1:8080/scan/ingest
export SCAN_INGEST_TOKEN=your-token

# 创建 .gitaiignore 文件（可选）
cat > .gitaiignore << 'EOF'
# 忽略测试文件
**/test/**/test.go
**/test/**/test_*.go
EOF
```

### 运行

```bash
# 启动 Web 服务
gitai web

# 启动 MCP 服务器
gitai mcp

# 扫描代码
gitai scan ./src

# Guard 检查
gitai guard

# 架构分析
gitai arch ./src
```

---

## 📖 使用指南

### CLI 使用

```bash
# 扫描指定文件
gitai scan src/main.rs

# 扫描当前目录
gitai scan .

# 使用 opengrep 扫描
gitai scan --opengrep

# Guard 检查
gitai guard --fail-on error

# 架构分析
gitai arch --target src/main.rs
```

### MCP 使用

GitAI 提供以下 MCP 工具：

| 工具 | 描述 |
|------|------|
| `scan_opengrep` | 扫描代码，返回漏洞 |
| `architecture` | 分析代码架构 |
| `suggest_fix` | 生成修复建议 |
| `fetch_pr_requirements` | 获取 PR 需求 |
| `validate_jsonl` | 验证 JSONL 文件 |

在 Claude Desktop 中配置：

```json
{
  "mcpServers": [
    {
      "command": "/path/to/gitai-mcp",
      "args": ["--stdio"]
    }
  ]
}
```

### Web 使用

访问 `http://127.0.0.1:8081` 查看 Web Dashboard：

- **Scan 页**：查看扫描结果，支持筛选、排序、对比
- **Guard 页**：查看 Guard 检查结果
- **Arch 页**：查看架构图，支持搜索和高亮

---

## 📚 文档

- **[README.md](README.md)** - 项目概述（本文档）
- **[ARCHITECTURE.md](ARCHITECTURE.md)** - 技术架构详细说明
- **[DEVELOPMENT.md](DEVELOPMENT.md)** - 开发指南
- **[API.md](API.md)** - API 接口文档
- **[TUTORIALS.md](TUTORIALS.md)** - 实践教程
- **[DEPLOYMENT.md](DEPLOYMENT.md)** - 部署指南
- **[TROUBLESHOOTING.md](TROUBLESHOOTING.md)** - 故障排查
- **[LEARNING_PATH.md](LEARNING_PATH.md)** - 学习路径指南

---

## 🎓 学习路径

本文档涵盖了以下 Rust 和 AI 编程知识点：

### Rust 基础

- ✅ 所有权和借用
- ✅ 结构体和枚举
- ✅ Trait 和泛型
- ✅ 错误处理
- ✅ 模块系统

### Rust 进阶

- ✅ 异步编程 (Tokio)
- ✅ 并发编程 (Rayon)
- ✅ 序列化/反序列化 (Serde)
- ✅ Web 编程 (Axum)
- ✅ 宏编程

### Rust 实践

- ✅ 项目结构组织
- ✅ 测试编写
- ✅ 性能优化
- ✅ 错误处理
- ✅ 日志记录

### AI 集成

- ✅ MCP 协议实现
- ✅ AI 工具开发
- ✅ 提示词工程
- ✅ 上下文管理
- ✅ 流式响应处理

### 系统设计

- ✅ 模块化架构
- ✅ 接口设计
- ✅ 数据建模
- ✅ 缓存策略
- ✅ 性能优化

详细的学习路径请参考 [LEARNING_PATH.md](LEARNING_PATH.md)。

---

## 💡 最佳实践

### Rust 编码规范

- 使用 `cargo clippy` 检查代码
- 使用 `cargo fmt` 格式化代码
- 为公共 API 添加文档注释
- 为公共函数添加示例

### 错误处理

- 使用 `anyhow` 或 `thiserror` 统一错误类型
- 提供详细的错误信息
- 使用 `Result<T, E>` 而不是 `Option<T>`

### 性能优化

- 使用 `Arc` 共享数据
- 使用 `RwLock` 或 `Mutex` 保护共享状态
- 使用 `Rayon` 进行并行处理
- 使用缓存减少重复计算

### 测试

- 为公共 API 添加单元测试
- 为复杂逻辑添加集成测试
- 保持测试覆盖率 > 80%

---

## 🔧 故障排查

### 常见问题

1. **编译错误**
   - 检查 Rust 版本是否满足要求
   - 运行 `cargo clean && cargo build`

2. **运行时错误**
   - 检查环境变量配置
   - 查看日志输出

3. **扫描失败**
   - 检查 opengrep 是否安装
   - 检查 SEMGREP_RULES_PATH 配置

更多故障排查信息请参考 [TROUBLESHOOTING.md](TROUBLESHOOTING.md)。

---

## 🤝 贡献指南

欢迎贡献代码、文档和测试！

### 开发流程

1. Fork 项目
2. 创建特性分支 (`git checkout -b feature/AmazingFeature`)
3. 提交更改 (`git commit -m 'feat: add some AmazingFeature'`)
4. 推送到分支 (`git push origin feature/AmazingFeature`)
5. 开启 Pull Request

### 代码规范

- 遵循 Rust 官方编码规范
- 使用 `cargo fmt` 格式化代码
- 使用 `cargo clippy` 检查代码
- 为公共 API 添加文档注释

### 提交信息

提交信息应遵循 [Conventional Commits](https://www.conventionalcommits.org/) 规范：

```
feat: 添加 opengrep 扫描器
fix: 修复扫描路径解析错误
docs: 更新 README
test: 添加扫描器集成测试
```

---

## 📄 许可证

本项目采用 MIT 许可证 - 详见 [LICENSE](LICENSE) 文件。

---

## 🙏 致谢

- Rust 社区和贡献者
- Tree-sitter 项目
- Opengrep (Semgrep) 项目
- 所有为这个项目做出贡献的人

---

## 📮 联系方式

- 项目地址：[https://github.com/gitai/gitai](https://github.com/gitai/gitai)
- 问题反馈：[GitHub Issues](https://github.com/gitai/gitai/issues)
- 文档地址：[https://gitai.gitai.dev](https://gitai.gitai.dev)

---

<div align="center">

**用 Rust 构建未来，用 AI 赋能开发**

Made with ❤️ by GitAI Team

</div>
