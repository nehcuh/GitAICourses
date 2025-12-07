# 第01课：异步编程与MCP协议测试实践 v1.0

[元信息]
- **课时**: 90分钟
- **目标**: 掌握Rust异步编程核心概念，理解MCP协议实现，学会编写可测试的异步代码
- **难度**: ⭐⭐⭐☆☆（中级）
- **版本**: v1.0 (2024-12-05)
- **作者**: 胡琛
- **课程目标**: 通过MCP协议实现案例，深入理解Rust异步编程的Pin、Context等核心概念，掌握单元测试最佳实践

---

## 🗺️ 课程脑图

```mermaid
mindmap
  root((异步编程与MCP协议测试))
    核心概念
      Future与Poll
      Pin<&mut Self>
      Context与Waker
    实战案例
      MCP协议实现
        JSON-RPC消息
        Stdio传输层
      Mock测试设计
        TestTransport
        MockIO模拟
    测试策略
      单元测试覆盖
        正常路径测试
        错误路径测试
        边界条件测试
      集成测试
        读写往返测试
        多消息处理
    最佳实践
      依赖注入
      可测试设计
      错误处理
```

---

## 📋 课程概述

### 本课要解决的问题

**核心问题**: 如何编写可测试、健壮的异步Rust代码？

在实现MCP（Model Context Protocol）协议时，我们面临以下挑战：

- 🤔 **异步复杂性**: Rust的`Future`、`Pin`、`Context`等概念难以直观理解
- 🤔 **测试困难**: 异步代码依赖外部IO（stdin/stdout），难以编写单元测试
- 🤔 **错误处理**: 需要处理各种边界情况（EOF、无效JSON、IO错误等）
- 🤔 **协议健壮性**: 确保MCP协议实现能正确处理各种消息格式

**真实案例**: gitai-mcp项目中的`transport.rs`模块，需要实现基于stdio的JSON-RPC消息传输，并确保代码可测试、健壮。

### 学习目标

完成本课后，你将能够：

**知识层面**（Know）：
- ✅ 理解Rust异步编程的核心概念：`Future`、`Poll`、`Pin`、`Context`
- ✅ 掌握MCP协议的基本原理和JSON-RPC消息格式
- ✅ 理解依赖注入和可测试设计的重要性

**技能层面**（Do）：
- ✅ 编写可测试的异步Rust代码
- ✅ 使用Mock对象模拟外部依赖
- ✅ 设计全面的单元测试覆盖正常/错误路径
- ✅ 实现基于stdio的异步消息传输

**态度层面**（Be）：
- ✅ 养成"测试先行"的编程习惯
- ✅ 重视代码的可测试性和模块化设计
- ✅ 深入理解而不仅仅是使用异步API

### 课程路线图

```mermaid
gantt
    title 第01课学习路径（预计90分钟）
    dateFormat  mm
    axisFormat %M分钟
    
    section 理论学习
    Part 1: 异步编程核心概念 :a1, 00, 20m
    Part 2: MCP协议与实现 :a2, after a1, 15m
    
    section 实践编码
    Part 3: 可测试设计模式 :b1, after a2, 25m
    Part 4: 测试策略与实践 :b2, after b1, 20m
    
    section 总结
    Part 5: 最佳实践总结 :c1, after b2, 10m
```

**预计学习时间**: 90分钟

### 本课特色

1. **🎯 场景驱动**: 以真实的MCP协议实现为案例，解决实际问题
2. **📊 可视化教学**: 使用图表直观展示异步编程概念
3. **🧪 测试导向**: 强调可测试设计和单元测试实践
4. **🔄 互动学习**: 包含思考题和代码实践环节

---

## ✅ 课前检查清单

### 必备知识
在开始本课之前，请确认你已掌握：
- [ ] Rust基础语法（3个月以上经验）
- [ ] 基本的异步编程概念（async/await）
- [ ] 单元测试的基本概念
- [ ] JSON格式和RPC协议基础

### 环境配置
- [ ] Rust开发环境（1.70+版本）
- [ ] 文本编辑器或IDE（VSCode/RustRover等）
- [ ] 已克隆gitai-mcp项目代码

### 快速验证
运行以下命令，确保环境正常：
```bash
cd gitai-mcp
cargo test -- --nocapture
```

---

