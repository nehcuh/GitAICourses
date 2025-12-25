# GitAI 学习路径

> **目标**：通过工业级项目，掌握 Rust + AI 编程的核心知识，能够独立构建生产级应用

> **时长**：12-16 周（可根据个人进度调整）

> **难度**：中等到高级（需要有 Rust 基础）

---

## 📋 课程大纲

### 🎯 阶段 1：Rust 基础与核心概念（2-3 周）

**目标**：掌握 Rust 基础语法和核心概念，能够编写简单的 Rust 程序

**知识点**：
- ✅ 所有权（Ownership）和借用（Borrowing）
- ✅ 生命周期（Lifetime）详解
- ✅ Trait 系统和泛型编程
- ✅ 错误处理：Result 和 Option
- ✅ 模块系统和使用（use, mod, crate）
- ✅ 智能指针：Box, Rc, Arc

**实践项目**：
- 构建一个简单的命令行工具
- 实现一个基本的数据结构（如链表、树）

**学习资源**：
- 📖 [Rust 官方书籍 - The Rust Programming Language](https://doc.rust-lang.org/book/)
- 📖 [Rust by Example](https://doc.rust-lang.org/rust-by-example/)
- 📖 [Rustlings](https://github.com/rust-lang/rustlings) - 小练习

**相关课程文档**：
- `docs/gitai-core/第04课_依赖图与影响分析.md`

---

### 🔥 阶段 2：Rust 进阶与并发编程（3-4 周）

**目标**：掌握 Rust 高级特性，能够编写高性能并发程序

**知识点**：
- ✅ 异步编程：async/await 和 Future
- ✅ 多线程和并发控制
- ✅ 锁机制：Mutex, RwLock, atomic
- ✅ 错误处理的最佳实践
- ✅ 性能优化技巧
- ✅ 内存管理和零拷贝技巧

**实践项目**：
- 构建一个异步 HTTP 客户端
- 实现一个多线程任务调度器

**学习资源**：
- 📖 [Asynchronous Programming in Rust](https://rust-lang.github.io/async-book/)
- 📖 [Rust Concurrency](https://marabos.nl/atomics/mutex8c.html)
- 📖 [The Rustonomicon](https://doc.rust-lang.org/nomicon/)

**相关课程文档**：
- 待补充：并发编程专题课程
- 待补充：异步编程专题课程

---

### 🛠️ 阶段 3：Rust 生态与工具链（2-3 周）

**目标**：掌握 Rust 生态系统，熟练使用各种工具

**知识点**：
- ✅ Cargo 和 crates.io
- ✅ 构建脚本（build.rs）和发布流程
- ✅ 测试框架和测试策略（单元测试、集成测试、文档测试）
- ✅ 文档生成：rustdoc
- ✅ 工具链：rustfmt, clippy, cargo-expand
- ✅ 性能分析：criterion, flamegraph

**实践项目**：
- 发布一个 crate 到 crates.io
- 实现一个有完整测试覆盖的库

**学习资源**：
- 📖 [Cargo Book](https://doc.rust-lang.org/cargo/)
- 📖 [The Rust Testing Book](https://rust-lang.github.io/testing-book/)
- 📖 [The Rust Performance Book](https://nnethercote.github.io/perf-book/)

**相关课程文档**：
- `docs/gitai-scanner/第03课_v2_NativeScanner_TreeSitter.md` - Tree-sitter 使用
- `docs/gitai-scanner/第06课_Opengrep实战与规则管理.md` - Opengrep 工具集成

---

### 🌐 阶段 4：Web 开发与实时通信（3-4 周）

**目标**：掌握 Rust Web 开发，能够构建高性能 Web 应用

**知识点**：
- ✅ Axum 框架基础
- ✅ SSE (Server-Sent Events) 和异步编程
- ✅ WebSocket 和实时通信
- ✅ 状态管理和缓存策略
- ✅ 模板引擎和静态资源服务
- ✅ 安全头配置（CSP, Frame, NoSniff）

**实践项目**：
- 构建一个实时聊天应用
- 实现一个实时数据可视化 Dashboard

**学习资源**：
- 📖 [Axum Book](https://docs.rs/axum/latest/axum/)
- 📖 [Tokio 文档](https://tokio.rs/)
- 📖 [Hyper 文档](https://hyper.rs/)

**相关课程文档**：
- `docs/gitai-web/第07课_扫描存储与鉴权.md` - 数据存储和鉴权
- `docs/gitai-web/第08课_Axum健康检查与启动流程.md` - Axum 应用结构
- `docs/gitai-web/第09课_Dashboard实时过滤与SSE.md` - SSE 和实时更新

---

### 🤖 阶段 5：AI 集成与 MCP 协议（3-4 周）

**目标**：掌握 AI 应用开发，理解如何将 Rust 与 AI 模型集成

**知识点**：
- ✅ MCP (Model Context Protocol) 协议
- ✅ LLM API 调用和流式输出
- ✅ Prompt 设计和优化
- ✅ Prompt 模板和动态生成
- ✅ 长文本处理和 Token 限制
- ✅ 错误处理和重试策略

**实践项目**：
- 构建一个 MCP 服务器
- 实现一个 AI 编程助手

**学习资源**：
- 📖 [Model Context Protocol](https://modelcontextprotocol.io/)
- 📖 [Claude MCP 文档](https://docs.anthropic.com/claude/docs/mcp)
- 📖 [OpenAI API 文档](https://platform.openai.com/docs/api-reference)

**相关课程文档**：
- `docs/gitai-mcp/` - MCP 协议和 AI 集成
- `docs/gitai-cli/第10课_CLI与MCP集成.md` - CLI 与 MCP 集成

---

### 🔍 阶段 6：静态分析与 SAST 工具（3-4 周）

**目标**：掌握静态分析技术，理解安全扫描工具的实现原理

**知识点**：
- ✅ Tree-sitter AST 解析
- ✅ 正则表达式和模式匹配
- ✅ 规则引擎设计
- ✅ 漏洞检测算法
- ✅ 误报处理和规则优化
- ✅ 扫描性能优化

**实践项目**：
- 实现一个自定义规则引擎
- 构建一个轻量级安全扫描器

**学习资源**：
- 📖 [Tree-sitter 文档](https://tree-sitter.github.io/tree-sitter/)
- 📖 [Semgrep 文档](https://semgrep.dev/docs/)
- 📖 [Rust Security Book](https://rustsec.org/)

**相关课程文档**：
- `docs/gitai-core/第04课_依赖图与影响分析.md` - 依赖分析
- `docs/gitai-core/第04课_依赖图与影响分析_v2_AST解析与TreeSitter.md` - AST 解析
- `docs/gitai-scanner/第03课_v2_NativeScanner_TreeSitter.md` - Tree-sitter 实现

---

### 🚀 阶段 7：测试与性能优化（2-3 周）

**目标**：掌握测试策略和性能优化技巧，编写高质量、高性能的 Rust 代码

**知识点**：
- ✅ 单元测试：单元测试的策略和最佳实践
- ✅ 集成测试：测试不同模块之间的交互
- ✅ E2E 测试：端到端测试
- ✅ 性能分析：profiling、内存优化、并发优化
- ✅ 基准测试：criterion 使用
- ✅ 性能优化：减少内存分配、减少锁竞争

**实践项目**：
- 为现有项目添加完整的测试覆盖
- 优化一个性能瓶颈模块

**学习资源**：
- 📖 [The Rust Testing Book](https://rust-lang.github.io/testing-book/)
- 📖 [Criterion 文档](https://bheisler.github.io/criterion/criterion/)

**相关课程文档**：
- 待补充：测试专题课程
- 待补充：性能优化专题课程

---

### 🐳 阶段 8：DevOps 与部署（2-3 周）

**目标**：掌握 DevOps 实践，能够将项目部署到生产环境

**知识点**：
- ✅ Docker 和容器化
- ✅ CI/CD 和自动化部署
- ✅ 日志和监控（Logging and Monitoring）
- ✅ 错误恢复和容错
- ✅ 生产环境配置（Production Configuration）
- ✅ 横向扩展和负载均衡（可选）

**实践项目**：
- 为项目添加 Docker 配置
- 实现 CI/CD 流程（GitHub Actions）
- 部署项目到云平台（可选）

**学习资源**：
- 📖 [Docker 官方文档](https://docs.docker.com/)
- 📖 [GitHub Actions 文档](https://docs.github.com/en/actions)
- 📖 [System Design Primer](https://systemdesign.one/)

**相关课程文档**：
- `docs/使用_GitHubActions运行Guard.md` - GitHub Actions 集成
- `docs/使用_Web接收Guard报告.md` - Webhook 集成

---

## 📚 课程模块与知识点对照表

| 模块 | 课程文档 | 主要知识点 |
|------|----------|----------|
| **gitai-core** | `docs/gitai-core/` | AST 解析、依赖分析、错误处理 |
| **gitai-scanner** | `docs/gitai-scanner/` | Tree-sitter、正则匹配、规则引擎、Opengrep |
| **gitai-web** | `docs/gitai-web/` | Axum、SSE、状态管理、鉴权 |
| **gitai-cli** | `docs/gitai-cli/` | 命令行参数、集成测试 |
| **gitai-mcp** | （待补充） | MCP 协议、AI 集成 |
| **gitai-github** | （待补充） | GitHub API、Webhook |

---

## 🎯 学习建议

### 📖 学习顺序建议

1. **先学习 Rust 基础**（阶段 1）→ 强烈推荐完成 [Rustlings](https://github.com/rust-lang/rustlings)
2. **然后学习 Rust 进阶**（阶段 2）→ 重点理解 async/await 和并发
3. **接着学习 Rust 生态**（阶段 3）→ 熟悉 Cargo 和测试
4. **同时学习 Web 开发**（阶段 4）→ 理解 SSE 和异步编程
5. **然后学习 AI 集成**（阶段 5）→ 理解 MCP 和 LLM API
6. **接着学习静态分析**（阶段 6）→ 理解 Tree-sitter 和规则引擎
7. **最后学习测试和部署**（阶段 7-8）→ 完善项目并部署

### 💡 实践建议

1. **边学边做**：每个阶段都有实践项目，一定要动手实现
2. **阅读源码**：阅读项目源码，理解工业级代码的设计
3. **编写测试**：为每个模块编写测试，提高代码质量
4. **性能优化**：使用性能分析工具，优化关键路径
5. **文档驱动**：先阅读文档，再写代码

### 🔍 常见问题

**Q：我没有 Rust 基础，可以直接学习吗？**
A：建议先花 1-2 周学习 Rust 基础，推荐完成 [Rustlings](https://github.com/rust-lang/rustlings)。

**Q：每个阶段需要多长时间？**
A：根据个人进度，每个阶段需要 2-4 周。

**Q：可以跳过某些阶段吗？**
A：可以，但不建议。Rust 是一门需要扎实基础的语言，跳过基础阶段会让你后面很吃力。

**Q：如何验证学习效果？**
A：通过实践项目和测试来验证。

---

## 📊 学习成果

完成整个学习路径后，你将能够：

- ✅ 熟练使用 Rust 编写高性能、并发安全的程序
- ✅ 掌握 Rust 生态系统和工具链
- ✅ 理解 Web 开发和实时通信
- ✅ 掌握 AI 应用开发和 MCP 协议
- ✅ 理解静态分析和 SAST 工具
- ✅ 能够编写高质量的测试和优化性能
- ✅ 能够将项目部署到生产环境

---

## 🎓 课程文档索引

### 📚 核心课程
- **[GitAI 项目说明.md](GitAI项目说明.md)** - 项目概述
- **[GitAI 课程设计规范.md](GitAI课程设计规范.md)** - 课程设计理念
- **[GitAI 项目架构与工程规范.md](GitAI项目架构与工程规范.md)** - 架构设计

### 📚 模块课程
- **gitai-core**: `docs/gitai-core/`
- **gitai-scanner**: `docs/gitai-scanner/`
- **gitai-web**: `docs/gitai-web/`
- **gitai-cli**: `docs/gitai-cli/`
- **gitai-mcp**: `docs/gitai-mcp/`
- **gitai-github**: `docs/gitai-github/`

### 📚 规划文档
- **[开发规划_GitAI路线图与任务拆解.md](开发规划_GitAI路线图与任务拆解.md)** - 总体路线图
- **[开发规划_v0.2+_一致性与工程化_课程关联任务清单.md](开发规划_v0.2+_一致性与工程化_课程关联任务清单.md)** - 一致性任务
- **[开发规划_v0.3+_DevOps_Story集成设计.md](开发规划_v0.3+_DevOps_Story集成设计.md)** - DevOps 设计
- **[开发规划_v0.3+_SSE事件模型增强设计.md](开发规划_v0.3+_SSE事件模型增强设计.md)** - SSE 设计
- **[开发规划_v0.3+_并发扫描优化设计.md](开发规划_v0.3+_并发扫描优化设计.md)** - 并发优化

### 📚 进度文档
- **[课程进度对照.md](课程进度对照.md)** - 课程进度跟踪
- **[已完成任务总结_v0.3.1.md](已完成任务总结_v0.3.1.md)** - v0.3.1 任务总结
- **[已完成任务总结_v0.3.2.md](已完成任务总结_v0.3.2.md)** - v0.3.2 任务总结
- **[已完成任务总结_v0.3.3.md](已完成任务总结_v0.3.3.md)** - v0.3.3 任务总结
- **[已完成任务总结_v0.3.4.md](已完成任务总结_v0.3.4.md)** - v0.3.4 任务总结

### 📚 使用指南
- **[使用_.gitaiignore误报管理.md](使用_.gitaiignore误报管理.md)** - .gitaiignore 使用指南
- **[使用_GitHubActions运行Guard.md](使用_GitHubActions运行Guard.md)** - GitHub Actions 使用
- **[使用_MCP资源与提示词.md](使用_MCP资源与提示词.md)** - MCP 使用指南
- **[使用_Web接收Guard报告.md](使用_Web接收Guard报告.md)** - Webhook 使用指南
- **[第11课_端到端实战与FAQ.md](第11课_端到端实战与FAQ.md)** - 实战指南

---

## 📌 学习资源汇总

### Rust 官方资源
- [The Rust Programming Language](https://doc.rust-lang.org/book/)
- [Rust by Example](https://doc.rust-lang.org/rust-by-example/)
- [Rustlings](https://github.com/rust-lang/rustlings)
- [Cargo Book](https://doc.rust-lang.org/cargo/)
- [The Rust Reference](https://doc.rust-lang.org/reference/)

### Rust 生态
- [crates.io](https://crates.io/) - Rust 包仓库
- [docs.rs](https://docs.rs/) - Rust 文档索引
- [Rust Reddit](https://www.reddit.com/r/rust/)
- [Rust Discord](https://discord.gg/rust-lang)

### AI 编程
- [Model Context Protocol](https://modelcontextprotocol.io/)
- [Claude Documentation](https://docs.anthropic.com/)
- [OpenAI API Reference](https://platform.openai.com/docs/api-reference)

---

**学习愉快！** 🎉
