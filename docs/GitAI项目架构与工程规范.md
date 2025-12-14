# 🏗️ GitAI 项目架构与工程规范

> **项目名称**: GitAI (AI-Guardian)
> **适用版本**: Rust 2024 Edition
> **最后更新**: 2025-12-03
> **定位**: 基于 MCP 协议的 AI 代码安全与架构一致性守护 Agent

## 1. 技术栈与版本选型 (Tech Stack)

所有生成的代码必须严格遵守以下依赖版本与规范：

- **核心语言**: Rust (2024 Edition) - 默认启用 `#![deny(unsafe_code)]` (FFI 模块除外)。
- **异步运行时**: `tokio v1` (features = ["full"])。
- **Web 框架**: `axum v0.7+` (用于可视化 Dashboard)。
- **网络通信**: `reqwest` 。
- **序列化**: `serde` + `serde_json`。
- **错误处理**: `thiserror` (库开发)
- **MCP 协议**: `rmcp` (或模拟实现标准 JSON-RPC 2.0)。
- **静态分析**:
  - Parsing: `tree-sitter` (可能的 tree-sitter-rust, tree-sitter-java, tree-sitter-python 等)。
  - Graph: `petgraph` (用于依赖分析)。
  - Scanner: `opengrep` (通过 `std::process::Command` 调用)。
- **日志与追踪**: `tracing` + `tracing-subscriber`。

## 2. 系统架构设计 (System Architecture)

项目采用 **Clean Architecture (整洁架构)** 变体，严格分层：

```mermaid
graph TB
    subgraph "External World"
        LLM[LLM Client (Claude/Cursor)]
        User[Developer]
        DevOps[Remote DevOps Platform]
    end

    subgraph "Interface Layer (接入层)"
        MCP[MCP Server Transport]
        Web[Axum Web Socket]
    end

    subgraph "Application Layer (应用层)"
        Router[Tool Router]
        AppState[Global State (Arc<RwLock>)]
    end

    subgraph "Domain Layer (核心领域层)"
        Scanner[Safety Scanner]
        Analyzer[Architecture Analyzer]
        Matcher[Requirement Matcher]
    end

    subgraph "Infrastructure Layer (基础设施层)"
        Repo[Git Repository Access]
        DB[Graph Database / In-Memory]
        ExtTool[Opengrep Binary]
    end

    LLM <-->|JSON-RPC| MCP
    User <-->|HTTP/WS| Web
    MCP --> Router
    Web --> AppState
    Router --> Scanner & Analyzer & Matcher
    Scanner --> ExtTool
    Analyzer --> Repo
    Matcher --> DevOps
```

## 3. 核心领域模型 (Core Domain Models)

为保证模块间解耦，以下数据结构为项目通用标准：

### 3.1 安全漏洞 (Vulnerability)

```rust
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Vulnerability {
pub id: String, // e.g., "G-001"
pub check_id: String, // e.g., "rust.security.unsafe-block"
pub path: String,
pub range: FileRange, // start_line, end_line, columns
pub severity: Severity, // Critical, High, Medium, Low
pub remediation: String, // AI 修复建议
}
```

### 3.2 架构变更影响 (ArchitectureImpact)

```rust
#[derive(Debug, Serialize, Clone)]
pub struct ArchitectureImpact {
pub changed_nodes: Vec<NodeId>,
pub affected_dependents: Vec<NodeId>, // 受影响的上游模块
pub risk_level: RiskLevel,
pub architecture_violations: Vec<String>, // 违反的架构规则
}
```

## 4. MCP 工具接口定义 (Tools Contract)

LLM 可调用的原子能力列表：

1. scan_current_change(code: String, lang: String)
   行为: 调用 Opengrep 扫描传入的代码片段。
   返回: Vec<Vulnerability> 的 JSON 摘要。

2. analyze_project_impact(file_path: String)
   行为: 基于 Tree-sitter 重新解析文件，更新内存图谱，计算影响路径。
   返回: 文本化的影响描述 + 触发 Web 端 WebSocket 推送。

3. check_requirement_alignment(story_id: String, code: String)
   行为: 拉取 Story 验收标准，进行简单的语义匹配（模拟）。

4. get_architecture_summary()
   行为: 返回项目核心模块依赖关系的文本摘要。输入可提供 `edges`（from->to）或 `files`（file -> deps[]），`target` 为分析起点；`auto: true` + `root` 可自动扫描代码（Rust: `mod`/`use crate::`；JS/TS: 相对 `import`/`require`；Python: `import`/`from`，覆盖 `src`/`src/main/python`；Java: `import`，覆盖 `src`/`src/main/java`/`src/test/java`），未传 `changed_files` 时默认使用 `git status --porcelain -uall` 作为变更列表（可通过 `include_git_changes=false` 关闭，CLI: `gitai-cli mcp --include-git-changes=false`），输出包含多目标 `impacts`。

## 5. 工程限制与原则

- 零 Panic 原则: 服务端除了启动阶段，运行时禁止 panic!，必须返回 Result。
- 性能优先: Tree-sitter 解析与图计算必须在独立线程池中运行 (tokio::spawn_blocking)，不阻塞 MCP 响应主线程。
- 本地优先: 所有分析默认本地完成，只有用户显式配置才可发送数据到远程。
