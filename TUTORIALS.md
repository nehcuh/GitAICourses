# GitAI 实践教程

> **状态**：🚧 文档构建中

> 本教程将带你从零开始，逐步完成一个工业级的安全扫描平台。

---

## 📋 教程列表

### 🟢 Rust 基础教程
1. [Lesson 01: Rust 基础 - 所有权与借用](#lesson-01-rust-基础-所有权与借用)
2. [Lesson 02: Rust 基础 - 生命周期](#lesson-02-rust-基础-生命周期)
3. [Lesson 03: Rust 基础 - Trait 系统](#lesson-03-rust-基础-trait-系统)

### 🟡 Rust 进阶教程
4. [Lesson 04: Rust 进阶 - 异步编程](#lesson-04-rust-进阶-异步编程)
5. [Lesson 05: Rust 进阶 - 并发控制](#lesson-05-rust-进阶-并发控制)
6. [Lesson 06: Rust 进阶 - 错误处理](#lesson-06-rust-进阶-错误处理)

### 🔵 Rust 生态教程
7. [Lesson 07: Cargo 和 crates.io](#lesson-07-cargo-and-cratesio)
8. [Lesson 08: 测试框架](#lesson-08-测试框架)
9. [Lesson 09: 工具链](#lesson-09-工具链)

### 🟣 Web 开发教程
10. [Lesson 10: Axum 基础](#lesson-10-axum-基础)
11. [Lesson 11: SSE 和异步编程](#lesson-11-sse-和异步编程)
12. [Lesson 12: 状态管理](#lesson-12-状态管理)

### 🟤 AI 集成教程
13. [Lesson 13: MCP 协议](#lesson-13-mcp-协议)
14. [Lesson 14: LLM API 调用](#lesson-14-llm-api-调用)
15. [Lesson 15: Prompt 设计](#lesson-15-prompt-设计)

### 🟠 静态分析教程
16. [Lesson 16: Tree-sitter AST 解析](#lesson-16-treesitter-ast-解析)
17. [Lesson 17: 规则引擎设计](#lesson-17-规则引擎设计)
18. [Lesson 18: 漏洞检测算法](#lesson-18-漏洞检测算法)

### 🟡 测试与优化教程
19. [Lesson 19: 单元测试策略](#lesson-19-单元测试策略)
20. [Lesson 20: 集成测试](#lesson-20-集成测试)
21. [Lesson 21: 性能优化](#lesson-21-性能优化)

### 🟠 DevOps 教程
22. [Lesson 22: Docker 容器化](#lesson-22-docker-容器化)
23. [Lesson 23: CI/CD 配置](#lesson-23-cicd-配置)
24. [Lesson 24: 日志和监控](#lesson-24-日志和监控)

---

## 🚀 快速开始

### 环境准备

```bash
# 1. 安装 Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source $HOME/.cargo/env

# 2. 验证安装
cargo --version
rustc --version

# 3. 克隆仓库
git clone https://github.com/your-org/gitai.git
cd gitai

# 4. 构建
cargo build --release
```

### 第一个示例

让我们从最简单的例子开始：运行一个扫描

```bash
# 扫描当前目录
cargo run -p gitai-cli -- scan .

# 查看扫描结果
cargo run -p gitai-cli -- scan . | jq '.findings | length'
```

---

## 📚 详细教程

### Lesson 01: Rust 基础 - 所有权与借用

**目标**：理解 Rust 的所有权系统和借用规则

**示例**：

```rust
fn main() {
    let s = String::from("hello");
    let s2 = s; // s 的所有权转移给 s2
    // println!("{}", s); // 编译错误：s 的所有权已被转移
    println!("{}", s2); // OK
}
```

**实践**：完成 [Rustlings](https://github.com/rust-lang/rustlings) 的所有权和借用章节。

---

### Lesson 04: AST 解析与 Tree-sitter

**目标**：理解如何使用 Tree-sitter 解析代码 AST

**示例**：

```rust
use tree_sitter::{Parser, Language};

fn parse_code(code: &str, lang: &Language) -> Option<tree_sitter::Tree> {
    let mut parser = Parser::new();
    parser.set_language(lang);
    parser.parse(code, None).map(|(tree, _)| tree)
}

fn main() {
    let code = r#"fn main() { println!("hello"); }"#;
    let tree = parse_code(code, tree_sitter::LANGUAGE_RUST).unwrap();
    println!("Root node: {:?}", tree.root_node().kind());
}
```

**实践**：阅读 `docs/gitai-core/第04课_依赖图与影响分析_v2_AST解析与TreeSitter.md`

---

## 📊 知识点覆盖矩阵

| 教程 | Rust 基础 | Rust 进阶 | Rust 生态 | Web 开发 | AI 集成 | 静态分析 | 测试优化 | DevOps |
|------|----------|----------|----------|----------|----------|----------|----------|--------|
| Lesson 01-03 | ✅ | | | | | | | |
| Lesson 04-06 | | ✅ | | | | | | |
| Lesson 07-09 | | | ✅ | | | | | |
| Lesson 10-12 | | | | ✅ | | | | |
| Lesson 13-15 | | | | | ✅ | | | |
| Lesson 16-18 | | | | | | ✅ | | |
| Lesson 19-21 | | | | | | | ✅ | |
| Lesson 22-24 | | | | | | | | ✅ |

---

## 🎯 学习建议

### 循序渐进

建议按照以下顺序学习：
1. 先完成 Rust 基础教程（Lesson 01-03）
2. 然后学习 Rust 进阶教程（Lesson 04-06）
3. 同时学习 Web 开发教程（Lesson 10-12）
4. 接着学习 AI 集成教程（Lesson 13-15）
5. 然后学习静态分析教程（Lesson 16-18）
6. 最后学习测试优化和 DevOps 教程（Lesson 19-24）

### 理论结合实践

每个教程都包含：
- 理论讲解
- 代码示例
- 实践练习
- 常见问题

### 边学边做

建议在阅读教程的同时：
1. 运行示例代码
2. 修改代码，观察结果
3. 阅读项目源码，理解实现

---

## 📝 课程文档对照

以下教程与现有课程文档对应：

| 教程类别 | 课程文档 |
|----------|----------|
| AST 解析 | `docs/gitai-core/第04课_依赖图与影响分析_v2_AST解析与TreeSitter.md` |
| Native Scanner | `docs/gitai-scanner/第03课_v2_NativeScanner_TreeSitter.md` |
| Opengrep Scanner | `docs/gitai-scanner/第06课_Opengrep实战与规则管理.md` |
| 扫描存储与鉴权 | `docs/gitai-web/第07课_扫描存储与鉴权.md` |
| Axum 健康检查 | `docs/gitai-web/第08课_Axum健康检查与启动流程.md` |
| Dashboard SSE | `docs/gitai-web/第09课_Dashboard实时过滤与SSE.md` |
| CLI 与 MCP 集成 | `docs/gitai-cli/第10课_CLI与MCP集成.md` |

---

## 🚀 下一步

完成所有教程后，你将能够：
- ✅ 熟练使用 Rust 编写高性能、并发安全的程序
- ✅ 掌握 Rust 生态系统和工具链
- ✅ 理解 Web 开发和实时通信
- ✅ 掌握 AI 应用开发和 MCP 协议
- ✅ 理解静态分析和 SAST 工具
- ✅ 能够编写高质量的测试和优化性能
- ✅ 能够将项目部署到生产环境

---

**继续学习！** 🎉

---

**生成时间**：2025-12-25
