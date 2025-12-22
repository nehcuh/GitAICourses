# 核心重构设计：逻辑下沉 (Core Extraction)

> **创建日期**: 2025-12-21
> **状态**: Draft
> **目标**: 将业务逻辑从 MCP 胶水层剥离，构建富领域模型的 `gitai-core`。

## 1. 背景与问题

在 v0.1 版本中，`gitai-core` 仅承担了基础数据结构（如 `SourceGraph`）的定义，而真正的核心逻辑——**依赖发现 (Dependency Discovery)** 和 **代码解析 (Parsing)**——被直接实现在了 `gitai-mcp` 的工具层 (`architecture.rs`) 中。

这种“贫血模型”导致了以下问题：
1.  **复用性差**：`gitai-cli` 或其他 crate 无法在不依赖 MCP 的情况下复用依赖分析能力。
2.  **测试困难**：核心逻辑与 MCP 协议处理（JSON 入参/出参、Env 读取）耦合，难以进行纯粹的单元测试。
3.  **扩展性受限**：不支持插件式地扩展新的语言解析器。

## 2. 重构目标

将 `gitai-core` 打造为包含核心算法的 Domain Layer。

### Before (v0.1)

```text
gitai-mcp/
  └── tools/
       └── architecture.rs
            ├── fn discover_dependencies()  <-- 核心逻辑在这里
            ├── fn parse_rust_dependencies()
            ├── fn parse_python_dependencies()
            └── struct ArchitectureTool
```

### After (v0.2)

```text
gitai-core/
  └── src/
       ├── graph/
       │    ├── mod.rs          // Graph 数据结构
       │    ├── discovery.rs    // 文件遍历与收集逻辑 (FileSystem Traversal)
       │    └── parser.rs       // LanguageParser Trait 定义
       └── lib.rs

gitai-mcp/
  └── tools/
       └── architecture.rs      // 仅负责参数解析与调用 Core API
```

## 3. 详细设计

### 3.1 抽象解析器接口 (LanguageParser)

为了支持未来的 Tree-sitter 集成，我们需要定义一个通用的解析接口。

```rust
// gitai-core/src/graph/parser.rs

pub trait LanguageParser: Send + Sync {
    /// 该解析器支持的文件扩展名 (e.g., "rs", "py")
    fn extensions(&self) -> &[&str];

    /// 解析给定文件的内容，返回依赖列表
    /// root: 项目根目录，用于解析相对路径
    /// file_path: 当前文件相对 root 的路径
    /// content: 文件内容
    fn parse_imports(
        &self, 
        root: &Path, 
        file_path: &Path, 
        content: &str
    ) -> Vec<String>;
}
```

### 3.2 发现引擎 (DiscoveryEngine)

将文件系统遍历逻辑封装为 `DiscoveryEngine`。

```rust
// gitai-core/src/graph/discovery.rs

pub struct DiscoveryConfig {
    pub limit: usize,
    pub max_depth: usize,
    pub excluded_dirs: Vec<String>,
}

pub struct DiscoveryEngine {
    parsers: HashMap<String, Box<dyn LanguageParser>>,
    config: DiscoveryConfig,
}

impl DiscoveryEngine {
    pub fn register_parser(&mut self, parser: Box<dyn LanguageParser>) { ... }
    
    pub fn discover(&self, root: &Path) -> Result<SourceGraph, Error> {
        // 1. 遍历文件
        // 2. 根据扩展名匹配 Parser
        // 3. 解析依赖
        // 4. 构建图
    }
}
```

## 4. 迁移步骤

1.  **定义 Trait**: 在 `gitai-core` 中创建 `graph` 模块与 `LanguageParser`。
2.  **迁移逻辑**: 将 `gitai-mcp` 中的正则解析逻辑暂时迁移为 `gitai-core` 中的 `RegexParser` 实现（作为过渡）。
3.  **更新 MCP**: 修改 `ArchitectureTool` 调用 `DiscoveryEngine`。
4.  **验证**: 运行现有测试，确保行为一致。

## 5. 教学意义

本次重构是 **"Refactoring to Patterns"** 的绝佳案例，展示了如何从“脚本式代码”进化为“架构化代码”。
