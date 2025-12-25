# 第05课: MCP 协议基础

> **目标**：理解 Model Context Protocol (MCP) 的核心概念、架构和通信方式

---

## 📋 本课目标

完成本课后，你将能够：
- ✅ 理解 MCP 的核心概念和设计目标
- ✅ 掌握 MCP 的通信协议和 JSON-RPC
- ✅ 了解 MCP 服务器和客户端的交互流程
- ✅ 理解 Resource、Tool、Prompt 三大核心类型
- ✅ 能够实现一个简单的 MCP 服务器

---

## 🤖 什么是 MCP？

### 定义

**MCP (Model Context Protocol)** 是一个开放标准协议，用于连接 AI 模型和外部数据/工具。

### 设计目标

1. **上下文感知**：让 AI 模型能够访问外部上下文（文件、数据库、API 等）
2. **工具扩展**：让 AI 模型能够调用外部工具（执行任务、查询数据等）
3. **协议标准化**：统一的通信协议，支持多种 AI 模型
4. **双向通信**：支持实时、流式的双向数据传输

### 核心概念

#### 1. Resources (资源)

资源是 AI 模型可以读取的**数据源**，如：
- 文件系统（文件、目录）
- 数据库（表、记录）
- API 响应（JSON 数据）

#### 2. Tools (工具)

工具是 AI 模型可以调用的**可执行单元**，如：
- 执行命令（`ls`, `grep`）
- 调用 API（HTTP 请求）
- 运行扫描（代码分析）

#### 3. Prompts (提示词模板)

提示词模板是**可重用的提示词**，如：
- 代码审查提示词
- 文档生成提示词
- 测试生成提示词

---

## 🔄 MCP 架构

### 组件

```
AI 模型（Claude, ChatGPT, 等）
    ↓
MCP 客户端（Claude Desktop, Cursor）
    ↓
MCP 服务器（gitai-mcp）
    ↓
外部系统（文件系统、数据库、API）
```

### 通信方式

MCP 使用 **JSON-RPC 2.0** 进行通信，支持两种传输方式：

#### 1. stdio (标准输入输出)

**用途**：最简单的通信方式，适用于本地进程

**流程**：
```bash
# 启动 MCP 服务器
/path/to/gitai-mcp --stdio

# 客户端通过 stdin 发送 JSON-RPC 请求
# 服务器通过 stdout 返回 JSON-RPC 响应
```

**示例**：
```json
// 客户端发送请求（stdin）
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "tools/list",
  "params": {}
}

// 服务器返回响应（stdout）
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "tools": [...]
  }
}
```

#### 2. SSE (Server-Sent Events)

**用途**：支持实时、流式推送

**流程**：
```bash
# 客户端建立 SSE 连接
GET /sse HTTP/1.1
Host: localhost:8080

# 服务器通过 SSE 推送消息
data: {"jsonrpc":"2.0","method":"notifications/message",...}
```

---

## 📚 JSON-RPC 基础

### 请求格式

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "tools/list",
  "params": {}
}
```

**字段**：
- `jsonrpc`: 协议版本，固定为 `"2.0"`
- `id`: 请求 ID，用于关联响应
- `method`: 方法名，如 `tools/list`, `resources/list`
- `params`: 方法参数，JSON 对象或数组

### 响应格式

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {...},
  "error": null
}
```

**字段**：
- `id`: 对应请求的 ID
- `result`: 成功响应的数据
- `error`: 错误信息，成功时为 `null`

