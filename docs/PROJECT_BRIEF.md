# GitAI 项目速览

## 项目目标
- 构建基于 MCP 的 AI 代码守护者，聚焦安全风险防护、架构质量守护、需求对齐验证。
- 满足生产级性能（简单查询 < 50ms，复杂分析 < 500ms，内存 < 500MB，支持 5+ 并发 Tool 调用）。
- 提供教学价值的 Rust 全栈示例（Clean Architecture、Tokio 并发、Axum + Vue 可视化）。

## 当前架构概览
```mermaid
flowchart LR
    subgraph CLI & MCP
        A[gitai-cli\nCLI 入口/命令调度]
        B[gitai-mcp\nMCP 协议层 + Tools]
    end

    subgraph Core Services
        C[gitai-core\n领域模型/算法]
        D[gitai-scanner\n安全扫描与规则引擎]
    end

    subgraph Web
        E[gitai-web\nAxum + WS API]
    end

    subgraph Devtools
        F[gitai-devtools\nMock DevOps 集成]
    end

    A --> B
    B <--> C
    B --> D
    A --> E
    E <--> C
    E --> D
    F --> B
    F --> E
```

## 模块职责
- `gitai-core`：纯领域逻辑、依赖图/分析算法，不含 I/O。
- `gitai-mcp`：协议握手、工具注册与路由，向 AI 助手暴露能力。
- `gitai-scanner`：安全规则与检测（硬编码凭据、SQLi、XSS 等）。
- `gitai-web`：Axum/WS 服务层，承载仪表盘与可视化接口。
- `gitai-cli`：命令入口（server/web 子命令），与 MCP/扫描器交互。
- `gitai-devtools`：模拟 DevOps 平台，支撑需求对齐与集成演示。

## 产品需求梳理
- **安全防护**：检测硬编码密钥/API Token、常见漏洞（SQL 注入、XSS）；提供变更级扫描反馈。
- **架构质量**：生成依赖关系图，检测循环依赖与分层违规；评估代码变更的影响面。
- **需求对齐**：追溯代码变更与需求/工单的关联（Jira/Azure DevOps 集成预留）。
- **接口形态**：CLI 命令、MCP Tools（供 AI 助手调用）、Web Dashboard 实时展示。
- **质量标准**：`cargo clippy -- -D warnings` 零警告，重点路径高覆盖；公共 API 需 Rustdoc；性能指标按上文要求。
- **前端路线**：Vue 3 + TypeScript + Vite，承载可视化与实时状态。

## 当前进展与下一步
- 已完成：MCP 协议握手、工具注册、stdio 传输层（见近期 commits）。
- 进行中/待办：AST 解析与依赖图构建、扩展安全扫描规则、Web 可视化与仪表盘、课程文档完善。
