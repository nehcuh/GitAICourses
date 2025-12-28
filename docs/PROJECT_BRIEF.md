# GitAI 项目速览

## 项目目标
- 构建基于 MCP 的 AI 代码守护者，聚焦安全风险防护、架构质量守护、需求对齐验证。
- 满足生产级性能（简单查询 < 50ms，复杂分析 < 500ms，内存 < 500MB，支持 5+ 并发 Tool 调用）。
- 提供教学价值的 Rust 全栈示例（Clean Architecture、Tokio 并发、Axum + 内嵌 Dashboard 可视化）。

## 当前架构概览
```mermaid
flowchart LR
    subgraph CLI & MCP
        A[gitai\nCLI 入口/命令调度]
        B[gitai-mcp\nMCP 协议层 + Tools]
    end

    subgraph Core Services
        C[gitai-core\n领域模型/算法]
        D[gitai-scanner\n安全扫描与规则引擎]
        G[gitai-github\nGitHub REST Client/AC 抽取]
    end

    subgraph Web
        E[gitai-web\nAxum + SSE/REST API]
    end

    subgraph Devtools
        F[gitai-devtools\nMock DevOps 集成]
    end

    A --> B
    B <--> C
    B --> D
    B --> G
    A --> G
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
- `gitai-github`：GitHub API Client（Issue/PR 读取、AC 抽取、PR comment/Check Run 写回所需 API）。
- `gitai-web`：Axum/SSE 服务层，承载仪表盘与可视化接口。
- `gitai`：命令入口（mcp/web/guard），负责本地/CI 场景的 guard runner 与写回。
- `gitai-devtools`：模拟 DevOps 平台，支撑需求对齐与集成演示。

## 产品需求梳理
- **安全防护**：检测硬编码密钥/API Token、常见漏洞（SQL 注入、XSS）；提供变更级扫描反馈。
- **架构质量**：生成依赖关系图，检测循环依赖与分层违规；评估代码变更的影响面。
- **需求对齐**：追溯代码变更与需求/工单的关联（Jira/Azure DevOps 集成预留）。
- **接口形态**：CLI 命令、MCP Tools（供 AI 助手调用）、Web Dashboard 实时展示。
- **质量标准**：`cargo clippy -- -D warnings` 零警告，重点路径高覆盖；公共 API 需 Rustdoc；性能指标按上文要求。
- **前端路线**：当前为内嵌 HTML/JS Dashboard（SSE）；可选扩展为 Vue 3 + TypeScript + Vite。

## 当前进展与下一步
- 已完成：MCP 协议握手、Tools/Resources/Prompts 注册（含 `resources/*`、`prompts/*` 最小实现）、stdio 传输层；多语言自动依赖解析 + 影响分析；opengrep/semgrep-rules 扫描（不可用时 fallback）；GitHub Issue 需求对齐（`RequirementContext`/AC 抽取、`github_issue_context` tool）；`gitai guard`（扫描→结构→需求→修复建议→决策）；PR comment 幂等写回 + Check Run 写回；GitHub Actions 示例 workflow；Axum 仪表盘（历史+实时 SSE）、扫描/架构/guard 持久化与鉴权、并发/速率/超时限制；基础请求日志（tracing）；架构可视化（`/arch/dashboard` SVG 预览 + Mermaid 源码）；AI 工作流示例脚本 `scripts/demo_workflow.sh`；JSONL 校验工具。
- 进行中/待办：规则进一步拓展（弱口令、更多语言特征）、生产级治理补充熔断/超时/指标上报、课程文档持续对齐。

### 短期待办（按优先级）
- 扫描/架构/guard 结果持久化与 SSE 推送：能力已上线，可补前端消费/缓存策略。
- 生产级治理：入口已支持可选 token + 并发/速率/超时限制与请求日志，仍需评估熔断与基本指标（成功率/P99/拒绝率）。
- 解析/规则增强：新增 SQL 字符串/Command shell 警示，继续扩展规则集（弱口令、更多框架特征）。
- MCP 客户端指引：整理 Cherry/Cursor 配置模板与常见故障排查（协议版本告警、env 未设置、二进制路径错误）。

### MCP 客户端排障（速查）
> 统一指引：见 `docs/mcp_client_guide.md`
- 协议版本不匹配：服务端已放宽校验，客户端若提示版本不一致，确认 CLI 版本或显式设置 `--protocol-version=2024-11-05`。
- ENV 缺失：真实扫描需 `OPENGREP_BIN`、规则目录（默认 `~/.cache/semgrep-rules`）；Webhook 需 `SCAN_WEBHOOK_URL`；架构/扫描鉴权分别用 `ARCH_TOKEN`、`SCAN_INGEST_TOKEN`。
- Guard→Web：如需把 `gitai guard` 的报告写入 Web（`/guard/ingest`），设置 `GUARD_WEBHOOK_URL`（可选 `GUARD_INGEST_TOKEN`）。
- 路径错误：MCP 配置中的 `command/args/cwd` 必须指向已编译的 `gitai`；stdio 模式无需额外 socket。
- `scan_opengrep` 调用提示：`code` 非空时直接扫描片段；如需读取文件/目录请设 `scan_file=true`，`code` 可为空但必须指定 `path`（文件或源代码目录）。
- 架构自动推送：如需 MCP 将架构图推送到 Web `/arch/graph`，设置 `ARCH_WEBHOOK_URL`（可选 `ARCH_WEBHOOK_AUTH` 作为 body.auth）；否则需手动调用 Web 接口。
- JSONL 持久化损坏：使用 `validate_jsonl` 工具检查 `SCAN_STORE_PATH`/`ARCH_STORE_PATH`/`GUARD_STORE_PATH` 文件。

#### MCP 配置示例（Cherry/Cursor）
```json
{
  "mcpServers": {
    "gitai": {
      "command": "/path/to/gitai",
      "args": ["mcp", "--include-git-changes"],
      "env": {
        "cwd": "/your/repo",
        "OPENGREP_BIN": "/Users/you/.cargo/bin/opengrep",
        "SEMGREP_RULES_PATH": "/Users/you/.cache/semgrep-rules",
        "SCAN_WEBHOOK_URL": "http://127.0.0.1:8080/scan/ingest",
        "SCAN_INGEST_TOKEN": "secret_if_needed"
      }
    }
  }
}
```

### 生产治理提示
- 保护接口：`SCAN_INGEST_TOKEN`（写入）、`ARCH_TOKEN`（架构读写）已支持；SSE 可由网关追加鉴权/限流。
- 限流/熔断建议：
  1) 入口 rate limit：如 Nginx/Traefik 按 IP/QPS 限制 `/scan/*`、`/arch/*`。
  2) 负载兜底：Axum 层可补 Layer（如 `tower::limit`）限制并发与超时。
  3) 持久化防护：定期用 `validate_jsonl` 校验 JSONL；文件损坏时自动跳过错误行。
- 可观测性：推荐在部署侧增加请求日志与基本指标（成功率、P99 时延、拒绝率）。当前代码层仅打印日志，需由部署侧补齐。

### 前端消费指南（SSE + REST）
- 扫描实时流：前端可 `EventSource('/scan/events')` 订阅；若开启鉴权，在反向代理层增加 Header/token 校验。
- Guard 实时流：`EventSource('/guard/events')` 订阅守护报告列表；历史查询 `GET /guard/results?offset=&limit=`，仪表盘 `/guard/dashboard`。
- 架构实时流：`EventSource('/arch/events?auth=<ARCH_TOKEN>')` 获取最新边集；渲染可用 Mermaid/Graphviz，接收数据即刻增量更新。
- 历史/分页：`GET /scan/results?offset=&limit=&severity=&path=&q=`，如启用 token 追加 `auth=<SCAN_INGEST_TOKEN>`。
- 扫描 Run 历史：`GET /scan/runs?offset=&limit=&since_ms=&until_ms=`；按 Run 查看：`GET /scan/history?scan_id=&offset=&limit=&severity=&path=&q=`。
- AI 修复提示：`POST /scan/suggest_fix?auth=<SCAN_INGEST_TOKEN>`（body 含 `vulnerability`，返回 `payload.prompt` + 可选 `code_snippets`）。
- 持久化文件校验：如发现前端读取异常，可触发 MCP `validate_jsonl` 检查 `SCAN_STORE_PATH`/`ARCH_STORE_PATH`，或 `validate_jsonl(kind=guard)` 检查 `GUARD_STORE_PATH`。

#### 前端 JS 订阅示例
```js
// 扫描流
const src = new EventSource('/scan/events');
src.onmessage = (e) => {
  const vulns = JSON.parse(e.data); // [{id, title, severity, location:{file,line}}]
  renderVulns(vulns);
};

// 架构流（如开启 token）
const arch = new EventSource('/arch/events?auth=YOUR_ARCH_TOKEN');
arch.onmessage = (e) => {
  const edges = JSON.parse(e.data); // [{from,to}]
  renderGraph(edges);
};

// 分页查询示例
async function loadPage(offset = 0, limit = 20, q = '') {
  const res = await fetch(`/scan/results?offset=${offset}&limit=${limit}&q=${encodeURIComponent(q)}`);
  const json = await res.json(); // { total, items: [...] }
  renderList(json.items);
}
```

### 生产治理提示
- 保护接口：`SCAN_INGEST_TOKEN`（写入）、`ARCH_TOKEN`（架构读写）已支持；SSE 仍可选，建议在生产通过网关/代理加鉴权与限流。
- 限流/熔断：后续在 Web 入口增加全局 rate limit 与异常熔断；当前可依赖反向代理或部署侧策略。
