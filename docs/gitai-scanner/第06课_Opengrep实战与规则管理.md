# 第06课 Opengrep 实战与规则管理

**版本**: v3.0+
**Commit**: `22637bd68ed5cc415f6d1d4029e6ef214c412157`
**模块**: gitai-scanner (opengrep) + gitai-mcp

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

> 注意：这里的 `opengrep` 指 **Semgrep 兼容** 的扫描引擎（支持 `--config` + `--json` 输出 Semgrep JSON）。
> 如果你本机的 `opengrep --help` 显示的是“代码搜索/grep 工具”（例如需要 `<PATTERN>`、有 `--output-format json` 但没有 `--json`），那不是我们需要的扫描引擎；
> 请改用正确的 opengrep/semgrep 并通过 `OPENGREP_BIN` 指向它。

## 从零到一实践步骤
1) 克隆规则并配置环境变量（如上）。
2) 启动 MCP：`cargo run -p gitai-cli -- mcp --once`，发起 `scan_opengrep` 请求，确认返回包含真实规则 ID。
3) 启动 Web：`cargo run -p gitai-cli -- web --addr 127.0.0.1:8080`，通过 `/scan/submit` 提交代码段，检查 `/scan/results` 是否出现 semgrep 规则。
4) 开启 webhook：`export SCAN_WEBHOOK_URL=http://127.0.0.1:8080/scan/ingest`，如需鉴权则设置 `SCAN_INGEST_TOKEN` 并在 MCP 环境/请求中附带 token。
5) 故障排查：若返回 fallback，检查 `OPENGREP_BIN` 可执行权限、规则目录是否存在、CLI 输出是否为 semgrep JSON。

## 提交提示
- 建议提交：`feat(scanner): integrate opengrep with semgrep-rules`。