## 🎯 学习进度追踪

在学习过程中，勾选已完成的部分：

- [ ] **Part 1**: 异步编程核心概念解析（20分钟）
- [ ] **Part 2**: MCP协议实现分析（15分钟）
- [ ] **Part 3**: 可测试设计模式（25分钟）
  - [ ] 理解依赖注入
  - [ ] 掌握Mock对象设计
  - [ ] 学习Builder模式应用
- [ ] **Part 4**: 测试策略与实践（20分钟）
  - [ ] 正常路径测试
  - [ ] 错误路径测试
  - [ ] 边界条件测试
- [ ] **Part 5**: 最佳实践总结（10分钟）
- [ ] **课后作业**: 完成3个实践练习

**完成后你将获得**: 🏆 **GitAI MCP异步编程认证**

---

## Part 1: 异步编程核心概念解析（20分钟）

### 1.1 Future与Poll：异步的状态机

在Rust中，异步操作通过`Future` trait实现：

```rust
trait Future {
    type Output;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output>;
}
```

**工作流程**:
```mermaid
flowchart TD
    A[创建Future] --> B[执行器调用poll]
    B --> C{操作就绪?}
    C -->|是| D[返回Ready<br/>包含结果]
    C -->|否| E[注册Waker<br/>返回Pending]
    E --> F[事件发生]
    F --> G[Waker唤醒执行器]
    G --> B
```

### 1.2 Pin<&mut Self>：为什么需要固定？

**问题**: 异步操作中，Future经常是**自引用结构体**（包含指向自身字段的指针）。如果Future在内存中移动，这些指针会失效。

**示例**:
```rust
struct SelfReferential {
    data: String,
    pointer_to_data: *const String,  // 指向自身字段
}

// 如果结构体移动，pointer_to_data指向错误位置！
```

**解决方案**: `Pin`保证对象在内存中**不会移动**，但允许修改内容。

```mermaid
graph LR
    subgraph "没有Pin（危险）"
        A1[结构体在地址0x100] --> A2[移动后地址0x200]
        A2 --> A3[指针失效!]
    end
    
    subgraph "使用Pin（安全）"
        B1[结构体被Pin固定] --> B2[无法移动]
        B2 --> B3[指针始终有效]
    end
```

### 1.3 Context与Waker：异步的协调者

`Context`包含`Waker`，用于在Future准备好时通知执行器：

```rust
// 在poll方法中的典型使用
fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
    if operation_completed {
        Poll::Ready(result)
    } else {
        // 注册waker，等待事件
        self.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}
```

---

### 🤔 思考题 1.1

<details>
<summary>💡 为什么异步Future需要Pin，而同步函数不需要？（点击查看答案）</summary>

**问题分析**:
同步函数调用是即时完成的，函数帧在栈上创建、执行、销毁，不存在自引用问题。而异步Future可能在不同时间点被多次poll，需要在内存中保持状态。

**答案**:
异步Future经常是**状态机**，可能包含指向自身状态的自引用指针。如果Future在await点之间被移动，这些指针会失效，导致未定义行为。`Pin`通过类型系统保证Future不会被意外移动。

**延伸**:
这是Rust所有权系统的延伸应用——不仅管理内存生命周期，还管理内存位置稳定性。

</details>

---

## Part 2: MCP协议实现分析（15分钟）

### 2.1 MCP协议概述

MCP（Model Context Protocol）是基于JSON-RPC 2.0的协议，用于AI模型与工具之间的通信。

**消息格式**:
```json
// 请求
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}

// 响应
{"jsonrpc":"2.0","id":1,"result":{"capabilities":{}}}

// 通知（无ID）
{"jsonrpc":"2.0","method":"progress","params":{"percentage":50}}
```

### 2.2 gitai-mcp项目结构

```mermaid
graph TB
    subgraph "gitai-mcp/src"
        A[protocol.rs<br/>协议消息定义]
        B[transport.rs<br/>Stdio传输层]
        C[error.rs<br/>错误处理]
    end
    
    subgraph "依赖关系"
        A --> B
        C --> B
        B --> D[外部: tokio, serde_json]
    end
    
    style A fill:#FFE4B5
    style B fill:#90EE90
    style C fill:#E1FFE4
```

### 2.3 StdioTransport设计

