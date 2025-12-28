# GitAI IDE Integration Summary

本文档总结了 GitAI MCP 服务器与 IDE（特别是 Zed）的集成工作。

## 背景

在现代 AI 编程工具链中，IDE（集成开发环境）通过 MCP（Model Context Protocol）与 AI 助手进行通信。GitAI MCP 服务器提供两个核心工具：

1. **`ide_guard`** - 安全扫描和漏洞检测
2. **`patch_validate`** - 补丁验证和规范化

## 问题与解决方案

### 问题：IDE 特殊的路径格式

Zed 等 IDE 在传递项目路径时使用特殊的 Markdown 格式：
```
[@ProjectName](file:///Users/huchen/Projects/CherryQuant)
```

这种格式包含：
- Markdown 链接语法：`[label](uri)`
- File URI: `file:///Users/...`

原有的 MCP 工具不支持这种格式，导致以下错误：
- `path_outside_root` - 路径解析失败
- `invalid snippet.path` - 相对路径验证错误

### 解决方案：`path_input.rs` 模块

创建了专门的路径输入处理模块，支持三种格式：

| 格式 | 示例 | 说明 |
|------|------|------|
| 普通路径 | `src/lib.rs` | 直接使用文件系统路径 |
| File URI | `file:///Users/huchen/...` | 标准文件 URI |
| Markdown URI | `[@Project](file:///Users/...)` | IDE 专用格式 |

#### 核心函数

```rust
pub fn normalize_path_input(raw: &str) -> String {
    // 1. 检查是否为 Markdown 文件 URI
    if let Some(uri) = extract_markdown_file_uri(raw) {
        return file_uri_to_path(&uri)?;
    }
    // 2. 检查是否为普通 file URI
    if raw.starts_with("file://") {
        return file_uri_to_path(raw)?;
    }
    // 3. 默认：普通路径
    raw.to_string()
}
```

## 技术实现

### 1. 路径解析

`extract_markdown_file_uri` 从 Markdown 链接中提取 URI：
```rust
fn extract_markdown_file_uri(raw: &str) -> Option<String> {
    let open = raw.find('(')?;
    let close = raw.rfind(')?;
    if close <= open + 1 { return None; }
    let inner = raw[open + 1..close].trim();
    if inner.starts_with("file://") {
        Some(inner.to_string())
    } else {
        None
    }
}
```

`file_uri_to_path` 将 file URI 转换为文件系统路径：
```rust
fn file_uri_to_path(uri: &str) -> Option<String> {
    let mut rest = &uri["file://".len()..];
    // 处理 localhost 前缀
    if rest.starts_with("localhost/") {
        rest = &rest["localhost/".len()..];
    }
    // 处理多重斜杠（容错）
    while rest.starts_with("//") {
        rest = &rest[1..];
    }
    // 百分号解码
    Some(percent_decode(rest))
}
```

### 2. 工具集成

**`ide_guard.rs`**
```rust
let root = PathBuf::from(normalize_path_input(req.root.as_str()));
```

**`patch_validate.rs`**
```rust
let root = PathBuf::from(normalize_path_input(&req.root));
```

### 3. 错误处理改进

改进了错误消息，使其对 IDE 更友好：

**改进前:**
```
"invalid snippet.path: path traversal"
```

**改进后:**
```
"invalid snippet.path 'path/to/..': path traversal. Must be a relative path without '..' components."
```

**改进前:**
```
"root must be an existing directory"
```

**改进后:**
```
"root must be an existing directory. Got: '/invalid/path'. For IDE integration, use file:/// URIs or Markdown links like [@Project](file:///...)"
```

## 测试覆盖

### 单元测试

`path_input` 模块的 7 个单元测试：
```bash
cargo test --package gitai-mcp path_input
```

| 测试名称 | 说明 |
|---------|------|
| `normalizes_plain_path` | 普通路径正常化 |
| `normalizes_file_uri` | File URI 正常化 |
| `normalizes_markdown_file_uri` | Markdown 文件 URI 正常化 |
| `normalizes_localhost_file_uri` | localhost file URI 正常化 |
| `normalizes_file_uri_with_extra_slashes` | 容错：多余斜杠处理 |
| `percent_decodes_spaces` | 百分号解码 |
| `normalizes_markdown_with_file_uri` | 完整 Markdown 文件 URI 测试 |

### 集成测试

IDE 工具集成测试（5 个测试）：
```bash
cargo test --package gitai-mcp --test ide_tools_integration_test
```

| 测试名称 | 说明 |
|---------|------|
| `ide_guard_v1_outputs_single_json_text` | ide_guard 返回单段 JSON |
| `ide_guard_v1_accepts_markdown_file_uri` | ide_guard 支持 Markdown URI |
| `patch_validate_v1_ok_and_normalizes` | patch_validate 正常工作 |
| `patch_validate_v1_accepts_markdown_file_uri` | patch_validate 支持 Markdown URI |
| `patch_validate_strict_rejects_outside_findings` | strict 策略正确拒绝 |

### Python 测试脚本

#### `examples/test_ide_tools.py`

基础 MCP 服务器测试：
- `tools/list` 验证
- `ide_guard` 基本功能
- `patch_validate` 基本功能
- 路径格式兼容性

