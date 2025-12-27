# 🚀 GitAI 项目全生命周期需求规格说明书 (Master PRD) v1.0

> **项目名称**: GitAI (AI-Guardian)
> **版本**: v1.0
> **状态**: 正式发布 (Approved)
> **最后更新**: 2024-12-04
> **适用范围**: 开发指导、课程设计、架构评审

---

## 1. 项目愿景与定位 (Vision & Scope)

### 1.1 核心痛点

随着 AI Coding (Copilot/Cursor) 的普及，代码生成速度呈指数级增长，但带来了新的风险：

1. **安全隐患**: AI 容易生成含硬编码密钥、SQL 注入等漏洞的代码。
2. **架构腐化**: AI 缺乏全局视角，容易引入循环依赖、违反分层架构原则。
3. **需求脱节**: 生成的代码难以追溯到具体的业务需求（Jira Story/Issue）。

### 1.2 解决方案

**GitAI** 是一个基于 **Rust** 构建的 **MCP (Model Context Protocol)** 智能代理。它是 AI 编程助手（如 Claude/Cursor）的“副驾驶”和“审计员”。

- **拦截**: 在代码提交前，通过 MCP 协议自动拦截并扫描代码。
- **感知**: 利用 Tree-sitter 解析 AST，建立项目级的架构依赖图谱。
- **可视**: 提供实时 Web 仪表盘，向人类开发者展示 AI 修改代码的“爆炸半径” (Blast Radius)。

### 1.3 课程教育目标

本项目同时作为《Rust 全栈架构师实战》课程的载体：

- **Rust 深度**: 覆盖生命周期、FFI、异步并发、宏编程、类型系统。
- **工程广度**: 覆盖 Clean Architecture、DevOps、静态分析原理、LSP/MCP 协议。

---

## 2. 详细功能需求 (Functional Requirements)

### 2.1 模块一：MCP 通信核心 (The Core)

- **FR-1.1**: 支持通过 `stdio` 与宿主 (Claude Desktop/Cursor) 建立连接。
- **FR-1.2**: 实现 MCP 协议握手，注册 `Tools` (工具), `Resources` (资源), `Prompts` (提示词)。
- **FR-1.3**: 实现高可用的请求路由 (Router)，支持并发处理多个 Tool Call。
- **FR-1.4**: 错误处理标准化，将 Rust `Result` 转换为 JSON-RPC Error Code。

### 2.2 模块二：安全扫描引擎 (Security Engine)

- **FR-2.1 (本地快扫)**: 集成 `opengrep` (或 `semgrep` 规则集)，对 AI 生成的代码片段（Diff 级）进行毫秒级扫描。
- **FR-2.2 (全量扫描)**: 支持异步触发全项目扫描，结果存入内存缓存。
- **FR-2.3 (远程兜底)**: 提供配置项，允许将高风险代码发送至远程 SAST 服务（模拟接口）。
- **FR-2.4 (误报管理)**: 允许通过 `.gitaiignore` 文件忽略特定规则。

### 2.3 模块三：架构感知引擎 (Architecture Engine)

- **FR-3.1 (多语言解析)**: 集成 `tree-sitter`，首期支持 `Rust`, `Python`, `Java` 三种语言的解析。
- **FR-3.2 (依赖图谱构建)**: 在内存中构建代码依赖图 (Graph)，节点为 Function/Class，边为 Call/Inherit。
- **FR-3.3 (增量更新)**: 当文件变更时，只重新解析变更文件，并更新图谱，而非重建全图。
- **FR-3.4 (影响分析)**: 输入变更节点，输出受影响的上下游节点链（Impact Chain）。

### 2.4 模块四：需求对齐 (Requirement Alignment)

- **FR-4.1**: 能够解析 Story ID (e.g., "DEV-123")。
- **FR-4.2**: 模拟连接 DevOps 平台 API，拉取验收标准 (Acceptance Criteria)。
- **FR-4.3**: 提供 Prompt 模板，将验收标准注入到 LLM 的上下文中。

### 2.5 模块五：Web 可视化仪表盘 (Dashboard)

- **FR-5.1**: 启动本地 HTTP Server (Axum)，提供 React/Vue 前端页面。
- **FR-5.2**: 实时展示项目架构拓扑图 (利用 D3.js 或 Cytoscape.js)。
- **FR-5.3**: 建立 WebSocket 连接，当 MCP 进行分析时，页面实时高亮显示“正在变更的节点”及其“波及范围”。

---

## 3. 技术架构规范 (Technical Architecture)

### 3.1 项目结构 (Workspace)

采用 Rust Workspace 管理多 crate：

```text
gitai-monorepo/
├── Cargo.toml              # Workspace 根配置
├── gitai-core/             # 领域模型, 核心算法 (无 I/O)
├── gitai-mcp/              # MCP 协议层, Tool 定义
├── gitai-scanner/          # Opengrep 封装, Tree-sitter 解析
├── gitai-web/              # Axum Web Server, WebSocket
├── gitai/                  # 命令行入口 (main.rs)
└── gitai-devtools/         # 模拟外部 DevOps API 的辅助工具
```

