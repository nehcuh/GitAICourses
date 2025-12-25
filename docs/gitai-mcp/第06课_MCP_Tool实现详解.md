# 第06课: MCP Tool 实现详解

> **目标**：深入理解 MCP Tool 的实现原理，能够编写复杂的工具

---

## 📋 本课目标

完成本课后，你将能够：
- ✅ 掌握 MCP Tool 的完整生命周期
- ✅ 理解 Tool 的参数验证和错误处理
- ✅ 掌握与外部系统（文件系统、API）的集成
- ✅ 能够实现一个完整的、生产级的 MCP Tool

---

## 🛠️ Tool 接口详解

### Tool Trait

```rust
#[async_trait]
pub trait Tool: Send + Sync {
    /// 工具名称（全局唯一）
    fn name(&self) -> &str;
    
    /// 工具描述（用于 AI 模型理解）
    fn description(&self) -> &str;
    
    /// 工具的输入参数 schema（JSON Schema）
    fn input_schema(&self) -> Value;
    
    /// 执行工具逻辑
    async fn execute(&self, input: Value) -> Result<Value, ToolError>;
}
```

### ToolError

```rust
#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("Tool '{0}' not found")]
    ToolNotFound(String),
    
    #[error("Invalid input: {0}")]
    InvalidInput(String),
    
    #[error("Execution failed: {0}")]
    ExecutionFailed(String),
    
    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),
}
```

---

## 📚 Tool 实现最佳实践

### 1. 参数验证

```rust
use serde_json::Value;

#[derive(Deserialize)]
struct Input {
    code: String,
    #[serde(default)]
    path: Option<String>,
}

async fn execute(&self, input: Value) -> Result<Value, ToolError> {
    // 反序列化参数
    let args: Input = serde_json::from_value(input)
        .map_err(|e| ToolError::InvalidInput(e.to_string()))?;
    
    // 验证参数
    if args.code.trim().is_empty() {
        return Err(ToolError::InvalidInput("code cannot be empty".to_string()));
    }
    
    // 执行逻辑
    Ok(json!({"result": "ok"}))
}
```

### 2. 错误处理

```rust
async fn execute(&self, input: Value) -> Result<Value, ToolError> {
    match some_operation().await {
        Ok(result) => Ok(result),
        Err(e) => {
            // 记录详细的错误信息
            tracing::error!(error = %e, "Tool execution failed");
            
            // 返回用户友好的错误消息
            Err(ToolError::ExecutionFailed(e.to_string()))
        }
    }
}

async fn some_operation() -> Result<String, Box<dyn std::error::Error>> {
    // 可能抛出多种错误
    let content = tokio::fs::read_to_string("file.txt").await?;
    Ok(content)
}
```

### 3. 资源清理

```rust
use tokio::fs::{self, File};
use tempfile::NamedTempFile;

async fn execute(&self, input: Value) -> Result<Value, ToolError> {
    // 创建临时文件
    let temp_file = NamedTempFile::new()
        .map_err(|e| ToolError::IoError(e))?;
    
    // 写入数据
    fs::write(temp_file.path(), b"data").await
        .map_err(|e| ToolError::IoError(e))?;
    
    // 读取数据
    let content = fs::read_to_string(temp_file.path()).await
        .map_err(|e| ToolError::IoError(e))?;
    
    // temp_file 会在 Drop 时自动删除
    Ok(json!({"result": content}))
}
```

---

## 🔍 实现一个文件读取 Tool

### 目标

实现一个 `read_file` 工具，用于读取文件内容。

### 实现代码

```rust
// src/tools/read_file.rs
use gitai_mcp::tool::{Tool, ToolError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::fs;
use std::path::Path;

#[derive(Deserialize, Serialize)]
struct Input {
    path: String,
}

#[derive(Serialize)]
struct Output {
    content: String,
}

pub struct ReadFileTool;

#[async_trait]
impl Tool for ReadFileTool {
    fn name(&self) -> &str {
        "read_file"
    }

    fn description(&self) -> &str {
        "Reads the contents of a file"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path to the file to read"
                }
            },
            "required": ["path"]
        })
    }

    async fn execute(&self, input: Value) -> Result<Value, ToolError> {
        // 1. 反序列化参数
        let args: Input = serde_json::from_value(input)
            .map_err(|e| ToolError::InvalidInput(e.to_string()))?;

        // 2. 验证路径
        let path = Path::new(&args.path);
        if !path.exists() {
            return Err(ToolError::ExecutionError(
                format!("File not found: {}", args.path)
            ));
        }

        // 3. 读取文件
        let content = fs::read_to_string(&args.path).await
            .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

        // 4. 返回结果
        let output = Output { content };
        Ok(serde_json::to_value(output).unwrap())
    }
}
```

