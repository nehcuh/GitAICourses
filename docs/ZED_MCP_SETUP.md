# Zed Editor MCP Integration Guide

本指南说明如何在 Zed 编辑器中配置和测试 GitAI MCP 工具（`ide_guard` 和 `patch_validate`）。

## 背景

GitAI MCP 服务器现在支持 IDE 提供的特殊路径格式：
- **普通路径**: `src/lib.rs`
- **File URI**: `file:///Users/huchen/Projects/...`
- **Markdown 文件 URI**: `[@ProjectName](file:///Users/huchen/Projects/...)`

当使用 Zed 编辑器时，项目路径会以 `[@ProjectName](file:///Users/huchen/Projects/...)` 格式传递给 MCP 工具。

## 配置 Zed MCP

### 1. 编辑 Zed Settings

打开 Zed 设置：`Cmd+,` (macOS) 或 `Ctrl+,` (Linux/Windows)

添加以下 MCP 服务器配置：

```json
{
  "mcp": {
    "mcpServers": {
      "gitai": {
        "command": "/Users/huchen/Projects/Exercise/GitAICourses/target/debug/gitai",
        "args": ["mcp"],
        "env": {}
      }
    }
  }
}
```

**注意**: 请将路径替换为你实际的 `gitai` 二进制文件路径。

### 2. 重启 Zed

重启 Zed 编辑器以加载新的 MCP 配置。

## 测试 MCP 工具

### 使用 Zed 内置的 MCP 面板

1. 打开 Zed 的 MCP 面板（如果有的话）
2. 查看已注册的工具列表，应该包含：
   - `ide_guard` - IDE 友好的安全扫描工具
   - `patch_validate` - 补丁验证和规范化工具

### 通过命令面板调用工具

1. 打开命令面板：`Cmd+Shift+P` (macOS) 或 `Ctrl+Shift+P` (Linux/Windows)
2. 搜索 "MCP" 相关命令
3. 选择要调用的工具

### 测试 ide_guard

在 Zed 中调用 `ide_guard` 工具，使用如下参数：

```json
{
  "version": 1,
  "event": "manual_scan",
  "root": "[@GitAIProject](file:///Users/huchen/Projects/Exercise/GitAICourses)",
  "snippet": {
    "path": "src/main.rs",
    "code": "fn main() {\n    let password = \"secret\";\n    println!(\"{}\", password);\n}\n"
  },
  "files": {
    "src/main.rs": "fn main() {\n    let password = \"secret\";\n    println!(\"{}\", password);\n}\n"
  },
  "ext": {}
}
```

**预期结果**: 返回单段 JSON 文本，包含扫描结果、漏洞列表、修复建议等。

### 测试 patch_validate

在 Zed 中调用 `patch_validate` 工具，使用如下参数：

```json
{
  "version": 1,
  "root": "[@GitAIProject](file:///Users/huchen/Projects/Exercise/GitAICourses)",
  "policy": "bounded",
  "diff": "--- src/lib.rs\n+++ src/lib.rs\n@@ -1,1 +1,2 @@\n fn a() {}\n+fn new_function() {}\n"
}
```

**预期结果**: 返回单段 JSON 文本，包含验证结果、规范化后的 diff、风险列表等。

## 验证路径格式支持

Zed 会自动将项目路径转换为 Markdown 文件 URI 格式。你可以：

1. 打开 Zed 控制台（如果可用）
2. 查看传递给 MCP 工具的实际参数
3. 确认 `root` 参数格式为 `[@ProjectName](file:///Users/...)`

## 故障排查

### MCP 服务器未启动

检查 Zed 设置中的 `command` 路径是否正确：
```bash
# 确保 gitai 二进制文件存在
ls -la /Users/huchen/Projects/Exercise/GitAICourses/target/debug/gitai

# 确保 MCP 服务器能正常启动
/Users/huchen/Projects/Exercise/GitAICourses/target/debug/gitai mcp
```

### 工具未在列表中显示

1. 确认 MCP 服务器已成功连接
2. 检查 Zed 日志（`Cmd+Shift+I` 打开开发者工具）查看错误信息
3. 运行单元测试确认工具注册正确：
   ```bash
   cargo test --package gitai-mcp
   ```

### 路径格式错误

如果工具报告 "root must be an existing directory" 错误：

1. 确认传递的路径格式为 `[@ProjectName](file:///Users/...)`
2. 运行 `path_input` 测试确认路径解析正确：
   ```bash
   cargo test --package gitai-mcp path_input
   ```

## 自动化测试

项目提供了自动化测试脚本来验证 MCP 服务器功能：

```bash
# 运行 Python 测试脚本
python3 examples/test_ide_tools.py

# 运行 Rust 单元测试
cargo test --package gitai-mcp

# 运行集成测试
cargo test --package gitai-mcp --test ide_tools_integration_test
```

## 相关文档

- [MCP Protocol](https://modelcontextprotocol.io/)
- [GitAI README](../README.md)
- [GitAI API Documentation](../API.md)
- [GitAI Architecture](../ARCHITECTURE.md)
