# 第08课: 高级 LLM 功能

> **目标**：掌握 LLM 的高级功能，包括 Function Calling、多模态支持、长上下文管理

---

## 📋 本课目标

完成本课后，你将能够：
- ✅ 掌握 Function Calling 的原理和实现
- ✅ 理解多模态（图片、文件）的处理方式
- ✅ 掌握长上下文的管理和优化
- ✅ 理解 LLM 的缓存策略
- ✅ 能够实现生产级的 LLM 集成

---

## 🤖 Function Calling 基础

### 什么是 Function Calling？

**Function Calling** 是 LLM 的一种能力，允许 LLM：
1. **自动调用函数**：LLM 可以请求调用外部函数
2. **传递参数**：LLM 可以解析函数的参数 schema
3. **处理结果**：LLM 可以根据函数的返回结果生成最终响应

### 应用场景

- **工具调用**：让 LLM 调用外部 API（搜索、查询数据库）
- **数据操作**：让 LLM 读取/写入文件、数据库
- **系统集成**：让 LLM 与其他系统交互

---

## 🔧 Function Calling 实现

### 1. 定义函数 Schema

```rust
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize)]
struct FunctionDefinition {
    name: String,
    description: String,
    parameters: Value,
}

#[derive(Serialize, Deserialize)]
struct Parameters {
    #[serde(rename = "type")]
    param_type: String,
    properties: Value,
    required: Vec<String>,
}

impl FunctionDefinition {
    pub fn read_file() -> Self {
        Self {
            name: "read_file".to_string(),
            description: "Read the contents of a file".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Path to the file to read"
                    }
                },
                "required": ["path"]
            }),
        }
    }
}
```

### 2. 注册函数

```rust
use std::collections::HashMap;

struct FunctionRegistry {
    functions: HashMap<String, FunctionDefinition>,
    handlers: HashMap<String, Box<dyn Fn(Value) -> Result<Value, Box<dyn std::error::Error>>>>,
}

impl FunctionRegistry {
    pub fn new() -> Self {
        Self {
            functions: HashMap::new(),
            handlers: HashMap::new(),
        }
    }
    
    pub fn register<F>(&mut self, def: FunctionDefinition, handler: F)
    where
        F: Fn(Value) -> Result<Value, Box<dyn std::error::Error>> + 'static,
    {
        let name = def.name.clone();
        self.functions.insert(name.clone(), def);
        self.handlers.insert(name, Box::new(handler));
    }
    
    pub fn get_schema(&self) -> Vec<FunctionDefinition> {
        self.functions.values().cloned().collect()
    }
    
    pub async fn call(&self, name: &str, args: Value) -> Result<Value, Box<dyn std::error::Error>> {
        let handler = self.handlers.get(name)
            .ok_or_else(|| format!("Function not found: {}", name))?;
        handler(args)
    }
}
```

### 3. 与 LLM 集成

```rust
#[derive(Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    functions: Option<Vec<FunctionDefinition>>,
}

#[derive(Deserialize)]
struct ToolCall {
    id: String,
    name: String,
    arguments: Value,
}

#[derive(Serialize)]
struct ToolResponse {
    tool_call_id: String,
    role: String,
    content: String,
}

#[derive(Serialize)]
struct AssistantMessage {
    role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_calls: Option<Vec<ToolCall>>,
}

#[derive(Serialize)]
struct Message {
    role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_calls: Option<Vec<ToolCall>>,
}
```

---

## 🖼 多模态支持

### 图片处理

#### 1. 定义图片输入

```rust
#[derive(Serialize)]
struct ImageInput {
    #[serde(rename = "type")]
    image_type: String,
    image_url: String,
    detail: String,
}

#[derive(Serialize)]
struct Message {
    role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image_url: Option<String>,
}
```

#### 2. 调用视觉模型

```rust
async fn call_vision_api(
    client: &Client,
    api_key: &str,
    image_url: &str,
    prompt: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let request = json!({
        "model": "gpt-4-vision-preview",
        "messages": [
            {
                "role": "user",
                "content": prompt,
                "image_url": image_url
            }
        ]
    });
    
    let response = client
        .post("https://api.openai.com/v1/chat/completions")
        .header("Authorization", format!("Bearer {}", api_key))
        .header("Content-Type", "application/json")
        .json(&request)
        .send()
        .await?
        .json::<Value>()
        .await?;
    
    let content = response["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| "Invalid response".to_string())?;
    
    Ok(content.to_string())
}
```

### 文件处理

#### 1. 文件上传