### 测试 Tool

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_read_file() {
        // 创建临时文件
        let temp_file = tempfile::NamedTempFile::new().unwrap();
        let path = temp_file.path().to_str().unwrap();
        
        // 写入测试数据
        fs::write(path, b"hello world").await.unwrap();
        
        // 执行工具
        let tool = ReadFileTool;
        let input = json!({"path": path});
        let result = tool.execute(input).await.unwrap();
        
        // 验证结果
        let output: Output = serde_json::from_value(result).unwrap();
        assert_eq!(output.content, "hello world");
    }
}
```

---

## 🌐 实现一个 HTTP API 调用 Tool

### 目标

实现一个 `http_get` 工具，用于调用 HTTP API。

### 实现代码

```rust
// src/tools/http_get.rs
use gitai_mcp::tool::{Tool, ToolError};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Deserialize)]
struct Input {
    url: String,
    #[serde(default)]
    headers: Option<serde_json::Map<String, Value>>,
}

#[derive(Serialize)]
struct Output {
    status: u16,
    body: String,
    headers: Option<String>,
}

pub struct HttpGetTool {
    client: Client,
}

impl HttpGetTool {
    pub fn new() -> Self {
        Self {
            client: Client::new(),
        }
    }
}

#[async_trait]
impl Tool for HttpGetTool {
    fn name(&self) -> &str {
        "http_get"
    }

    fn description(&self) -> &str {
        "Makes a GET request to the specified URL"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "url": {
                    "type": "string",
                    "description": "URL to request"
                },
                "headers": {
                    "type": "object",
                    "description": "HTTP headers to include"
                }
            },
            "required": ["url"]
        })
    }

    async fn execute(&self, input: Value) -> Result<Value, ToolError> {
        // 1. 反序列化参数
        let args: Input = serde_json::from_value(input)
            .map_err(|e| ToolError::InvalidInput(e.to_string()))?;

        // 2. 构建请求
        let mut request = self.client.get(&args.url);
        
        // 3. 添加 Headers
        if let Some(headers) = args.headers {
            for (key, value) in headers {
                if let Some(str_value) = value.as_str() {
                    request = request.header(key, str_value);
                }
            }
        }

        // 4. 发送请求
        let response = request.send().await
            .map_err(|e| ToolError::ExecutionFailed(e.to_string()))?;

        // 5. 读取响应
        let status = response.status().as_u16();
        let body = response.text().await
            .map_err(|e| ToolError::ExecutionFailed(e.to_string()))?;

        // 6. 返回结果
        let output = Output {
            status,
            body,
            headers: response.headers().get("content-type")
                .and_then(|v| v.to_str().map(|s| s.to_string())),
        };
        Ok(serde_json::to_value(output).unwrap())
    }
}
```

---

## 🔄 Tool 生命周期

### 1. 注册

```rust
let mut server = McpServer::new();
server.register_tool(Arc::new(MyTool));
```

### 2. 发现

客户端发送 `tools/list` 请求：
```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "tools/list",
  "params": {}
}
```

服务器返回工具列表：
```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "tools": [
      {
        "name": "read_file",
        "description": "Reads the contents of a file",
        "inputSchema": {...}
      }
    ]
  }
}
```

### 3. 调用

客户端发送 `tools/call` 请求：
```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "method": "tools/call",
  "params": {
    "name": "read_file",
    "arguments": {
      "path": "/path/to/file"
    }
  }
}
```

服务器执行工具并返回结果：
```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "result": {
    "content": "file contents"
  }
}
```

---

## 🧪 Tool 测试策略

### 单元测试

```rust
#[tokio::test]
async fn test_tool_success() {
    let tool = MyTool;
    let input = json!({"param": "value"});
    let result = tool.execute(input).await.unwrap();
    assert!(result.is_object());
}

#[tokio::test]
async fn test_tool_invalid_input() {
    let tool = MyTool;
    let input = json!({"invalid": "param"});
    let result = tool.execute(input).await;
    assert!(result.is_err());
    assert!(matches!(result.unwrap_err(), ToolError::InvalidInput(_)));
}
```

### 集成测试

```rust
#[tokio::test]
async fn test_tool_with_server() {
    let mut server = McpServer::new();
    server.register_tool(Arc::new(MyTool));
    
    // 发送 tools/list 请求
    let list_request = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list",
        "params": {}
    });
    
    // 发送 tools/call 请求
    let call_request = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "my_tool",
            "arguments": {"param": "value"}
        }
    });
    
    // 验证响应
    // ...
}
```

---

## 🎓 本课知识点总结

### Tool 接口
- ✅ Tool Trait 的定义
- ✅ ToolError 的处理
- ✅ input_schema 的定义

### Tool 实现
- ✅ 参数验证和反序列化
- ✅ 错误处理和资源清理
- ✅ 文件系统集成
- ✅ HTTP API 调用

### Tool 生命周期
- ✅ Tool 的注册
- ✅ Tool 的发现（tools/list）
- ✅ Tool 的调用（tools/call）

### 测试策略
- ✅ 单元测试策略
- ✅ 集成测试策略

---

## 🚀 下一步

在下一课中，我们将学习：
- **第07课: LLM API 调用实战**
  - 如何在 Tool 中调用 LLM API
  - 如何处理流式输出
  - 如何优化 Token 使用

---

**继续学习！** 🎉