`StdioTransport`负责通过标准输入/输出传输JSON-RPC消息：

```rust
pub struct StdioTransport {
    reader: BufReader<tokio::io::Stdin>,  // 缓冲读取stdin
    writer: tokio::io::Stdout,            // 写入stdout
}

impl StdioTransport {
    pub async fn read_message(&mut self) -> Result<Message> {
        let mut line = String::new();
        self.reader.read_line(&mut line).await?;  // 读取一行
        let line = line.trim();
        serde_json::from_str(line)  // 解析JSON
    }
    
    pub async fn write_message(&mut self, message: &Message) -> Result<()> {
        let json = serde_json::to_string(message)?;
        self.writer.write_all(json.as_bytes()).await?;
        self.writer.write_all(b"\n").await?;
        self.writer.flush().await?;
        Ok(())
    }
}
```

---

### 🤔 思考题 2.1

<details>
<summary>💡 为什么MCP使用JSON Lines格式（每行一个JSON）？（点击查看答案）</summary>

**问题分析**:
JSON Lines格式与`read_line()`方法天然契合，简化了消息边界检测。

**答案**:
1. **简单性**: `read_line()`自动处理消息边界（换行符）
2. **流式处理**: 可以边读取边处理，适合大消息
3. **错误隔离**: 一行解析失败不影响其他行
4. **调试友好**: 人类可读，易于日志记录

**延伸**:
这种格式在日志处理、数据流传输中很常见，如`ndjson`（Newline Delimited JSON）。

</details>

---

## Part 3: 可测试设计模式（25分钟）

### 3.1 问题：为什么直接测试StdioTransport困难？

```rust
// 直接测试的问题
#[tokio::test]
async fn test_direct() {
    let mut transport = StdioTransport::new();
    // ❌ 无法控制stdin输入
    // ❌ 无法捕获stdout输出
    // ❌ 无法模拟IO错误
    let result = transport.read_message().await;
}
```

**测试困境**:
| 测试需求 | 直接测试 | 理想测试 |
|---------|---------|---------|
| 控制输入 | 困难（需管道） | 简单（直接设置） |
| 验证输出 | 困难（需重定向） | 简单（直接获取） |
| 模拟错误 | 几乎不可能 | 简单（设置标志） |
| 测试速度 | 慢（系统调用） | 快（内存操作） |

### 3.2 解决方案：依赖注入与Mock对象

**核心思想**: 将外部依赖抽象为trait，测试时注入Mock实现。

```mermaid
flowchart TD
    A[生产代码] --> B[依赖具体实现<br/>tokio::io::Stdin]
    C[测试代码] --> D[依赖Mock实现<br/>MockIO]
    
    subgraph "抽象层"
        E[Transport Trait]
    end
    
    B --> E
    D --> E
    A --> E
    C --> E
```

### 3.3 MockIO设计实现

```rust
// 模拟IO结构
struct MockIO {
    input: Vec<u8>,           // 模拟输入数据
    output: Vec<u8>,          // 捕获输出数据
    read_pos: usize,          // 当前读取位置
    should_fail_read: bool,   // 模拟读取失败
    should_fail_write: bool,  // 模拟写入失败
}

// 实现AsyncRead trait
impl AsyncRead for MockIO {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        if self.should_fail_read {
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::Other,
                "Mock read failure",
            )));
        }
        
        if self.read_pos >= self.input.len() {
            Poll::Ready(Ok(()))  // EOF
        } else {
            // 模拟数据读取
            let remaining = &self.input[self.read_pos..];
            let to_copy = remaining.len().min(buf.remaining());
            buf.put_slice(&remaining[..to_copy]);
            self.read_pos += to_copy;
            Poll::Ready(Ok(()))
        }
    }
}
```

### 3.4 Builder模式应用

使用Builder模式配置Mock对象：

```rust
impl MockIO {
    fn new(input: &str) -> Self {
        Self { /* 初始化 */ }
    }
    
    // Builder方法：返回修改后的新实例
    fn with_read_failure(mut self) -> Self {
        self.should_fail_read = true;
        self  // 返回self，支持链式调用
    }
    
    fn with_write_failure(mut self) -> Self {
        self.should_fail_write = true;
        self
    }
}

// 使用示例
let mock = MockIO::new("test\n")
    .with_read_failure()
    .with_write_failure();
```

