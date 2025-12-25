# GitAI 开发指南

> **目标**：为开发者提供完整的开发环境配置、开发流程和贡献指南

---

## 📋 目录

- [开发环境配置](#开发环境配置)
- [依赖安装](#依赖安装)
- [开发流程](#开发流程)
- [代码规范](#代码规范)
- [测试指南](#测试指南)
- [调试技巧](#调试技巧)

---

## 💻 开发环境配置

### 推荐工具

| 类别 | 推荐工具 |
|------|----------|
| 编辑器 | VS Code (配合 rust-analyzer) |
| 版本控制 | Git |
| 包管理器 | Cargo |
| 格式化 | rustfmt |
| 代码检查 | clippy |

### 必需依赖

- Rust 1.75+ (通过 rustup 安装)
- Git (通过系统包管理器安装)
- Make (可选，用于构建脚本）

### 可选依赖

- Opengrep (用于测试扫描功能)
- Tree-sitter (语言语法解析，通常由 Cargo 自动处理)
- Docker (用于容器化部署)

### 安装 Rust

```bash
# 通过 rustup 安装 Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# 安装稳定版工具链
rustup default stable

# 添加 Rust 工具到 PATH
source $HOME/.cargo/env

# 验证安装
cargo --version
rustc --version
```

### 安装 Opengrep (可选)

```bash
# macOS
brew install opengrep

# Linux
wget https://github.com/returntocorp/semgrep/releases/latest/download/semgrep_linux_amd64
chmod +x semgrep_linux_amd64
sudo mv semgrep_linux_amd64 /usr/local/bin/semgrep

# 设置环境变量
export OPENGREP_BIN=/usr/local/bin/semgrep
export SEMGREP_RULES_PATH=/path/to/semgrep-rules
```

---

## 📦 依赖安装

### 克隆仓库

```bash
git clone https://github.com/your-org/gitai.git
cd gitai
```

### 构建 Workspace

```bash
# 构建所有 crate
cargo build

# 运行测试
cargo test

# 检查代码格式
cargo fmt --all

# 运行 clippy
cargo clippy --all
```

---

## 🔄 开发流程

### 分支策略

- `main` / `develop`: 主分支，保持稳定
- `feature/*`: 功能分支，用于新功能开发
- `fix/*`: 修复分支，用于 bug 修复
- `hotfix/*`: 热修复分支，用于紧急修复

### 开发流程

1. 从 `develop` 分支创建功能分支
   ```bash
   git checkout -b feature/amazing-feature develop
   ```

2. 编写代码和测试
   ```bash
   # 运行测试
   cargo test -p gitai-core

   # 格式化代码
   cargo fmt

   # 运行 clippy
   cargo clippy -p gitai-core
   ```

3. 提交代码
   ```bash
   git add .
   git commit -m "feat: add amazing feature"
   ```

4. 推送到远程
   ```bash
   git push origin feature/amazing-feature
   ```

5. 创建 Pull Request

---

## 📝 代码规范

### 格式化

使用 `rustfmt` 格式化代码：

```bash
# 格式化所有代码
cargo fmt --all

# 检查格式（不修改文件）
cargo fmt --all --check
```

配置 `rustfmt.toml`（如果需要自定义格式）：

```toml
edition = "2021"
max_width = 100
hard_tabs = false
tab_spaces = 4
newline_style = "Unix"
use_field_init_shorthand = true
use_try_shorthand = true
```

### Linting

使用 `clippy` 检查代码：

```bash
# 运行 clippy
cargo clippy --all

# 允许某些 lints（如果必要）
# 在 Cargo.toml 中配置
[workspace.lints.clippy]
pedantic = "warn"
nursery = "warn"
```

### 命名约定

- **Structs**: `PascalCase` (如 `Vulnerability`)
- **Enums**: `PascalCase` (如 `Severity`)
- **Functions**: `snake_case` (如 `scan_pipeline`)
- **Variables**: `snake_case` (如 `envelope`)
- **Constants**: `SCREAMING_SNAKE_CASE` (如 `MAX_RETRIES`)

### 注释

- 公共 API 必须有文档注释
- 使用 `///` 进行文档注释
- 使用 `//` 进行行注释

```rust
/// 执行统一扫描流水线
///
/// # 参数
///
/// - `inputs`: 扫描输入（Snippet 或 Files）
/// - `config`: Pipeline 配置
///
/// # 返回
///
/// 返回 `PipelineResult`，包含 `ScanEnvelopeV1` 和额外警告
pub async fn scan_pipeline(
    inputs: ScanInputs,
    config: PipelineConfig,
) -> Result<PipelineResult, PipelineError> {
    // ...
}
```

---

## 🧪 测试指南

### 运行测试

```bash
# 运行所有测试
cargo test

# 运行特定 crate 的测试
cargo test -p gitai-core

# 运行特定测试
cargo test test_scan_envelope

# 运行测试并显示输出
cargo test -- --nocapture

# 运行测试并忽略未编译的 crate
cargo test --lib
```

### 编写测试

#### 单元测试

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_finding_stats_from_findings() {
        let findings = vec![
            Vulnerability {
                id: "G-001".to_string(),
                severity: Severity::High,
                // ...
            },
        ];

        let stats = FindingStats::from_findings(&findings);

        assert_eq!(stats.high, 1);
        assert_eq!(stats.total, 1);
    }
}
```

#### 集成测试

```rust
#[tokio::test]
async fn test_scan_pipeline() {
    let code = r#"let password = "123";"#;
    let inputs = ScanInputs::Snippet {
        code: code.to_string(),
        path: "src/test.rs".to_string(),
    };
    let config = PipelineConfig::default();

    let result = scan_pipeline(inputs, config).await.unwrap();
    
    assert!(!result.envelope.findings.is_empty());
}
```

### 测试覆盖率

```bash
# 安装 tarpaulin (测试覆盖率工具)
cargo install cargo-tarpaulin

# 生成覆盖率报告
cargo tarpaulin --out Html

# 查看报告
open tarpaulin-report.html
```

---

## 🐛 调试技巧

### 启用调试信息

```bash
# 设置 RUST_LOG 环境变量
export RUST_LOG=debug

# 运行测试
cargo test

# 运行 Web 服务器
cargo run -p gitai-cli -- web
```

### 使用 dbg! 宏

```rust
fn process_findings(findings: Vec<Vulnerability>) {
    dbg!(&findings); // 打印到 stderr
    // ...
}
```

### 使用 IDE 调试器

- VS Code: 使用 CodeLLDB 或 rust-analyzer 的调试功能
- IntelliJ IDEA: 使用 Rust 插件的调试功能

---

## 📚 相关资源

- [The Rust Programming Language](https://doc.rust-lang.org/book/)
- [Rust by Example](https://doc.rust-lang.org/rust-by-example/)
- [The Rustnomicon](https://doc.rust-lang.org/nomicon/)
- [API Guidelines](https://rust-lang.github.io/api-guidelines/)

---

**生成时间**：2025-12-25
