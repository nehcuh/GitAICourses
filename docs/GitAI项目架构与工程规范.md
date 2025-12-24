# 🏗️ GitAI 项目架构与工程规范

> **项目名称**: GitAI (AI-Guardian)
> **适用版本**: Rust 2024 Edition
> **最后更新**: 2025-12-18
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

1. `echo(message: String)`
   - 行为：回显 `message`，用于调试/连通性测试。
   - 返回：Text（message）。

2. `scan_opengrep(code?: String, path?: String, scan_file?: bool)`
   - 行为：优先使用 opengrep/semgrep-rules 扫描；失败时可选走远程 SAST（`GITAI_REMOTE_SAST_URL`），并始终叠加 native(Tree-sitter)+mock 关键词规则（`TODO/FIXME/password/api_key/token/secret/AKIA...`）。
   - 输入模式：
     - 片段扫描（默认）：`code` 非空，`path` 仅作定位标签。
     - 文件/目录扫描：`scan_file=true` 且 `code` 为空时，从 `path` 读取文件或递归目录（忽略隐藏/产物目录，限制文件数/大小）后扫描。
   - 返回：Text（人类可读摘要） + Text（JSON：`Vec<Vulnerability>`）。

3. `suggest_fix(vulnerabilities: [], code_snippets?: {}, dependencies?: {}, requirements?: RequirementContext, language?: String, mode?: String)`
   - 行为：基于扫描结果和可选上下文（代码片段/依赖/需求）生成 LLM 修复提示（不直接改代码）。
   - 返回：Text（摘要） + Text（JSON：prompt 和上下文）。

4. `architecture_summary(...)`
   - 行为：对 `target` 进行依赖影响分析。输入可提供 `edges`（from->to）或 `files`（file -> deps[]），
     `target` 为分析起点；`changed_files` 可选用于逐项计算影响。
   - 粒度：可选 `granularity: "file" | "symbol"`（默认 `file`）。`symbol` 当前仅支持 Rust，且必须 `auto: true`；
     `symbol` 模式会输出 `symbol_graph`（`SymbolGraphV1`：schema_version/language/nodes/edges），并在 impacts 中附带
     `upstream_symbols/downstream_symbols`（同时保留文件级 upstream/downstream 便于兼容）。
   - 自动扫描：`auto: true` + `root` 可自动扫描多语言依赖（Rust/JS/TS/Python/Java），并可选自动收集
     `git status --porcelain -uall` 的变更文件（`include_git_changes`，CLI：
     `gitai-cli mcp --include-git-changes=false`）。
   - 大仓库保护：`auto_limit`、`auto_max_file_bytes`、`auto_max_total_bytes`、`auto_max_parse_ms` 命中后仅返回
     `auto_summary`（`auto_files=[]` 且 `auto_summary.truncated=true`），避免返回不完整图导致误判。
   - 返回：Text（人类可读摘要） + Text（JSON：impact + auto_summary 等结构化数据）。

5. `architecture_graph(...)`
   - 行为：返回依赖图（nodes/edges）。输入同上（`edges/files` 或 `auto` 自动扫描）。
   - 粒度：可选 `granularity: "file" | "symbol"`（默认 `file`）。`symbol` 当前仅支持 Rust，且必须 `auto: true`；
     `symbol` 模式返回 `symbol_graph`（`SymbolGraphV1`），用于符号级调用关系图谱。
   - 大仓库保护：同 `architecture_summary`。
   - 返回：Text（人类可读摘要） + Text（JSON：graph + auto_summary 等结构化数据）。

6. `github_issue_context(repo?: String, issue: u64)`
   - 行为：拉取 GitHub Issue 并抽取验收标准（AC/checklist），为需求对齐提供结构化上下文。
   - 返回：Text（人类可读摘要） + Text（JSON：`RequirementContext`）。

7. `validate_jsonl(path: String, kind?: \"scan\"|\"arch\"|\"guard\"|\"symbol_graph\"|\"any\")`
   - 行为：校验 JSONL 文件逐行 JSON，并按 `kind` 选择 schema hint（扫描结果/架构边/guard 报告/任意 JSON）。
   - 返回：Text（人类可读摘要） + Text（JSON：统计 + 错误行明细）。

## 5. 工程限制与原则

- 零 Panic 原则: 服务端除了启动阶段，运行时禁止 panic!，必须返回 Result。
- 性能优先: Tree-sitter 解析与图计算必须在独立线程池中运行 (tokio::spawn_blocking)，不阻塞 MCP 响应主线程。
- 本地优先: 所有分析默认本地完成，只有用户显式配置才可发送数据到远程。