### 3.5 TestTransport包装器

创建专门的测试包装器，复用业务逻辑：

```rust
struct TestTransport {
    reader: BufReader<MockIO>,
    writer: MockIO,
}

impl TestTransport {
    fn new(input: &str) -> Self {
        let mock_io = MockIO::new(input);
        Self {
            reader: BufReader::new(mock_io),
            writer: MockIO::new(""),
        }
    }
    
    // 复用StdioTransport的业务逻辑
    async fn read_message(&mut self) -> Result<Message> {
        let mut line = String::new();
        self.reader.read_line(&mut line).await?;
        // ... 相同解析逻辑
    }
}
```

---

### 🤔 思考题 3.1

<details>
<summary>💡 为什么使用Builder模式而不是直接修改字段？（点击查看答案）</summary>

**问题分析**:
两种方式都能修改对象状态，但有不同的设计考量。

**答案**:
| 方式 | 优点 | 缺点 |
|------|------|------|
| **Builder模式** | 1. 不可变设计，更函数式<br>2. 支持链式调用<br>3. 明确返回新实例 | 1. 轻微性能开销（复制）<br>2. 代码稍多 |
| **直接修改** | 1. 性能最优<br>2. 代码简洁 | 1. 可变状态，难推理<br>2. 可能破坏不变量 |

**选择Builder模式的原因**:
1. **测试友好**: 每个测试用例有独立配置
2. **明确性**: `with_*`方法名明确表达意图
3. **安全**: 避免测试间状态污染

</details>

---

## Part 4: 测试策略与实践（20分钟）

### 4.1 测试金字塔：全面的测试覆盖

```mermaid
graph TD
    A[🎯 测试金字塔]
    
    B[10%<br/>端到端测试] --> C[20%<br/>集成测试]
    C --> D[70%<br/>单元测试]
    
    style D fill:#90EE90
    style C fill:#FFE4B5
    style B fill:#E1FFE4
```

### 4.2 单元测试分类

#### 4.2.1 正常路径测试（Happy Path）

测试正常情况下的功能：

```rust
#[tokio::test]
async fn test_read_valid_request() {
    // 准备精确输入
    let input = r#"{"jsonrpc":"2.0","id":1,"method":"test"}\n"#;
    let mut transport = TestTransport::new(input);
    
    // 执行测试
    let result = transport.read_message().await;
    
    // 验证结果
    assert!(result.is_ok());
    let message = result.unwrap();
    assert!(message.is_request());
    assert_eq!(message.method(), Some("test"));
}
```

#### 4.2.2 错误路径测试（Error Path）

测试各种错误情况：

```rust
#[tokio::test]
async fn test_read_invalid_json() {
    // 测试无效JSON
    let input = r#"{"jsonrpc":"2.0","id":1,"method":"test""#; // 缺少闭合括号
    let mut transport = TestTransport::new(&format!("{}\n", input));
    
    let result = transport.read_message().await;
    assert!(result.is_err());
    
    let error = result.unwrap_err();
    assert!(matches!(error, McpError::ParseError(_)));
}
```

#### 4.2.3 边界条件测试（Edge Cases）

测试边界情况：

```rust
#[tokio::test]
async fn test_read_eof() {
    // 测试EOF
    let mut transport = TestTransport::new("");
    
    let result = transport.read_message().await;
    assert!(result.is_err());
    
    let error = result.unwrap_err();
    assert!(matches!(error, McpError::IoError(msg) 
        if msg.contains("Unexpected EOF")));
}
```

### 4.3 测试统计：gitai-mcp的测试覆盖

| 测试类型 | 数量 | 覆盖率 |
|---------|------|--------|
| 正常路径 | 8个 | 核心功能100% |
| 错误路径 | 6个 | 主要错误情况 |
| 边界条件 | 4个 | 关键边界 |
| 集成测试 | 2个 | 组件交互 |

### 4.4 集成测试示例

测试读写往返（roundtrip）：