### 3.2 数据流设计

```mermaid
sequenceDiagram
    participant LLM as Claude (AI)
    participant MCP as GitAI MCP Layer
    participant Core as Analysis Core
    participant Web as Dashboard

    LLM->>MCP: Call Tool: analyze_impact(code_diff)
    MCP->>Core: Update AST & Rebuild Graph
    Core-->>Web: WebSocket Push: { changed: [A], affected: [B, C] }
    Note right of Web: UI Highlights Nodes A, B, C
    Core->>MCP: Return Impact Report
    MCP->>LLM: JSON: "Warning: Modifying A affects B and C."
```

### 3.3 关键技术决策

1. **并发模型**: 使用 `tokio` 异步运行时。对于 Tree-sitter 解析这种 CPU 密集型任务，必须使用 `tokio::task::spawn_blocking` 避免阻塞 Event Loop。
2. **图存储**: 使用 `petgraph` 库在内存中存储依赖关系。图数据结构需要用 `Arc<RwLock<Graph>>` 包裹以实现线程安全访问。
3. **FFI 安全**: 所有 `unsafe` 的 FFI 调用（Tree-sitter C 绑定）必须封装在 `gitai-scanner` 的独立模块中，并提供安全的 Rust Wrapper。
4. **安全扫描**: 优先使用 `OpengrepScanner` 调用 `opengrep`（兼容 semgrep JSON），规则目录来自 `semgrep-rules`。运行前需设置环境变量：
   - `OPENGREP_BIN`：opengrep/semgrep 可执行路径
   - `SEMGREP_RULES_PATH`：`https://github.com/semgrep/semgrep-rules` 克隆目录

---

## 4. 开发阶段规划 (Development Roadmap)

### Phase 1: 基础设施 (Infrastructure) - _对应课程 Sprint 1_

- **目标**: 跑通 "Hello World"
- **任务**:
  1. 建立 Workspace 和 CI 流水线。
  2. 实现 MCP 协议的基础通信 (Server -> Stdio -> Client)。
  3. 实现第一个 Tool: `echo` (回显测试)。

### Phase 2: 核心解析能力 (Core Capability) - _对应课程 Sprint 2_

- **目标**: 让程序“看懂”代码
- **任务**:
  1. 集成 `tree-sitter` 和语言包 (`tree-sitter-rust`, etc.)。
  2. 实现 AST 遍历器，提取函数名和引用。
  3. 定义统一的 `CodeNode` 结构体。

### Phase 3: 扫描与并发 (Concurrency) - _对应课程 Sprint 3_

- **目标**: 高性能安全检查
- **任务**:
  1. 下载并集成 `opengrep` 二进制文件。
  2. 实现异步扫描器 `Scanner`。
  3. 实现 `scan_opengrep` MCP Tool。

### Phase 4: 架构分析与图谱 (Graph Analysis) - _对应课程 Sprint 4_

- **目标**: 建立关联与影响分析
- **任务**:
  1. 引入 `petgraph`，将 AST 解析结果转化为图节点。
  2. 实现 DFS/BFS 算法，查找受影响节点。
  3. 实现 `analyze_impact` MCP Tool。

### Phase 5: 可视化与交付 (Visualization) - _对应课程后续_

- **目标**: 完整的用户体验
- **任务**:
  1. 搭建 Axum Web Server。
  2. 实现 WebSocket 广播机制。
  3. 开发简单的前端页面接收数据。

---

## 5. 质量与验收标准 (Acceptance Criteria)

### 5.1 性能指标

- **MCP 响应耗时**: 简单查询 < 50ms，复杂分析 < 500ms。
- **内存占用**: 中型项目 (5万行代码) 内存占用 < 500MB。
- **并发能力**: 支持同时处理 5 个以上的 Tool Call 请求。

### 5.2 代码质量

- **Clippy**: 通过 `cargo clippy -- -D warnings` (零警告)。
- **Test Coverage**: 核心算法层 (`gitai-core`) 单元测试覆盖率 > 80%。
- **Documentation**: 所有公开 API 必须有 Rustdoc (`///`)。

---

## 6. 课程教学植入点 (Educational Hooks)

在开发过程中，必须在代码注释和文档中显式标注以下 Rust 知识点：

- **Struct vs Enum**: 在定义 AST 节点类型时讲解。
- **Error Handling**: 在 MCP 协议解析失败时，讲解 `?` 操作符和自定义 Error。
- **LifeTime**: 在 Tree-sitter `Cursor` 遍历 AST 时，讲解引用生命周期。
- **Smart Pointers**: 在图谱共享时，讲解 `Arc` 和 `Rc` 的区别。
- **Interior Mutability**: 在多线程修改图谱节点状态时，讲解 `RwLock`。

---

此文档作为 GitAI 项目的**唯一事实来源 (Single Source of Truth)**。后续任何生成代码或课程内容的操作，均需回溯验证是否符合本文档的规定。