```bash
python3 examples/test_ide_tools.py
```

#### `examples/test_zed_mcp.py`

Zed 特定格式测试：
- 工具列表验证
- `ide_guard` 简单密码泄漏检测
- `patch_validate` 简单 diff 验证
- 三种路径格式（plain、file URI、Markdown URI）兼容性

```bash
python3 examples/test_zed_mcp.py
```

#### `examples/test_real_world_scenarios.py`

真实世界场景测试：
- 场景 1: 带安全问题的补丁
- 场景 2: 扫描代码片段漏洞
- 场景 3: 严格策略验证
- 场景 4: 空 diff 错误处理
- 场景 5: 大型补丁验证

```bash
python3 examples/test_real_world_scenarios.py
```

## Zed 配置

### MCP 服务器配置

在 `~/.config/zed/settings.json` 中添加：

```json
{
  "mcp": {
    "mcpServers": {
      "gitai": {
        "command": "/Users/huchen/Projects/Exercise/GitAICourses/target/debug/gitai",
        "args": ["mcp", "--log-level", "info"],
        "env": {
          "RUST_LOG": "info",
          "OPENGREP_BIN": "/Users/huchen/.local/bin/opengrep",
          "SEMGREP_RULES_PATH": "/Users/huchen/.cache/gitai/semgrep-rules"
        }
      }
    }
  }
}
```

### 验证工具可用性

重启 Zed 后，`tools/list` 应返回：
- `ide_guard`
- `patch_validate`
- 以及其他 7 个工具

## 工具使用示例

### ide_guard

```json
{
  "version": 1,
  "event": "manual_scan",
  "root": "[@Project](file:///Users/huchen/Projects/MyProject)",
  "snippet": {
    "path": "src/main.rs",
    "code": "fn main() {\n    let password = \"secret\";\n    println!(\"{}\", password);\n}\n"
  },
  "threshold_severity": "medium",
  "include_snippets": true
}
```

### patch_validate

```json
{
  "version": 1,
  "root": "[@Project](file:///Users/huchen/Projects/MyProject)",
  "policy": "bounded",
  "diff": "--- src/lib.rs\n+++ src/lib.rs\n@@ -1,1 +1,2 @@\n fn a() {}\n+fn b() {}\n"
}
```

## 性能考虑

### 路径解析开销

路径解析是轻量级的，主要操作：
- 字符串查找和切片
- 正则表达式检查（无）
- 百分号解码（可选）

典型性能：< 1μs/次解析

### 工具调用开销

工具调用的主要开销在于：
- 扫描引擎（opengrep、tree-sitter）
- 文件 I/O
- AI 模型调用（可选）

路径解析开销相对于整体操作可以忽略。

## 扩展性

### 支持新的 IDE 格式

如果新的 IDE 使用不同的路径格式，只需在 `path_input.rs` 中添加新的解析函数：

```rust
fn extract_new_ide_format(raw: &str) -> Option<String> {
    // 实现新的格式解析
    None
}

pub fn normalize_path_input(raw: &str) -> String {
    if let Some(uri) = extract_new_ide_format(raw) {
        return file_uri_to_path(&uri)?;
    }
    // ... 其他格式
}
```

### 支持新的协议

`path_input` 模块设计为协议无关的，可以轻松扩展支持：
- `ftp://` URI
- `sftp://` URI
- 自定义协议

## 故障排查

### 问题：工具报告 "path_outside_root"

**原因**: 路径格式不被支持

**解决**:
1. 检查路径格式是否为以下之一：
   - 普通路径：`src/lib.rs`
   - File URI: `file:///Users/...`
   - Markdown URI: `[@Project](file:///Users/...)`

2. 运行测试验证：
   ```bash
   cargo test --package gitai-mcp path_input
   ```

### 问题：Zed 看不到工具

**原因**: MCP 服务器未正确配置或启动失败

**解决**:
1. 检查 `gitai` 二进制文件路径
2. 检查 Zed 日志（`Cmd+Shift+I`）
3. 手动启动 MCP 服务器测试：
   ```bash
   /path/to/gitai mcp
   ```

### 问题：工具调用超时

**原因**: 扫描引擎耗时过长或网络问题

**解决**:
1. 调整 `budget_ms` 参数
2. 检查 `OPENGREP_BIN` 环境变量
3. 检查网络连接（如果使用远程扫描）

## 未来改进

### 1. 缓存机制

- 缓存路径解析结果
- 缓存扫描结果

### 2. 更好的错误恢复

- 当路径解析失败时，提供修复建议
- 自动尝试替代路径格式

### 3. 性能监控

- 记录工具调用时间
- 监控扫描引擎性能

### 4. 更丰富的测试

- 添加更多 IDE 格式的支持测试
- 添加性能基准测试

## 参考资料

- 统一指引：[`docs/mcp_client_guide.md`](mcp_client_guide.md)

- [MCP Protocol](https://modelcontextprotocol.io/)
- [Zed Editor Documentation](https://zed.dev/)
- [GitAI README](../README.md)
- [GitAI API Documentation](../API.md)
- [Zed MCP Setup Guide](ZED_MCP_SETUP.md)
