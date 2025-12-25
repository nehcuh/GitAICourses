# GitAI 故障排查指南

> **目标**：提供常见问题的诊断和解决方案

---

## 📋 目录

- [Web 服务问题](#web-服务问题)
- [扫描相关问题](#扫描相关问题)
- [MCP 连接问题](#mcp-连接问题)
- [构建和编译问题](#构建和编译问题)
- [性能问题](#性能问题)
- [配置问题](#配置问题)

---

## 🌐 Web 服务问题

### 无法启动 Web 服务

**症状**：
```bash
cargo run -p gitai-cli -- web
# 报错：Address already in use
```

**解决方案**：
1. 检查端口 8081 是否被占用：
   ```bash
   lsof -i :8081  # macOS
   netstat -tulpn | grep :8081  # Linux
   ```
2. 更改端口配置
3. 杀死占用端口的进程

### SSE 连接断开

**症状**：
- Web 页面无法实时更新
- SSE 连接频繁断开

**解决方案**：
1. 检查网络连接
2. 检查防火墙和代理设置
3. 增加超时时间
4. 检查服务端日志

### 认证失败

**症状**：
```json
{
  "error": "unauthorized"
}
```

**解决方案**：
1. 检查 Token 配置：
   ```bash
   export SCAN_INGEST_TOKEN=your-token
   export GUARD_TOKEN=your-token
   ```
2. 检查 Cookie 是否正确设置
3. 检查 Header 是否正确设置

---

## 🔍 扫描相关问题

### Opengrep 扫描失败

**症状**：
- 扫描结果不准确
- Opengrep 错误日志

**解决方案**：
1. 检查 Opengrep 是否安装：
   ```bash
   which opengrep
   ```
2. 检查 Opengrep 版本
3. 检查规则路径配置：
   ```bash
   export SEMGREP_RULES_PATH=/path/to/semgrep-rules
   ```
4. 查看详细的扫描日志：
   ```bash
   export RUST_LOG=debug
   cargo run -p gitai-cli -- scan ./src
   ```

### Tree-sitter 解析失败

**症状**：
- AST 解析错误
- 部分文件无法扫描

**解决方案**：
1. 检查 Tree-sitter 解析器是否支持该语言
2. 检查文件编码是否为 UTF-8
3. 查看详细的错误日志

### 扫描结果不准确

**症状**：
- 漏报（False Positive）
- 漏扫（False Negative）

**解决方案**：
1. 使用 `.gitaiignore` 文件过滤误报
2. 更新扫描规则
3. 检查规则路径是否正确
4. 检查扫描器配置

---

## 🤖 MCP 连接问题

### MCP 服务器无法启动

**症状**：
- Claude Desktop 无法连接
- 报错 "Connection refused"

**解决方案**：
1. 检查配置文件 `~/.claude/claude_desktop_config.json`：
   ```json
   {
     "mcpServers": [{
       "command": "/path/to/gitai-mcp",
       "args": ["--stdio"]
     }]
   }
   ```
2. 检查 `gitai-mcp` 二进制文件是否存在
3. 手动测试 MCP 服务器：
   ```bash
   /path/to/gitai-mcp --stdio
   ```
4. 查看详细的错误日志

### MCP 工具调用失败

**症状**：
- 工具调用超时
- 返回错误结果

**解决方案**：
1. 检查网络连接
2. 增加超时时间配置
3. 检查 API Token 是否正确
4. 查看详细的错误日志

---

## 🛠️ 构建和编译问题

### Cargo build 失败

**症状**：
```bash
cargo build
# 报错：error[E0433]: failed to resolve: ...
```

**解决方案**：
1. 更新 Rust 工具链：
   ```bash
   rustup update
   ```
2. 清理构建缓存：
   ```bash
   cargo clean
   cargo build
   ```
3. 检查网络连接（需要下载依赖）
4. 检查 Cargo.lock 文件是否是最新的

### clippy 警告

**症状**：
```bash
cargo clippy
# 报告很多警告
```

**解决方案**：
1. 查看警告详细信息
2. 修复代码问题
3. 允许某些警告（如果合理）

---

## ⚡ 性能问题

### 扫描速度慢

**症状**：
- 扫描大型项目需要很长时间
- 内存占用过高

**解决方案**：
1. 使用增量扫描（基于 git 变更）
2. 减少扫描文件数量
3. 使用并行扫描
4. 增加超时时间
5. 优化扫描规则

### Web 页面加载慢

**症状**：
- Web 页面加载慢
- API 响应慢

**解决方案**：
1. 检查服务器资源使用
2. 使用浏览器缓存
3. 优化数据库查询（如果使用）
4. 减少 API 返回数据量

---

## ⚙️ 配置问题

### 环境变量未生效

**症状**：
- 设置环境变量后不生效
- 配置与预期不符

**解决方案**：
1. 确认环境变量设置正确
2. 重启服务
3. 检查环境变量名称是否拼写正确
4. 检查是否有多个环境变量冲突

### 配置文件读取失败

**症状**：
- 配置文件无法读取
- 配置与预期不符

**解决方案**：
1. 检查配置文件路径
2. 检查配置文件格式
3. 检查配置文件权限
4. 查看详细的错误日志

---

## 📞 获取帮助

### 日志级别

启用详细日志：

```bash
export RUST_LOG=debug
cargo run -p gitai-cli -- web
```

### 提交 Issue

如果以上方法都无法解决问题，请提交 Issue，包含以下信息：

1. 环境信息：
   - 操作系统
   - Rust 版本：`rustc --version`
   - GitAI 版本：`gitai --version`

2. 错误信息：
   - 完整的错误消息
   - 堆栈跟踪（如果可用）
   - 相关的日志输出

3. 配置信息：
   - 环境变量
   - 配置文件

4. 复现步骤：
   - 如何触发问题
   - 期望的行为
   - 实际的行为

---

## 📚 相关资源

- [README.md](README.md) - 项目概述
- [ARCHITECTURE.md](ARCHITECTURE.md) - 技术架构
- [DEVELOPMENT.md](DEVELOPMENT.md) - 开发指南
- [API.md](API.md) - API 文档
- [DEPLOYMENT.md](DEPLOYMENT.md) - 部署指南
- [LEARNING_PATH.md](LEARNING_PATH.md) - 学习路径

---

**生成时间**：2025-12-25