```rust
#[tokio::test]
async fn test_read_write_roundtrip() {
    // 创建原始消息
    let original_request = Request::new(42, "roundtrip_test")
        .with_params(json!({"data": "test_data"}));
    let original_message = Message::Request(original_request);
    
    // 写入消息
    let mut transport = TestTransport::new("");
    transport.write_message(&original_message).await.unwrap();
    
    // 读取并验证
    let output = transport.get_output();
    let mut read_transport = TestTransport::new(&output);
    let read_message = read_transport.read_message().await.unwrap();
    
    assert!(read_message.is_request());
    assert_eq!(read_message.method(), Some("roundtrip_test"));
}
```

---

### 🤔 思考题 4.1

<details>
<summary>💡 为什么需要测试错误路径？正常功能正确不就行了吗？（点击查看答案）</summary>

**问题分析**:
很多开发者只测试"快乐路径"，忽略错误处理，导致生产环境不稳定。

**答案**:
错误路径测试的重要性：

1. **可靠性**: 确保系统在异常情况下仍能优雅处理
2. **安全性**: 防止错误导致安全漏洞（如panic、内存泄漏）
3. **可维护性**: 错误处理代码也需要测试，否则可能引入bug
4. **用户体验**: 友好的错误信息提升用户体验

**真实案例**:
gitai-mcp测试了：EOF、无效JSON、空行、IO错误等，确保协议实现健壮。

</details>

---

## Part 5: 最佳实践总结（10分钟）

### 5.1 异步编程最佳实践

| 实践 | 说明 | 示例 |
|------|------|------|
| **理解Pin** | 不要害怕Pin，理解其保护自引用的本质 | `Pin<&mut Self>` |
| **合理使用Context** | 在需要等待时注册waker | `cx.waker().clone()` |
| **避免阻塞** | 异步函数中不要阻塞线程 | 使用`tokio::time::sleep` |
| **错误处理** | 使用`thiserror`或`anyhow`管理错误 | 定义清晰的错误类型 |

### 5.2 可测试设计最佳实践

| 实践 | 说明 | 在gitai-mcp中的应用 |
|------|------|-------------------|
| **依赖注入** | 通过trait抽象外部依赖 | `MockIO`实现`AsyncRead` |
| **单一职责** | 每个类/函数只做一件事 | `protocol.rs`只定义消息 |
| **接口隔离** | 定义最小化的接口 | 只暴露必要的方法 |
| **Builder模式** | 用于配置复杂对象 | `MockIO::with_*`方法 |

### 5.3 测试最佳实践

| 实践 | 说明 | 示例 |
|------|------|------|
| **测试分类** | 区分正常/错误/边界测试 | 见Part 4.2 |
| **测试命名** | 描述测试意图 | `test_read_valid_request` |
| **断言明确** | 使用具体的断言信息 | `assert_eq!(result, expected)` |
| **测试隔离** | 测试间不共享状态 | 每个测试创建新实例 |

### 5.4 关键收获

```mermaid
graph LR
    A[深入理解异步] --> B[掌握Pin/Context]
    B --> C[实现可测试代码]
    C --> D[设计全面测试]
    D --> E[构建健壮系统]
    
    style A fill:#FFE4B5
    style E fill:#90EE90
```

1. **🎓 概念层面**: 真正理解`Pin`、`Context`等异步核心概念
2. **🛠️ 技能层面**: 掌握可测试设计和Mock对象创建
3. **🧪 实践层面**: 学会编写全面的单元测试
4. **🚀 工程层面**: 构建健壮、可维护的异步系统

---

## 📚 附录 A：完整代码参考

