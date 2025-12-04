# 📘 GitAI 课程教学设计规范 v1.0

> **课程名称**: Rust 全栈架构师实战：构建 AI 代码守卫者
> **教学对象**: 掌握基础编程概念，希望进阶 Rust 系统编程与 AI 工程化的开发者
> **设计理念**: To Learn, Build a Brain. (以造促学)

## 1. 课程大纲规划 (The Roadmap)

全课程共 8 课，划分为 4 个 Sprint。

| Sprint       | 课号 | 标题                                   | 核心目标 (MVP)             | Rust 重点                                |
| :----------- | :--- | :------------------------------------- | :------------------------- | :--------------------------------------- |
| **S1: 连接** | 01   | **Hello GitAI: 你的第一个 MCP Server** | 跑通 LLM <-> Rust 通信     | Project setup, Stdio, JSON-RPC           |
|              | 02   | **听懂指令: 类型系统与命令分发**       | 实现 Tool 路由与分发       | Enum, Trait, Serde, Pattern Matching     |
| **S2: 感知** | 03   | **解剖代码: Tree-sitter 与 FFI 实战**  | 解析源码为 AST             | Unsafe Rust, FFI, Build Scripts          |
|              | 04   | **穿越迷宫: 生命周期与引用图谱**       | 提取函数依赖关系           | **Lifetimes**, Borrow Checker, Recursion |
| **S3: 极速** | 05   | **并行守卫: 异步扫描引擎**             | 集成 Opengrep 进行并发扫描 | Tokio, Async/Await, Command, Channel     |
|              | 06   | **状态管理: 线程安全与共享内存**       | 内存中维护全局漏洞库       | Arc, Mutex/RwLock, DashMap               |
| **S4: 洞察** | 07   | **架构感知: 图算法与依赖分析**         | 计算代码变更影响范围       | Petgraph, DFS/BFS, Generic               |
|              | 08   | **双屏互动: Axum Web Server**          | Web 可视化实时反馈         | Axum, WebSocket, Multi-thread comm       |

## 2. 单课文档结构模板

每节课的 Markdown 文档必须遵循以下结构：

````markdown
# 第 XX 课：[标题]

[元数据：难度、时间、对应 Git 分支]

## 🗺️ 课程脑图 (Mermaid Mindmap)

[展示本课知识点结构]

## 🎯 学习目标

- **Know**: 理解 [概念]
- **Do**: 实现 [功能]
- **Be**: 掌握 [思维模式]

---

## 1. 场景引入 (The Scenario)

> 🤖 **Claude 的烦恼**: "我现在只能盲写代码，不知道项目里定义了什么 Struct，也不知道会不会改坏别人的代码..."
> 🛠️ **解决方案**: 我们要给 Claude 装上一双 "眼睛" (Tree-sitter)。

---

## 2. 核心概念 (Theoretical Concepts)

[结合图解讲解 Rust 难点，如生命周期]

```mermaid
[Mermaid 概念图]
```


## 3. 动手实践 (Hands-on Coding)

### 3.1 步骤一：[子任务]

[代码片段 + 详细注释]

### 3.2 步骤二：[子任务]

[...在此处强调 Rust 编译器的报错与修复过程...]

## 4. 架构复盘 (Architecture Review)

[展示本课代码加入后，整体架构的变化]

## 5. 课后作业 (Assignments)

⭐ 基础: 复现课堂代码，跑通测试。
⭐⭐ 进阶: [增加一个小特性]。

## 📚 附录

- 完整代码清单
- 常见报错速查 (Rust Compiler Error Guide)

````


## 3. 教学内容的特殊要求

### 3.1 "编译器即导师" (Compiler as Mentor)

在教学中，**不要只给正确代码**。

- **必须展示典型的错误代码** (例如：生命周期报错)。
- 引导学生阅读 `rustc` 的报错信息。
- 演示如何根据报错信息修改代码。这是学习 Rust 最重要的一环。

### 3.2 所有的图表必须可视化

- **内存布局图**: 讲解 String vs &str，Stack vs Heap。
- **时序图**: 讲解 MCP 请求 -> 处理 -> 响应的异步流程。
- **所有权转移图**: 讲解变量的所有权如何在函数间传递。

### 3.3 交互式验证

每节课结束时，必须有一个验证环节：

- _"打开 Claude Desktop，配置你的 MCP，问它：'请扫描这段代码'，看它是否正确调用了你的 Rust 函数？"_

## 4. 作业设计原则

- **不搞填空题**：提供完整脚手架，让学生实现核心逻辑（Core Logic）。
- **测试驱动 (TDD)**：提供 `cargo test` 测试用例，学生写代码直到绿灯亮起。