### 错误格式

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": null,
  "error": {
    "code": -32602,
    "message": "Tool not found",
    "data": {...}
  }
}
```

---

## 🛠️ gitai-mcp 实现概览

### 代码结构

```
gitai-mcp/
├── src/
│   ├── main.rs          # 程序入口
│   ├── protocol.rs      # MCP 协议实现
│   ├── server.rs        # MCP 服务器
│   ├── transport.rs     # 传输层（stdio/SSE）
│   ├── tool.rs          # 工具实现
│   ├── config.rs        # 配置管理
│   └── tools/           # 工具集合
└── Cargo.toml           # 依赖配置
```

### 核心模块

#### 1. protocol.rs

**职责**：定义 MCP 协议的数据结构和类型

**主要内容**：
- JSON-RPC 请求/响应类型
- Resource、Tool、Prompt 类型定义
- 错误码定义

#### 2. server.rs

**职责**：实现 MCP 服务器，处理 JSON-RPC 请求

**主要内容**：
- 启动 MCP 服务器（stdio/SSE 模式）
- 注册 Tools 和 Resources
- 路由 JSON-RPC 请求到对应的处理器

#### 3. transport.rs

**职责**：实现传输层（stdio/SSE）

**主要内容**：
- stdio 传输：从 stdin 读取，向 stdout 写入
- SSE 传输：建立 SSE 连接，推送实时消息

#### 4. tool.rs

**职责**：定义 Tool 接口和基本实现

**主要内容**：
- Tool trait 定义
- Tool 注册和管理
- Tool 执行器

#### 5. tools/

**职责**：实现具体的工具

**主要内容**：
- `architecture.rs`: 架构分析工具
- `devops_story.rs`: DevOps Story 工具
- `mock_scan.rs`: 代码扫描工具
- `suggest_fix.rs`: 修复建议工具
- `jsonl.rs`: JSONL 验证工具
- 等等...

---

## 🔧 MCP 工具注册

### 定义 Tool

每个工具都需要定义以下信息：

```rust
use gitai_mcp::tool::{Tool, ToolError};

#[derive(Clone)]
struct MyTool {
    name: String,
    description: String,
}

impl Tool for MyTool {
    fn name(&self) -> &str { &self.name }
    fn description(&self) -> &str { &self.description }
    
    async fn execute(&self, args: serde_json::Value) -> Result<String, ToolError> {
        // 工具实现
        Ok("result".to_string())
    }
}
```

### 注册 Tool

在服务器中注册工具：

```rust
let mut server = McpServer::new();
server.register_tool(Arc::new(MyTool {
    name: "my_tool".to_string(),
    description: "My tool description".to_string(),
}));
```

---

## 📝 实现一个简单的 Tool

### 目标

实现一个 `echo` 工具，用于测试 MCP 协议。

### 步骤

#### 1. 定义工具

```rust
// src/tools/echo.rs
use gitai_mcp::tool::{Tool, ToolError};
use serde_json::Value;

pub struct EchoTool;

impl Tool for EchoTool {
    fn name(&self) -> &str { "echo" }
    fn description(&self) -> &str { "Echoes back the provided message" }
    
    async fn execute(&self, args: Value) -> Result<String, ToolError> {
        let message = args.get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("no message");
        Ok(message.to_string())
    }
}
```

#### 2. 注册工具

```rust
// src/server.rs
use gitai_mcp::tools::echo::EchoTool;

pub fn create_server() -> McpServer {
    let mut server = McpServer::new();
    server.register_tool(Arc::new(EchoTool));
    server
}
```

#### 3. 测试工具

```bash
# 启动 MCP 服务器
cargo run -p gitai-mcp -- stdio

# 使用 Claude Desktop 测试工具
# 配置 ~/.claude/claude_desktop_config.json：
# {
#   "mcpServers": [{
#     "command": "/path/to/gitai-mcp",
#     "args": ["--stdio"]
#   }]
# }
```

---

## 🧪 测试 MCP 协议

### 单元测试

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_tool_execute() {
        let tool = EchoTool;
        let args = serde_json::json!({"message": "hello"});
        let result = tool.execute(args).await.unwrap();
        assert_eq!(result, "hello");
    }
}
```

### 集成测试

```bash
# 启动 MCP 服务器
cargo run -p gitai-mcp -- stdio

# 发送 JSON-RPC 请求
echo '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"echo","arguments":{"message":"hello"}}}' | /path/to/gitai-mcp --stdio
```

---

## 🎓 本课知识点总结

### MCP 协议
- ✅ MCP 的核心概念：Resource、Tool、Prompt
- ✅ MCP 的设计目标
- ✅ MCP 的架构和通信方式

### JSON-RPC
- ✅ JSON-RPC 2.0 的请求/响应格式
- ✅ 错误处理机制
- ✅ JSON-RPC 的数据序列化

### Rust 实现
- ✅ Trait 系统的使用
- ✅ 异步编程 (async/await)
- ✅ 错误处理 (Result, ToolError)
- ✅ JSON 序列化/反序列化 (serde_json)

---

## 🚀 下一步

在下一课中，我们将学习：
- **第06课: MCP Tool 实现详解**
  - 实现复杂的 Tool
  - Tool 参数验证
  - Tool 错误处理

---

**继续学习！** 🎉