```rust
use reqwest::multipart::Part;

async fn upload_file(
    client: &Client,
    url: &str,
    file_path: &Path,
    token: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let file_bytes = tokio::fs::read(file_path).await?;
    let file_name = file_path.file_name()
        .ok_or_else(|| "Invalid file path".to_string())?
        .to_str()
        .ok_or_else(|| "Invalid file name".to_string())?;
    
    let part = Part::bytes(file_bytes)
        .file_name(file_name)
        .mime_str("application/octet-stream")?;
    
    let response = client
        .post(url)
        .header("Authorization", format!("Bearer {}", token))
        .multipart(part)
        .send()
        .await?;
    
    let url = response.headers().get("location")
        .and_then(|v| v.to_str())
        .ok_or_else(|| "Missing location header".to_string())?;
    
    Ok(url.to_string())
}
```

#### 2. 文件处理 Tool

```rust
#[derive(Deserialize)]
struct AnalyzeImageInput {
    image_url: String,
    prompt: String,
}

pub struct AnalyzeImageTool {
    client: Client,
    api_key: String,
}

#[async_trait]
impl Tool for AnalyzeImageTool {
    fn name(&self) -> &str {
        "analyze_image"
    }

    fn description(&self) -> &str {
        "Analyze an image using vision model"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "image_url": {
                    "type": "string",
                    "description": "URL of the image to analyze"
                },
                "prompt": {
                    "type": "string",
                    "description": "Question about the image"
                }
            },
            "required": ["image_url", "prompt"]
        })
    }

    async fn execute(&self, input: Value) -> Result<Value, ToolError> {
        let args: AnalyzeImageInput = serde_json::from_value(input)
            .map_err(|e| ToolError::InvalidInput(e.to_string()))?;

        let description = call_vision_api(&self.client, &self.api_key, &args.image_url, &args.prompt).await
            .map_err(|e| ToolError::ExecutionFailed(e.to_string()))?;

        Ok(json!({
            "description": description
        }))
    }
}
```

---

## 📚 长上下文管理

### 为什么需要长上下文？

1. **复杂任务**：需要大量上下文信息才能完成
2. **多轮对话**：需要记住之前的历史
3. **代码分析**：需要读取大量代码文件

### 上下文窗口限制

不同模型的上下文窗口：

| 模型 | 上下文窗口 | 最大 Token |
|------|-----------|-----------|
| GPT-3.5 | 16K | 32K |
| GPT-4 | 8K | 32K |
| GPT-4-turbo | 128K | 128K |
| Claude 3 | 200K | 200K |
| Claude 3.5 | 200K | 200K |

### 上下文压缩策略

#### 1. 文本压缩

```rust
use flate2::write::{GzEncoder, Compression};
use std::io::Write;

pub fn compress_text(text: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(text.as_bytes())?;
    Ok(encoder.finish()?)
}

pub fn decompress_text(data: &[u8]) -> Result<String, Box<dyn std::error::Error>> {
    use flate2::read::GzDecoder;
    
    let mut decoder = GzDecoder::new(Vec::new());
    decoder.read_all(data)?;
    
    let text = String::from_utf8(decoder.as_slice())?;
    Ok(text)
}
```

#### 2. 摘要压缩

```rust
pub fn summarize_code(code: &str) -> String {
    // 简单的摘要策略：只保留函数签名
    code.lines()
        .filter(|line| line.starts_with("fn ") || line.starts_with("pub fn "))
        .collect::<Vec<_>>()
        .join("\n")
}
```

#### 3. 分块处理

```rust
pub struct ContextManager {
    max_tokens: usize,
    current_tokens: usize,
}

impl ContextManager {
    pub fn new(max_tokens: usize) -> Self {
        Self {
            max_tokens,
            current_tokens: 0,
        }
    }
    
    pub fn fit(&self, text: &str) -> Vec<String> {
        // 将文本分成多个块，每个块不超过 max_tokens
        let chunks: Vec<&str> = text.split_inclusive(1000).collect();
        let mut result = Vec::new();
        let mut current_tokens = 0;
        
        for chunk in chunks {
            let chunk_tokens = chunk.split_whitespace().count();
            
            if current_tokens + chunk_tokens > self.max_tokens {
                result.push("... (truncated)".to_string());
                break;
            }
            
            result.push(chunk.to_string());
            current_tokens += chunk_tokens;
        }
        
        result
    }
}
```

---

## 🧪 LLM 缓存策略

### 为什么需要缓存？

1. **减少成本**：避免重复的 LLM 调用
2. **提高性能**：缓存可以显著提高响应速度
3. **提高一致性**：相同输入产生相同输出

### 简单的内存缓存