<details>
<summary>📁 transport.rs 测试模块完整代码</summary>

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Message, Request, Response, Notification};
    use serde_json::json;
    use tokio::io::{AsyncRead, AsyncWrite};
    use std::pin::Pin;
    use std::task::{Context, Poll};

    // 用于测试的模拟 IO 结构
    struct MockIO {
        input: Vec<u8>,
        output: Vec<u8>,
        read_pos: usize,
        should_fail_read: bool,
        should_fail_write: bool,
    }

    impl MockIO {
        fn new(input: &str) -> Self {
            Self {
                input: input.as_bytes().to_vec(),
                output: Vec::new(),
                read_pos: 0,
                should_fail_read: false,
                should_fail_write: false,
            }
        }

        fn with_read_failure(mut self) -> Self {
            self.should_fail_read = true;
            self
        }

        fn with_write_failure(mut self) -> Self {
            self.should_fail_write = true;
            self
        }

        fn get_output(&self) -> String {
            String::from_utf8(self.output.clone()).unwrap()
        }
    }

    impl AsyncRead for MockIO {
        fn poll_read(
            mut self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> Poll<std::io::Result<()>> {
            if self.should_fail_read {
                return Poll::Ready(Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "Mock read failure",
                )));
            }

            if self.read_pos >= self.input.len() {
                // EOF
                Poll::Ready(Ok(()))
            } else {
                let remaining = &self.input[self.read_pos..];
                let to_copy = std::cmp::min(remaining.len(), buf.remaining());
                buf.put_slice(&remaining[..to_copy]);
                self.read_pos += to_copy;
                Poll::Ready(Ok(()))
            }
        }
    }

    impl AsyncWrite for MockIO {
        fn poll_write(
            mut self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<std::io::Result<usize>> {
            if self.should_fail_write {
                return Poll::Ready(Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "Mock write failure",
                )));
            }

            self.output.extend_from_slice(buf);
            Poll::Ready(Ok(buf.len()))
        }

        fn poll_flush(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
        ) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
        ) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    // 用于测试的传输层包装器
    struct TestTransport {
        reader: BufReader<MockIO>,
        writer: MockIO,
    }

    impl TestTransport {
        fn new(input: &str) -> Self {
            let mock_io = MockIO::new(input);
            Self {
                reader: BufReader::new(mock_io),
                writer: MockIO::new(""),
            }
        }

        fn with_read_failure(mut self) -> Self {
            let mock_io = self.reader.into_inner().with_read_failure();
            self.reader = BufReader::new(mock_io);
            self
        }

        fn with_write_failure(mut self) -> Self {
            self.writer = self.writer.with_write_failure();
            self
        }

        async fn read_message(&mut self) -> Result<Message> {
            let mut line = String::new();
            let bytes_read = self
                .reader
                .read_line(&mut line)
                .await
                .map_err(|e| McpError::IoError(format!("Failed to read line: {}", e)))?;

            if bytes_read == 0 {
                return Err(McpError::IoError("Unexpected EOF".to_string()));
            }

            let line = line.trim();
            serde_json::from_str(line)
                .map_err(|e| McpError::ParseError(format!("Failed to parse JSON: {}", e)))
        }

        async fn write_message(&mut self, message: &Message) -> Result<()> {
            let json = serde_json::to_string(message)
                .map_err(|e| McpError::SerializationError(format!("Failed to serialize: {}", e)))?;

            self.writer
                .write_all(json.as_bytes())
                .await
                .map_err(|e| McpError::IoError(format!("Failed to write: {}", e)))?;

            self.writer
                .write_all(b"\n")
                .await
                .map_err(|e| McpError::IoError(format!("Failed to write newline: {}", e)))?;

            self.writer
                .flush()
                .await
                .map_err(|e| McpError::IoError(format!("Failed to flush: {}", e)))?;

            Ok(())
        }

        fn get_output(&self) -> String {
            self.writer.get_output()
        }
    }

    // 测试用例（部分示例）
    #[tokio::test]
    async fn test_read_valid_request() {
        let input = r#"{"jsonrpc":"2.0","id":1,"method":"test"}"#;
        let mut transport = TestTransport::new(&format!("{}\n", input));

        let result = transport.read_message().await;
        assert!(result.is_ok());

        let message = result.unwrap();
        assert!(message.is_request());
        assert_eq!(message.method(), Some("test"));
    }

    #[tokio::test]
    async fn test_read_eof() {
        let mut transport = TestTransport::new("");

        let result = transport.read_message().await;
        assert!(result.is_err());

        let error = result.unwrap_err();
        assert!(matches!(error, McpError::IoError(msg) if msg.contains("Unexpected EOF")));
    }

    #[tokio::test]
    async fn test_write_request() {
        let request = Request::new(1, "test_method")
            .with_params(json!({"param": "value"}));
        let message = Message::Request(request);

        let mut transport = TestTransport::new("");
        let result = transport.write_message(&message).await;

        assert!(result.is_ok());

        let output = transport.get_output();
        assert!(output.contains("\"method\":\"test_method\""));
        assert!(output.contains("\"param\":\"value\""));
        assert!(output.ends_with("\n"));
    }
}
```
</details>

---

## 📚 附录 B：教学指南

### 教师注意事项

1. **重点难点**:
   - `Pin<&mut Self>`的概念理解
   - Mock对象的设计思路
   - 测试分类的策略

2. **常见问题**:
   - 学生可能困惑为什么需要`into_inner()`
   - Builder模式 vs 直接修改的选择
   - 测试覆盖度的把握

3. **扩展活动**:
   - 让学生实现更多错误情况的测试
   - 尝试不同的Mock设计模式
   - 对比其他异步运行时（async-std、smol）

### 评估标准

| 维度 | 优秀（A） | 良好（B） | 及格（C） |
|------|----------|----------|----------|
| **概念理解** | 能解释Pin/Context原理 | 理解基本概念 | 知道如何使用 |
| **代码实现** | 设计优雅，可测试性强 | 功能正确，测试覆盖 | 基本功能实现 |
| **测试设计** | 全面覆盖，分类清晰 | 主要路径覆盖 | 有基本测试 |
| **问题解决** | 能解决扩展问题 | 能完成指定任务 | 需要指导完成 |

---

## 📝 课后作业

### 基础作业（必做）

1. **理解练习**: 在`transport.rs`中添加注释，解释`Pin<&mut Self>`和`Context`的作用
2. **测试扩展**: 为`protocol.rs`添加更多消息类型的测试
3. **错误处理**: 添加测试验证`write_message`的序列化错误处理

### 进阶作业（选做）

1. **性能测试**: 编写性能测试，比较MockIO和真实IO的速度差异
2. **并发测试**: 测试多个异步任务同时读写的情况
3. **协议扩展**: 实现MCP协议的`initialize`和`tools/list`方法

### 挑战作业（高手）

1. **Trait抽象**: 将`StdioTransport`抽象为`Transport` trait，支持多种后端
2. **Benchmark**: 使用criterion进行基准测试
3. **Fuzz测试**: 使用libfuzzer进行模糊测试

---

## 🎓 总结

### 关键要点回顾

1. **🎯 异步核心**: `Future`、`Poll`、`Pin`、`Context`是Rust异步编程的基石
2. **🧪 可测试设计**: 通过依赖注入和Mock对象使异步代码可测试
3. **📊 测试策略**: 分类测试（正常/错误/边界），全面覆盖
4. **🛠️ 工程实践**: Builder模式、单一职责、接口隔离

### 学习路径建议

```mermaid
graph LR
    A[本课完成] --> B[深入tokio源码]
    A --> C[学习更多测试模式]
    A --> D[实践更多协议实现]
    
    B --> E[成为异步专家]
    C --> F[成为测试专家]
    D --> G[成为协议专家]
