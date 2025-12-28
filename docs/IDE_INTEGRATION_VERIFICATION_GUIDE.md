# IDE 集成验证测试指南

本指南将一步步引导你在 Zed 编辑器中验证 GitAI MCP 服务器的集成。

## 前置条件

- ✅ GitAI MCP 服务器已编译
- ✅ Zed 编辑器已安装
- ✅ `ide_guard` 和 `patch_validate` 工具已实现
- ✅ Markdown 文件 URI 格式支持已添加

---

## 步骤 1: 重新构建 GitAI

确保使用最新的代码构建 `gitai` 二进制文件：

```bash
cd /Users/huchen/Projects/Exercise/GitAICourses
cargo build --package gitai
```

预期输出：
```
   Compiling gitai-mcp v0.1.0
   Compiling gitai v0.1.0
    Finished `dev` profile
```

验证二进制文件：
```bash
ls -la target/debug/gitai
```

---

## 步骤 2: 验证 Zed MCP 配置

检查 Zed 的 MCP 配置：

```bash
cat ~/.config/zed/settings.json | grep -A 15 "mcp"
```

预期配置：
```json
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
```

**注意**：确保 `command` 路径与你的实际项目路径一致。

---

## 步骤 3: 重启 Zed

完全退出 Zed 编辑器，然后重新打开它。

**为什么需要重启？**
- Zed 在启动时加载 MCP 配置
- 重启确保新的配置生效

---

## 步骤 4: 验证 MCP 服务器启动

打开 Zed 后，检查是否看到 GitAI MCP 服务器启动的迹象。

**方法 1: 查看日志（如果有 MCP 面板）**
- 打开 Zed 的 MCP 面板
- 查看是否显示 `gitai` 服务器
- 状态应该为 "connected" 或 "active"

**方法 2: 使用开发者工具（`Cmd+Shift+I`）**
- 打开 Zed 的开发者控制台
- 搜索 "MCP" 或 "gitai"
- 应该看到类似以下的日志：
  ```
  [INFO] gitai: MCP server ready on stdio ...
  ```

**方法 3: 查看工具列表（见步骤 5）**
- 如果工具列表中包含 GitAI 工具，说明 MCP 服务器已成功启动

---

## 步骤 5: 验证工具可用性

在 Zed 中检查 `ide_guard` 和 `patch_validate` 工具是否可用。

### 方法 1: 通过命令面板

1. 按 `Cmd+Shift+P` (macOS) 或 `Ctrl+Shift+P` (Linux/Windows) 打开命令面板
2. 搜索 "MCP" 或 "tools"
3. 应该能看到与 MCP 相关的命令

### 方法 2: 通过 AI 助手面板

1. 按 `Cmd+L` 打开 AI 助手
2. 尝试请求使用 GitAI 工具
3. 如果 Zed 支持 MCP 工具列表，应该能看到可用的工具

### 方法 3: 通过 Zed MCP 配置界面（如果可用）

1. 打开 Zed 设置 (`Cmd+,`)
2. 找到 MCP 相关设置
3. 查看已连接的服务器列表
4. 应该能看到 `gitai` 服务器及其工具列表

**预期工具列表**：
- `ide_guard` - IDE 友好的安全扫描工具
- `patch_validate` - 补丁验证和规范化工具
- `architecture_graph` - 架构图工具
- `architecture_summary` - 架构摘要工具
- `suggest_fix` - 修复建议工具
- 等其他工具...

---

## 步骤 6: 测试 `ide_guard` 工具

### 6.1 准备测试代码

创建一个包含简单安全问题的测试文件：

```bash
cat > /tmp/test_security.rs << 'EOF'
fn main() {
    // 测试 1: 硬编码密码
    let password = "secret123";
    println!("Password: {}", password);
    
    // 测试 2: 硬编码 API 密钥
    let api_key = "sk-1234567890abcdef";
    println!("API Key: {}", api_key);
    
    // 测试 3: Shell 命令执行
    use std::process::Command;
    Command::new("sh").arg("-c").arg("echo hello").spawn().unwrap();
}
EOF
```

