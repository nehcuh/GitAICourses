# 第07课: LLM API 调用实战

> **目标**：掌握如何在 Rust 中调用 LLM API，处理流式输出，优化 Token 使用

---

## 📋 本课目标

完成本课后，你将能够：
- ✅ 掌握 LLM API 的基本使用方式
- ✅ 理解流式输出 (Streaming) 的实现
- ✅ 掌握 Prompt 设计和优化技巧
- ✅ 理解 Token 计费和优化策略
- ✅ 能够在 MCP Tool 中集成 LLM API

---

## 🤖 LLM API 基础

### 常用 API 提供商

| 提供商 | API | 特点 |
|--------|-----|------|
| OpenAI | Chat Completions API | 流式输出、Function Calling |
| Anthropic | Claude API | 长上下文、流式输出 |
| Azure OpenAI | Chat Completions API | 企业级、与 Azure 集成 |
| Ollama | OpenAI 兼容 API | 本地部署、隐私 |

### API 调用流程

```bash
1. 准备 Prompt 和参数
   ↓
2. 调用 LLM API
   ↓
3. 处理响应（流式或一次性）
   ↓
4. 解析和使用结果
```

---

## 🔧 Rust LLM API 客户端

### 使用 reqwest 调用 API

```rust
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<Message>,
    #[serde(default = "false")]
    stream: bool,
}

#[derive(Serialize)]
struct Message {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct ChatResponse {
    id: String,
    choices: Vec<Choice>,
    usage: Usage,
}

#[derive(Deserialize)]
struct Choice {
    message: ResponseMessage,
}

#[derive(Deserialize)]
struct ResponseMessage {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct Usage {
    prompt_tokens: u32,
    completion_tokens: u32,
    total_tokens: u32,
}

async fn call_openai_api(client: &Client, api_key: &str, messages: Vec<Message>) -> Result<ChatResponse, Box<dyn std::error::Error>> {
    let request = ChatRequest {
        model: "gpt-4".to_string(),
        messages,
        stream: false,
    };
    
    let response = client
        .post("https://api.openai.com/v1/chat/completions")
        .header("Authorization", format!("Bearer {}", api_key))
        .header("Content-Type", "application/json")
        .json(&request)
        .send()
        .await?
        .json::<ChatResponse>()
        .await?;
    
    Ok(response)
}
```

---

## 🌊 流式输出 (Streaming)

### 为什么需要流式输出？

1. **用户体验**：实时生成内容，不用等待完整响应
2. **成本优化**：可以提前停止生成，节省 Token
3. **交互性**：在生成过程中可以交互

### 实现流式输出

```rust
use futures_util::stream::{self, StreamExt};

async fn call_openai_streaming(
    client: &Client,
    api_key: &str,
    messages: Vec<Message>,
) -> Result<impl Stream<Item = String>, Box<dyn std::error::Error>> {
    let request = ChatRequest {
        model: "gpt-4".to_string(),
        messages,
        stream: true,
    };
    
    let response = client
        .post("https://api.openai.com/v1/chat/completions")
        .header("Authorization", format!("Bearer {}", api_key))
        .header("Content-Type", "application/json")
        .json(&request)
        .send()
        .await?
        .bytes_stream()
        .await?;
    
    let mut buffer = Vec::new();
    
    let stream = response.filter_map(|chunk| {
        // 解析 SSE 数据
        let text = String::from_utf8_lossy(&buffer);
        buffer.extend_from_slice(&chunk);
        
        // 提取 JSON 对象
        let mut lines = text.lines();
        if let Some(last_line) = lines.next_back() {
            // 处理完整的 JSON 对象
            if last_line.starts_with("data: ") {
                let data = &last_line[6..];
                if let Ok(json) = serde_json::from_str::<Value>(data) {
                    return Some(json);
                }
            }
        }
        
        None
    });
    
    // 解析 delta 内容
    let content_stream = stream.filter_map(|json| {
        json.get("choices")
            .and_then(|choices| choices.as_array())
            .and_then(|choices| choices.first())
            .and_then(|choice| choice.get("delta"))
            .and_then(|delta| delta.get("content"))
            .and_then(|content| content.as_str())
            .map(|s| s.to_string())
    });
    
    Ok(content_stream)
}
```

---

## 💡 Prompt 设计和优化

### Prompt 设计原则

1. **清晰明确**：清楚说明任务和期望
2. **上下文完整**：提供足够的背景信息
3. **格式规范**：使用结构化的输出格式
4. **示例驱动**：提供输入输出示例

### Prompt 模板

```rust
pub struct PromptTemplate {
    system_prompt: String,
    user_prompt_template: String,
}

impl PromptTemplate {
    pub fn new() -> Self {
        Self {
            system_prompt: "You are a helpful assistant.".to_string(),
            user_prompt_template: "Please help with the following:\n\n{{input}}".to_string(),
        }
    }
    
    pub fn render(&self, input: &str) -> String {
        let user_prompt = self.user_prompt_template.replace("{{input}}", input);
        format!("{}\n\n{}", self.system_prompt, user_prompt)
    }
}
```

### 动态 Prompt 生成

```rust
use handlebars::{Handlebars, Template};

pub struct PromptBuilder {
    handlebars: Handlebars,
    system_template: String,
    user_template: String,
}

impl PromptBuilder {
    pub fn new() -> Self {
        let mut handlebars = Handlebars::new();
        handlebars.register_template("system", &self.system_template).unwrap();
        handlebars.register_template("user", &self.user_template).unwrap();
        
        Self {
            handlebars,
            system_template: "{{role}}\n{{instruction}}".to_string(),
            user_template: "{{task}}\n\nContext:\n{{context}}".to_string(),
        }
    }
    
    pub fn build_system_prompt(&self, role: &str, instruction: &str) -> Result<String, Box<dyn std::error::Error>> {
        let data = json!({
            "role": role,
            "instruction": instruction
        });
        
        let prompt = self.handlebars.render("system", &data)?;
        Ok(prompt)
    }
    
    pub fn build_user_prompt(&self, task: &str, context: &str) -> Result<String, Box<dyn std::error::Error>> {
        let data = json!({
            "task": task,
            "context": context
        });
        
        let prompt = self.handlebars.render("user", &data)?;
        Ok(prompt)
    }
}
```

