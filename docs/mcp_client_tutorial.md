# MCP 客户端教程（大纲）

> TODO: 后续补充完整内容和截图。本大纲先锁定结构，便于逐步填充。

## 1. 前置准备
- 构建二进制：`cargo build --offline --bins`
- 工作目录：仓库根
- 必备 env：`OPENGREP_BIN`, `SEMGREP_RULES_PATH`（如有）
- 协议版本：`--protocol-version=2024-11-05`

## 2. Zed Walkthrough
- 配置示例：命令、args、cwd、env
- 启动/重启 Zed + 查看 Output 日志
- 验证：`resources/list`、`tools/list`、调用 `scan_opengrep`
- 常见错误：路径解析、协议告警、auth 401

## 3. VSCode/Browser 通用配置
- MCP JSON 示例（命令/args/env/cwd）
- 如何在客户端侧校验工具列表、调用 echo/scan
- 日志与调试方式

## 4. 功能验证步骤
- 运行 `python3 examples/test_ide_tools.py`（或直接 JSON-RPC）
- 运行 `python3 examples/test_zed_mcp.py`（Zed 特定）
- 期望输出与判断标准

## 5. 故障排除矩阵
- 协议版本问题 → 显式指定
- 401 → token/cwd
- 路径解析失败 → 使用仓库根作为 cwd 或绝对路径
- 扫描无结果 → 检查规则路径/工作目录/文件过滤

## 6. 参考资料
- `docs/mcp_client_guide.md`（统一指引）
- `docs/ZED_MCP_SETUP.md`
- `docs/使用_MCP资源与提示词.md`
- `examples/test_zed_mcp.py`, `examples/test_ide_tools.py`