### 6.2 在 Zed 中调用 `ide_guard`

**方法 1: 通过 AI 助手直接调用**

如果 Zed 的 AI 助手支持 MCP 工具调用，你可以输入：

```
请使用 ide_guard 工具扫描以下代码的安全问题：
[粘贴上面的测试代码]
```

**方法 2: 通过 MCP 工具调用格式**

如果 Zed 允许直接调用 MCP 工具，使用以下格式：

```json
{
  "name": "ide_guard",
  "arguments": {
    "version": 1,
    "event": "manual_scan",
    "root": "[@TestProject](file:///tmp/test)",
    "snippet": {
      "path": "test_security.rs",
      "code": "fn main() {\n    let password = \"secret123\";\n    println!(\"Password: {}\", password);\n}"
    },
    "threshold_severity": "medium",
    "include_snippets": true
  }
}
```

**预期结果**：
- `ide_guard` 返回安全扫描结果
- 应该检测到以下问题：
  - 硬编码密码 (`hardcoded_secret`)
  - 硬编码 API 密钥 (`hardcoded_secret`)
  - Shell 命令执行 (`introduces_shell_execution`)

---

## 步骤 7: 测试 `patch_validate` 工具

### 7.1 准备测试补丁

创建一个简单的测试补丁：

```diff
--- src/lib.rs
+++ src/lib.rs
@@ -1,1 +1,2 @@
 fn main() {}
+fn new_function() {}
+
+fn add_api_key() {
+    let key = "sk-live-123456";
+    println!("Key: {}", key);
+}
```

### 7.2 在 Zed 中调用 `patch_validate`

使用以下 MCP 工具调用格式：

```json
{
  "name": "patch_validate",
  "arguments": {
    "version": 1,
    "root": "[@MyProject](file:///Users/huchen/Projects/Exercise/GitAICourses)",
    "diff": "--- src/lib.rs\n+++ src/lib.rs\n@@ -1,1 +1,2 @@\n fn main() {}\n+fn new_function() {}"
  },
  "policy": "bounded"
  }
}
```

**预期结果**：
- `patch_validate` 返回验证结果
- 应该检测到 `introduces_hardcoded_secret` 风险（因为添加了 API 密钥）
- 返回格式化的 diff

---

## 步骤 8: 验证 Markdown 文件 URI 格式支持

这是最关键的一步！验证 Zed 传递的项目路径格式是否被正确处理。

### 8.1 测试 Markdown URI

使用 Zed 的项目路径格式调用工具：

```json
{
  "name": "ide_guard",
  "arguments": {
    "version": 1,
    "event": "manual_scan",
    "root": "[@GitAIProject](file:///Users/huchen/Projects/Exercise/GitAICourses)",
    "snippet": {
      "path": "src/main.rs",
      "code": "fn main() {\n    let x = 1;\n}"
    },
    "threshold_severity": "medium",
    "include_snippets": true
  }
}
```

**预期结果**：
- 工具成功解析 Markdown 文件 URI
- 正确识别项目根目录
- 返回有效的扫描结果

**如果失败**：
- 可能的错误：`root must be an existing directory`
- 检查错误消息中的路径格式
- 确认路径格式为 `[@ProjectName](file:///Users/...)`

### 8.2 对比不同路径格式

测试三种路径格式都应该工作：

| 格式 | 示例 | 预期结果 |
|------|------|---------|
| 普通路径 | `/Users/huchen/Projects/...` | ✅ 成功 |
| File URI | `file:///Users/huchen/Projects/...` | ✅ 成功 |
| Markdown URI | `[@Project](file:///Users/huchen/Projects/...)` | ✅ 成功 |

---

## 步骤 9: 故障排查

### 问题 1: Zed 看不到 GitAI 工具

**可能原因**：
- MCP 服务器未正确配置
- 二进制文件路径错误
- Zed 版本不支持 MCP