---

## 🎯 Token 计费和优化

### Token 计算

```rust
pub fn count_tokens(text: &str) -> usize {
    // 简单估算：英文单词数约等于 Token 数
    // 精确计算：使用 tiktoken 或分词器
    text.split_whitespace().count()
}

pub fn estimate_prompt_tokens(messages: &[Message]) -> usize {
    messages.iter()
        .map(|msg| count_tokens(&msg.content))
        .sum()
}
```

### Token 优化策略

1. **缩短 Prompt**：删除冗余的上下文
2. **使用简短的语言**：英语通常比中文更省 Token
3. **限制输出长度**：设置 `max_tokens` 参数
4. **使用结构化输出**：减少对话轮次
5. **批量处理**：一次处理多个任务

---

## 🚀 在 MCP Tool 中集成 LLM API

### 目标

实现一个 `llm_chat` Tool，用于调用 LLM API。

### 实现

```rust
// src/tools/llm_chat.rs
use gitai_mcp::tool::{Tool, ToolError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use reqwest::Client;

#[derive(Deserialize)]
struct Input {
    model: String,
    message: String,
    #[serde(default = "gpt-4")]
    fallback_model: String,
    #[serde(default = "false")]
    stream: bool,
}

pub struct LlmChatTool {
    client: Client,
    api_key: Option<String>,
}

impl LlmChatTool {
    pub fn new() -> Self {
        Self {
            client: Client::new(),
            api_key: std::env::var("OPENAI_API_KEY").ok(),
        }
    }
}

#[async_trait]
impl Tool for LlmChatTool {
    fn name(&self) -> &str {
        "llm_chat"
    }

    fn description(&self) -> &str {
        "Chat with an LLM model (OpenAI, Anthropic, etc)"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "model": {
                    "type": "string",
                    "description": "Model to use (e.g., gpt-4, claude-3-opus)"
                },
                "message": {
                    "type": "string",
                    "description": "Message to send to the model"
                },
                "stream": {
                    "type": "boolean",
                    "description": "Whether to use streaming"
                }
            },
            "required": ["message"]
        })
    }

    async fn execute(&self, input: Value) -> Result<Value, ToolError> {
        // 1. 反序列化输入
        let args: Input = serde_json::from_value(input)
            .map_err(|e| ToolError::InvalidInput(e.to_string()))?;

        // 2. 检查 API Key
        let api_key = self.api_key.as_ref()
            .ok_or_else(|| ToolError::ExecutionFailed(
                "OPENAI_API_KEY not set".to_string()
            ))?;

        // 3. 构建请求
        let messages = vec![
            Message {
                role: "user".to_string(),
                content: args.message,
            }
        ];

        // 4. 调用 API
        let response = if args.stream {
            // 流式调用
            self.call_streaming(api_key, &args.model, messages).await?
        } else {
            // 一次性调用
            self.call_once(api_key, &args.model, messages).await?
        };

        Ok(serde_json::to_value(response).unwrap())
    }
    
    async fn call_once(&self, api_key: &str, model: &str, messages: Vec<Message>) -> Result<Value, reqwest::Error> {
        let request = json!({
            "model": model,
            "messages": messages,
            "stream": false
        });
        
        let response = self.client
            .post("https://api.openai.com/v1/chat/completions")
            .header("Authorization", format!("Bearer {}", api_key))
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .await?
            .json::<Value>()
            .await?;
        
        Ok(response)
    }
    
    async fn call_streaming(&self, api_key: &str, model: &str, messages: Vec<Message>) -> Result<Value, Box<dyn std::error::Error>> {
        // 实现流式调用（参考上面的示例）
        // 这里为了简化，我们返回一次性响应
        Ok(self.call_once(api_key, model, messages).await?)
    }
}
```

---

## 🧪 测试 LLM Tool

### 单元测试

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_llm_chat_tool() {
        let tool = LlmChatTool::new();
        
        // Mock API Key
        std::env::set_var("OPENAI_API_KEY", "test-key");
        
        // 测试（需要真实的 API Key）
        let input = json!({
            "model": "gpt-4",
            "message": "Hello!"
        });
        
        // 实际测试需要真实的 API Key
        // let result = tool.execute(input).await;
        // assert!(result.is_ok());
    }
}
```

---

## 🎓 本课知识点总结

### LLM API 基础
- ✅ 常用 API 提供商和特点
- ✅ API 调用流程
- ✅ Rust 客户端实现

### 流式输出
- ✅ 流式输出的重要性
- ✅ SSE 流式输出实现
- ✅ 流式输出处理

### Prompt 设计
- ✅ Prompt 设计原则
- ✅ Prompt 模板使用
- ✅ 动态 Prompt 生成

### Token 优化
- ✅ Token 计算方法
- ✅ Token 优化策略
- ✅ 成本控制技巧

### MCP Tool 集成
- ✅ 在 Tool 中集成 LLM API
- ✅ 参数验证和错误处理
- ✅ 流式输出集成

---

## 🚀 下一步

在下一课中，我们将学习：
- **第08课: 高级 LLM 功能**
  - Function Calling
  - 多模态支持（图片、文件）
  - 长上下文管理

---

**继续学习！** 🎉
