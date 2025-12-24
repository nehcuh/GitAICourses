# 第04课 v2：高精度AST解析（Tree-sitter集成）

## 背景
在上一节中，我们通过正则实现了基础的依赖解析。然而正则存在局限性：
- 无法区分注释中的代码。
- 难以处理多行导入或复杂的语法结构（如 Rust 的 `use {A, B}` 或 Python 的 `from . import (A, B)`）。
- 缺乏语义理解（如区分局部变量和导入模块）。

本节我们将引入 **Tree-sitter**，一个增量式解析库，能够生成精确的抽象语法树（AST），从而显著提升解析精度。

## 引入依赖
在 `Cargo.toml` 中添加 Tree-sitter 及相关语言包：

```toml
[dependencies]
tree-sitter = "0.20"
tree-sitter-rust = "0.20"
tree-sitter-python = "0.20"
# 其他语言...
```

## 实现 AstParser
我们在 `gitai-core/src/graph/ast_parser.rs` 中实现了 `AstParser`。

### 核心流程
1. **加载语言**：初始化 Parser 并设置语言（如 `tree_sitter_rust::LANGUAGE`）。
2. **构建查询（Query）**：使用 S-expression 定义要提取的节点模式。
3. **执行查询**：遍历 AST 匹配模式并提取文本。
4. **路径解析**：复用之前的 `resolve_to_file` 等逻辑将符号转换为文件路径。

### 示例：解析 Rust 依赖
Rust 的 Tree-sitter 查询示例：
```scheme
(use_declaration
    argument: (scoped_identifier) @import)
(use_declaration
    argument: (identifier) @import)
```

代码实现：
```rust
let query = Query::new(&tree_sitter_rust::LANGUAGE.into(), query_str).expect("Invalid query");
let mut cursor = QueryCursor::new();
let mut matches = cursor.matches(&query, tree.root_node(), content.as_bytes());

while let Some(m) = matches.next() {
    // 提取 @import 捕获的文本
}
```

## 集成到 DiscoveryEngine
在 MCP 工具或 CLI 中，只需替换注册的 Parser 即可启用 AST 解析：

```rust
// 使用 AstParser 替代 BasicRegexParser
use gitai_core::graph::ast_parser::AstParser;

let mut engine = DiscoveryEngine::new(root, guardrails);
engine.register_parser(Arc::new(AstParser::new()));
```

## 优劣对比

| 特性 | BasicRegexParser | AstParser |
| :--- | :--- | :--- |
| **精度** | 低（易误报/漏报） | 高（基于语法结构） |
| **性能** | 极快 | 较快（但在大文件上慢于正则） |
| **健壮性** | 差（依赖代码格式） | 强（容忍部分语法错误） |
| **依赖** | 无 | 需要编译 C 代码（Tree-sitter 核心） |

## 课后挑战
1. 完善 `AstParser` 对更多语言的支持（v3 已实现：RS, PY, JS/TS, GO, C/CPP, JAVA）。
2. 优化 Query 以支持更复杂的导入形式（如 Rust 的 `use crate::{A, B}`）。
3. 实现一个混合模式：对大文件使用正则预筛选，对复杂文件使用 AST 精修。