```rust
use std::collections::HashMap;
use tokio::sync::RwLock;

pub struct LlmCache {
    cache: RwLock<HashMap<String, CacheEntry>>,
}

#[derive(Clone)]
struct CacheEntry {
    response: Value,
    timestamp: i64,
    ttl: i64,
}

impl LlmCache {
    pub fn new() -> Self {
        Self {
            cache: RwLock::new(HashMap::new()),
        }
    }
    
    pub async fn get(&self, key: &str) -> Option<Value> {
        let cache = self.cache.read().await;
        cache.get(key).and_then(|entry| {
            let now = chrono::Utc::now().timestamp();
            if now - entry.timestamp > entry.ttl {
                None
            } else {
                Some(entry.response.clone())
            }
        })
    }
    
    pub async fn set(&self, key: &str, response: Value, ttl_secs: i64) {
        let mut cache = self.cache.write().await;
        cache.insert(key.to_string(), CacheEntry {
            response,
            timestamp: chrono::Utc::now().timestamp(),
            ttl: ttl_secs,
        });
    }
}
```

---

## 🔄 Function Calling 完整流程

### 1. 初始化

```rust
let mut registry = FunctionRegistry::new();
registry.register(
    FunctionDefinition::read_file(),
    |args| {
        let path = args["path"].as_str()
            .ok_or_else(|| "Invalid path")?;
        let content = tokio::fs::read_to_string(path).await?;
        Ok(json!({"content": content}))
    },
);
```

### 2. 发送请求

```rust
let request = ChatRequest {
    model: "gpt-4".to_string(),
    messages: vec![
        Message {
            role: "user".to_string(),
            content: Some("Read the file main.rs".to_string()),
            tool_calls: None,
        }
    ],
    functions: Some(registry.get_schema()),
};
```

### 3. 处理函数调用

```rust
// LLM 返回请求调用函数
let response = call_openai_api(&request).await?;

if let Some(tool_calls) = response.get("choices")[0]["message"]["tool_calls"] {
    let mut tool_responses = Vec::new();
    
    for tool_call in tool_calls.as_array().unwrap() {
        let name = tool_call["name"].as_str().unwrap();
        let arguments = tool_call["arguments"].clone();
        
        let result = registry.call(name, arguments).await?;
        
        tool_responses.push(ToolResponse {
            tool_call_id: tool_call["id"].as_str().unwrap().to_string(),
            role: "tool".to_string(),
            content: result.to_string(),
        });
    }
    
    // 发送函数结果回 LLM
    let second_request = ChatRequest {
        model: "gpt-4".to_string(),
        messages: vec![
            Message {
                role: "user".to_string(),
                content: Some("Read the file main.rs".to_string()),
                tool_calls: None,
            },
            AssistantMessage {
                role: "assistant".to_string(),
                content: None,
                tool_calls: Some(vec![
                    ToolCall {
                        id: "call-123".to_string(),
                        name: "read_file".to_string(),
                        arguments: json!({"path": "main.rs"}),
                    }
                ]),
            }.into(),
            Message {
                role: "tool".to_string(),
                content: Some(tool_responses[0].content.clone()),
                tool_calls: None,
            },
        ],
        functions: None,
    };
    
    let final_response = call_openai_api(&second_request).await?;
    println!("{}", final_response);
}
```

---

## 🧪 测试策略

### 1. 单元测试

```rust
#[tokio::test]
async fn test_function_registry() {
    let mut registry = FunctionRegistry::new();
    
    registry.register(
        FunctionDefinition {
            name: "echo".to_string(),
            description: "Echoes back the message".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "message": {
                        "type": "string"
                    }
                },
                "required": ["message"]
            }),
        },
        |args| {
            let message = args["message"].as_str().unwrap();
            Ok(json!({"echo": message}))
        },
    );
    
    let args = json!({"message": "hello"});
    let result = registry.call("echo", args).await.unwrap();
    
    assert_eq!(result["echo"], "hello");
}
```

### 2. 集成测试

```bash
# 测试 Function Calling 端到端
cargo test -p gitai-mcp test_function_calling
```

---

## 🎓 本课知识点总结

### Function Calling
- ✅ Function Calling 的原理和应用场景
- ✅ 函数 Schema 定义
- ✅ Function Registry 实现
- ✅ 与 LLM 集成流程

### 多模态支持
- ✅ 图片输入处理
- ✅ 文件上传和下载
- ✅ 视觉模型 API 调用
- ✅ 多模态 Tool 实现

### 长上下文管理
- ✅ 上下文窗口限制
- ✅ 文本压缩策略
- ✅ 摘要压缩策略
- ✅ 分块处理策略

### 缓存策略
- ✅ 为什么需要缓存
- ✅ 内存缓存实现
- ✅ 缓存过期策略

---

## 🚀 下一步

在下一课中，我们将学习：
- **第09课: GitAI MCP 工具详解**
  - architecture 工具实现
  - mock_scan 工具实现
  - suggest_fix 工具实现

---

**继续学习！** 🎉