```

### 下一步学习

1. **📚 推荐阅读**:
   - 《Rust异步编程指南》
   - 《测试驱动开发》
   - 《设计模式：可复用面向对象软件的基础》

2. **🔗 相关项目**:
   - [tokio](https://github.com/tokio-rs/tokio): Rust异步运行时
   - [mockall](https://github.com/asomers/mockall): Rust Mock框架
   - [MCP协议](https://spec.modelcontextprotocol.io/): 官方协议文档

---

## 📖 扩展阅读

### 官方文档
- [Rust Async Book](https://rust-lang.github.io/async-book/)
- [Tokio Tutorial](https://tokio.rs/tokio/tutorial)
- [MCP Specification](https://spec.modelcontextprotocol.io/)

### 技术文章
- [Understanding Pin in Rust](https://fasterthanli.me/articles/pin-and-suffering)
- [Testing Async Code in Rust](https://blog.logrocket.com/testing-asynchronous-rust-code/)
- [Mocking in Rust](https://blog.iany.me/2021/03/mocking-in-rust-without-a-framework/)

### 视频教程
- [Rust Async Explained](https://www.youtube.com/watch?v=ThjvMReOXYM)
- [Testing in Rust](https://www.youtube.com/watch?v=u6ZbF4apABk)
- [MCP Protocol Deep Dive](https://www.youtube.com/watch?v=example)

---

**课程完成度**: 🏆 **恭喜！你已掌握GitAI MCP异步编程核心技能**

> "测试不是证明代码正确，而是发现错误。好的测试让我们有信心修改代码。" —— 软件工程格言

---
*文档版本: v1.0 | 最后更新: 2024-12-05 | 如有问题或建议，请提交Issue*