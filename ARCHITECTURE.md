# GitAI 技术架构

> **目标**：详细说明 GitAI 的系统架构、模块划分和技术选型
>
> 深入版（基于代码阅读、含 Mermaid 架构图/业务流图/核心节点）：见 `docs/ARCHITECTURE_DEEP_DIVE.md`

---

## 📋 目录

- [系统架构概览](#-系统架构概览)
- [模块划分](#-模块划分)
- [技术选型](#-技术选型)
- [数据流设计](#-数据流设计)
- [部署架构](#-部署架构)

---

## 📊 系统架构概览

GitAI 采用**模块化架构**，将系统分为多个独立的 crate，每个 crate 负责特定的功能域。

```
gitai/
├── gitai-core/       # 核心数据结构和业务逻辑
├── gitai-scanner/   # 扫描引擎和规则管理
├── gitai-services/  # 共享业务编排层（供 CLI/Web/MCP 复用）
├── gitai-mcp/        # MCP 协议服务器
├── gitai-web/        # Web UI 和 HTTP API
├── gitai/            # 命令行工具
├── gitai-github/     # GitHub 集成（可选）
└── gitai-devtools/   # 开发工具和测试辅助
```

---

## 🧩 模块划分

### 📁 gitai-core

**职责**：定义核心数据结构和业务逻辑

**主要功能**：
- 数据结构：`Vulnerability`, `GuardReport`, `ArchitectureReport`
- 错误类型：`GitAiError`, `GuardError`, `ScannerError`
- 业务逻辑：依赖分析、架构分析
- 常量和配置

**依赖**：
- `serde`: 序列化/反序列化
- `serde_json`: JSON 处理

---

### 🔍 gitai-scanner

**职责**：实现扫描引擎和规则管理

**主要功能**：
- Native Scanner (Tree-sitter)：AST 级别的静态分析
- Mock Scanner：关键词匹配（secrets、TODOs）
- Opengrep Scanner：基于 Semgrep 的扫描
- Remote Scanner：远程 SAST 扫描（可选）
- Scan Pipeline：统一的扫描编排
- .gitaiignore 支持：规则过滤

**依赖**：
- `gitai-core`: 核心数据结构
- `tree-sitter`: AST 解析
- `opengrep` (Binary): Semgrep 兼容的扫描器
- `regex`: 正则表达式

> 说明：Remote SAST client/DTO 属于扫描引擎能力，已在 `gitai-scanner::remote_sast` 内部实现；`gitai-devtools` 仅提供 mock server（演示/测试）。

---

### 🧱 gitai-services

**职责**：承载可复用的业务编排/辅助逻辑，避免入口层（CLI/Web/MCP）互相依赖

**主要功能**：
- `architecture_summary`：自动发现依赖图/符号图并输出影响摘要（供 Guard/MCP/Web 复用）
- `suggest_fix`：提示词组装 +（可选）上下文自动补全（snippet/imports/downstream）
- `snippets`：统一 snippet 构造与安全读取

**依赖**：
- `gitai-core`: 核心契约与图算法
- `gitai-scanner`: 扫描 pipeline（必要时用于上下文/依赖发现）

---

### 🤖 gitai-mcp

**职责**：实现 MCP (Model Context Protocol) 服务器

**主要功能**：
- MCP 协议实现
- 工具注册：`scan_opengrep`, `architecture`, `suggest_fix`, `fetch_pr_requirements`
- stdio/stdio 通信
- AI 模型交互

**依赖**：
- `gitai-core`: 核心数据结构
- `gitai-scanner`: 扫描引擎
- `gitai-services`: 共享业务编排（tools 作为 thin adapter）
- `jsonrpsee`: JSON-RPC 通信

---

### 🌐 gitai-web

**职责**：提供 Web UI 和 HTTP API

**主要功能**：
- Axum HTTP 服务器
- SSE (Server-Sent Events) 推送
- 三大 Dashboard：Scan、Guard、Arch
- 数据存储：In-memory 或文件系统
- 认证和鉴权（可选）

**依赖**：
- `gitai-core`: 核心数据结构
- `gitai-scanner`: 扫描引擎
- `gitai-services`: 共享业务编排（如 `/scan/suggest_fix`）
- `axum`: Web 框架
- `tokio`: 异步运行时
- `tower`: 中间件

---

### 🛠️ gitai

**职责**：提供命令行工具

**主要功能**：
- `gitai scan`: 扫描代码
- `gitai guard`: Guard 检查
- `gitai arch`: 架构分析
- 子命令和参数解析
- 配置管理

**依赖**：
- `gitai-core`: 核心数据结构
- `gitai-scanner`: 扫描引擎
- `clap`: 命令行参数解析

---

## 🛠️ 技术选型

### Rust 生态系统

| 用途 | 选择 | 说明 |
|------|------|------|
| Web 框架 | Axum | 现代化、类型安全的异步框架 |
| 异步运行时 | Tokio | 成熟、高性能的异步运行时 |
| 序列化 | Serde | 类型安全、零成本的序列化框架 |
| HTTP 客户端 | Reqwest | 简单易用的 HTTP 客户端 |
| JSON-RPC | jsonrpsee | 支持 WebSocket 和 stdio |
| 正则表达式 | Regex | 标准库的正则表达式 |
| AST 解析 | Tree-sitter | 增量、容错的语法解析器 |

### 外部依赖

| 用途 | 选择 | 说明 |
|------|------|------|
| 扫描器 | Opengrep (Semgrep) | 开源的静态分析工具 |
| 版本控制 | Git (Libgit2) | Git 底层库（可选） |
| JSON 处理 | Serde JSON | JSON 序列化/反序列化 |

---

## 🔄 数据流设计

### 扫描流程

```
用户输入 (文件/代码)
    ↓
scan_pipeline (gitai-scanner)
    ├─ Native Scanner (Tree-sitter)
    ├─ Mock Scanner (关键词)
    ├─ Opengrep Scanner (规则)
    └─ Remote Scanner (可选)
    ↓
应用 .gitaiignore 规则
    ↓
ScanEnvelopeV1 (输出)
    ↓
存储/展示 (Web UI / CLI)
```

### Guard 流程

```
Git 变更
    ↓
discover_git_changes (gitai-core)
    ↓
扫描文件
    ↓
GuardDecision (Allow/Block/Warn)
    ↓
GuardReport (输出)
    ↓
Webhook / 展示
```

### 架构分析流程

```
源代码
    ↓
语言检测
    ↓
依赖分析 (gitai-core)
    ↓
SourceGraph (依赖图)
    ↓
ImpactResult (影响分析)
    ↓
可视化展示 (Web UI)
```

---

## 🚀 部署架构

### 开发环境

```
本地开发机
├── gitai-web (localhost:8081)
├── gitai-mcp (stdio 通信)
└── gitai (本地命令)
```

### 生产环境

```
云服务器
├── Docker 容器
│   ├── gitai-web (Nginx + Cargo)
│   ├── gitai-mcp (stdio 通信)
│   └── gitai (Webhook 调用)
└── 数据存储 (文件系统 / 数据库)
```

---

## 📊 性能考虑

### 扫描性能

- **增量扫描**：只扫描修改的文件
- **并行处理**：使用 Rayon 并行处理多个文件
- **缓存**：缓存 AST 解析结果

### Web 性能

- **SSE 推送**：实时更新，减少轮询
- **客户端缓存**：减少重复请求
- **懒加载**：分页加载数据

---

## 🔐 安全考虑

- **输入验证**：严格验证所有输入
- **SQL 注入防护**：使用参数化查询（如果使用数据库）
- **XSS 防护**：转义所有用户输入
- **鉴权**：可选的 Token 认证

---

## 📈 扩展性设计

### 插件化扫描器

新的扫描器可以通过以下方式集成：

```rust
// 实现 Scanner trait
pub trait Scanner {
    fn scan(&self, code: &str, path: &str) -> Result<Vec<Vulnerability>>;
}
```

### 自定义规则

通过 `.gitaiignore` 文件定义自定义规则，过滤误报。

---

## 📝 文档索引

- [README.md](../README.md) - 项目概述
- [DEVELOPMENT.md](DEVELOPMENT.md) - 开发指南
- [DEPLOYMENT.md](DEPLOYMENT.md) - 部署指南
- [TROUBLESHOOTING.md](TROUBLESHOOTING.md) - 故障排查

---

**生成时间**：2025-12-25
