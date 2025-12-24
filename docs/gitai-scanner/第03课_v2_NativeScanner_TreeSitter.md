# 第03课 v2：原生安全扫描器（NativeScanner）

**版本**: v2.0+
**Commit**: `22637bd68ed5cc415f6d1d4029e6ef214c412157`
**模块**: gitai-scanner (native)

## 背景
v1 版本的扫描器完全依赖外部工具 `opengrep`。虽然功能强大，但也存在问题：
- **部署依赖**：用户必须安装 Opengrep 二进制。
- **冷启动慢**：每次扫描都需要启动子进程。
- **定制成本**：编写规则需要学习 Semgrep YAML 语法，无法利用 Rust 的类型系统。

v2 引入了 **NativeScanner**，直接在 Rust 中集成 Tree-sitter，实现“零依赖”的快速扫描。

## 架构设计

在 `gitai-scanner` 中引入 Tree-sitter 依赖，构建 `NativeScanner`：

```toml
[dependencies]
tree-sitter = "0.20"
tree-sitter-rust = "0.20"
tree-sitter-python = "0.20"
```

代码结构：
```rust
pub struct NativeScanner;

impl NativeScanner {
    pub fn scan_file(&self, path: &Path, content: &str) -> Vec<Vulnerability> {
        match ext {
            "rs" => self.scan_rust(path, content),
            "py" => self.scan_python(path, content),
            _ => vec![]
        }
    }
}
```

## 编写规则：以 Rust Unsafe 为例

我们要检测代码中的 `unsafe { ... }` 块。

Tree-sitter Query:
```scheme
(unsafe_block) @unsafe
```

Rust 实现：
```rust
fn scan_rust(&self, path: &Path, content: &str) -> Vec<Vulnerability> {
    // ... 初始化 parser ...
    let query = Query::new(&tree_sitter_rust::LANGUAGE.into(), "(unsafe_block) @unsafe").unwrap();
    // ... 执行查询 ...
    
    for m in matches {
        // 生成 Vulnerability
        findings.push(Vulnerability {
            id: "RUST-001".to_string(),
            title: "Unsafe block detected".to_string(),
            // ...
        });
    }
    findings
}
```

## 编写规则：以 Python eval 为例

检测 `eval(...)` 函数调用。

Tree-sitter Query:
```scheme
(call
    function: (identifier) @func
    (#eq? @func "eval"))
```

Rust 实现：
```rust
fn scan_python(&self, path: &Path, content: &str) -> Vec<Vulnerability> {
    // ...
    let query_str = r#"
        (call
            function: (identifier) @func
            (#eq? @func "eval"))
    "#;
    // ...
}
```

## 集成策略
目前 `gitai-scanner` 支持两种模式：
1. **MockScanner**: 演示用，匹配关键词。
2. **OpengrepScanner**: 生产用，调用外部二进制。
3. **NativeScanner** (New): 混合模式，作为 Opengrep 的补充或轻量级替代。

在 MCP 工具中，可以优先使用 NativeScanner 进行快速检查，如果需要更复杂的污点分析（Taint Analysis），再调用 Opengrep。

## 课后作业
1. 为 `NativeScanner` 添加 SQL 注入检测规则（Rust `sqlx::query!` 除外，检测字符串拼接 SQL）。
2. 实现 `NativeScanner::from_config`，支持从 JSON 加载启用的规则 ID。
