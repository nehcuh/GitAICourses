# 第06课 Opengrep 实战与规则管理

## 知识点与目标
- Opengrep/semgrep-rules 集成：二进制、规则路径、环境变量。
- 扫描结果模型：`Vulnerability`（id/severity/title/description/remediation/location）。
- Fallback 策略：Opengrep 不可用时回退 Mock，追加 `SCAN_FALLBACK` 提示。
- Webhook 输出：`SCAN_WEBHOOK_URL` 推送到 Web `/scan/ingest`，可配合 `SCAN_INGEST_TOKEN`。

## 代码定位
- `gitai-scanner/src/lib.rs`: `OpengrepScanner::from_env`（默认规则目录 `~/.cache/semgrep-rules`），`scan_snippet`。
- MCP 工具：`gitai-mcp/src/tools/mock_scan.rs`（`scan_opengrep`）、测试 `gitai-mcp/tests/tools_test.rs`。
- 环境变量：
  - `OPENGREP_BIN`：opengrep 可执行路径。
  - `SEMGREP_RULES_PATH`：规则目录（可缺省，默认 `~/.cache/semgrep-rules`）。
  - `SCAN_WEBHOOK_URL`：POST 扫描结果到 Web。
  - `SCAN_INGEST_TOKEN`：Webhook 鉴权（`Authorization: Bearer` 或 `x-scan-token`）。

## 实战步骤
1. `git clone https://github.com/semgrep/semgrep-rules ~/.cache/semgrep-rules`
2. 设置环境：`OPENGREP_BIN=/path/to/opengrep`，`SEMGREP_RULES_PATH=~/.cache/semgrep-rules`
3. 调用 MCP `scan_opengrep` 或 Web `/scan/submit`，观察真实扫描结果。

## 提交提示
- 建议提交：`feat(scanner): integrate opengrep with semgrep-rules`。