**解决方法**：
1. 检查 `~/.config/zed/settings.json` 中的 MCP 配置
2. 验证 `gitai` 二进制文件存在：
   ```bash
   ls -la /Users/huchen/Projects/Exercise/GitAICourses/target/debug/gitai
   ```
3. 手动启动 MCP 服务器测试：
   ```bash
   /Users/huchen/Projects/Exercise/GitAICourses/target/debug/gitai mcp
   ```
4. 检查 Zed 是否支持 MCP（需要最新版本）

### 问题 2: 工具调用失败

**可能原因**：
- 路径格式不支持
- 项目根目录不存在
- 环境变量未配置

**解决方法**：
1. 查看错误消息
2. 使用普通路径格式测试：
   ```json
   {
     "root": "/Users/huchen/Projects/Exercise/GitAICourses",
     ...
   }
   ```
3. 检查环境变量：
   ```bash
   echo $OPENGREP_BIN
   echo $SEMGREP_RULES_PATH
   ```

### 问题 3: 路径格式错误

**错误消息**：
```
"root must be an existing directory. Got: '[@Project](file:///...)'"
```

**解决方法**：
- 确保使用了最新编译的 `gitai` 二进制文件
- 检查 `patch_validate` 是否支持 Markdown 文件 URI：
  ```bash
  cargo test --package gitai-mcp normalizes_markdown_with_file_uri
  ```

### 问题 4: 工具超时

**错误消息**：
```
"Scan timed out by budget_ms"
```

**解决方法**：
- 增加 `budget_ms` 参数（默认 2000ms）
- 检查 `OPENGREP_BIN` 环境变量
- 使用较小的代码片段进行测试

---

## 步骤 10: 快速验证脚本

如果你想在命令行中快速测试 MCP 工具（不通过 IDE），可以使用项目的测试脚本：

```bash
# 运行 IDE 工具集成测试
python3 examples/test_ide_tools.py

# 运行 Zed 特定格式测试
python3 examples/test_zed_mcp.py

# 运行真实场景测试
python3 examples/test_real_world_scenarios.py
```

---

## 步骤 11: 验证完成检查清单

- [ ] `gitai` 二进制文件已成功编译
- [ ] Zed MCP 配置正确
- [ ] Zed 已重启
- [ ] MCP 服务器已启动（查看日志）
- [ ] `ide_guard` 工具在工具列表中
- [ ] `patch_validate` 工具在工具列表中
- [ ] 可以成功调用 `ide_guard`
- [ ] 可以成功调用 `patch_validate`
- [ ] Markdown 文件 URI 格式被正确支持
- [ ] 所有路径格式都能正常工作
- [ ] 错误处理和日志输出正常

---

## 附录：参考资源

### Zed MCP 文档

- [Zed Editor Documentation](https://zed.dev/docs)
- [MCP Protocol](https://modelcontextprotocol.io/)
- [Zed MCP Setup Guide](ZED_MCP_SETUP.md)

### GitAI 文档

- 统一指引：[`docs/mcp_client_guide.md`](mcp_client_guide.md)

- [GitAI README](../README.md)
- [GitAI API Documentation](../API.md)
- [IDE Integration Summary](IDE_INTEGRATION_SUMMARY.md)
- [IDE Integration Complete](IDE_INTEGRATION_COMPLETE.md)
- [IDE Host MCP Config Spec](plans/2025-12-26-ide-host-mcp-config-spec.md)

### 测试脚本

- [test_ide_tools.py](../examples/test_ide_tools.py) - 基础 MCP 工具测试
- [test_zed_mcp.py](../examples/test_zed_mcp.py) - Zed 特定格式测试
- [test_real_world_scenarios.py](../examples/test_real_world_scenarios.py) - 真实场景测试

---

## 下一步

验证通过后，你可以在 Zed 中：
1. 使用 AI 助手自动调用 `ide_guard` 进行代码安全扫描
2. 使用 AI 助手自动调用 `patch_validate` 验证代码补丁
3. 集成到你的开发工作流中
4. 根据需要调整配置和工具参数

祝测试顺利！🚀
