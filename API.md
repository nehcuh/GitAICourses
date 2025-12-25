# GitAI API 文档

> **目标**：提供 GitAI 各模块的 API 接口文档

> **状态**：🚧 文档构建中，部分 API 可能仍在开发中

---

## 📋 目录

- [HTTP API](#http-api)
- [MCP 工具 API](#mcp-工具-api)
- [CLI API](#cli-api)
- [Rust API](#rust-api)

---

## 🌐 HTTP API

### Web Server (gitai-web)

#### Scan API

##### GET /scan/dashboard
返回 Scan Dashboard 页面

##### GET /scan/results
获取扫描结果列表

**Query Parameters**:
- `limit` (int): 返回数量限制，默认 100
- `offset` (int): 偏移量，默认 0
- `auth` (string): 认证 token（可选）

**Response**:
```json
{
  "items": [
    {
      "scan_id": "scan-123",
      "ts_ms": 1735123456789,
      "engine": "native+mock",
      "used_fallback": false,
      "findings": [...]
    }
  ],
  "run_info": {
    "scan_id": "scan-123",
    "ts_ms": 1735123456789,
    "engine": "native+mock",
    "used_fallback": false,
    "warnings": [],
    "suppressed": []
  }
}
```

##### POST /scan/submit
提交代码进行扫描

**Headers**:
- `Content-Type`: `application/json`
- `X-GitAI-Token`: 认证 token（可选）

**Request Body**:
```json
{
  "code": "let password = \"123\";",
  "path": "src/main.rs"
}
```

**Response**:
```json
{
  "status": "ok",
  "scan_id": "scan-123",
  "findings": [...],
  "stats": {...}
}
```

##### POST /scan/ingest
通过 webhook 接收扫描结果

**Headers**:
- `Content-Type`: `application/json`
- `X-GitAI-Token`: 认证 token（如果配置）

**Request Body** (ScanEnvelopeV1):
```json
{
  "version": "scan_envelope_v1",
  "engine": "native+mock",
  "used_fallback": false,
  "remote_used": false,
  "warnings": [],
  "suppressed": [],
  "stats": {...},
  "findings": [...]
}
```

**Response**:
```json
{
  "status": "ok",
  "type": "envelope"
}
```

##### GET /scan/run
获取指定扫描的结果

**Query Parameters**:
- `scan_id`: 扫描 ID
- `auth`: 认证 token（可选）

**Response**:
```json
{
  "scan_id": "scan-123",
  "ts_ms": 1735123456789,
  "engine": "native+mock",
  "used_fallback": false,
  "fallback_reason": null,
  "remote_used": false,
  "warnings": [],
  "suppressed": [],
  "stats": {...},
  "findings": [...]
}
```

##### GET /scan/history
获取扫描历史

**Query Parameters**:
- `limit`: 返回数量限制，默认 100
- `offset`: 偏移量，默认 0
- `auth`: 认证 token（可选）

**Response**:
```json
{
  "items": [...]
}
```

##### GET /scan/events
SSE 端点，实时推送扫描结果更新

**Query Parameters**:
- `auth`: 认证 token（可选）

**Event Format**:
```json
{
  "type": "scan_result",
  "scan_id": "scan-123",
  "envelope": {...}
}
```

#### Guard API

##### GET /guard/dashboard
返回 Guard Dashboard 页面

##### GET /guard/results
获取 Guard 检查结果列表

**Response**:
```json
{
  "items": [
    {
      "report_id": "guard-123",
      "ts_ms": 1735123456789,
      "decision": {
        "status": "block",
        "fail_on": "error"
      },
      "scan": {...}
    }
  ]
}
```

##### POST /guard/ingest
通过 webhook 接收 Guard 检查结果

**Headers**:
- `Content-Type`: `application/json`
- `X-GitAI-Guard-Token`: Guard token（如果配置）

**Request Body** (GuardReport):
```json
{
  "report_id": "guard-123",
  "ts_ms": 1735123456789,
  "decision": {...},
  "scan": {...}
}
```

##### GET /guard/events
SSE 端点，实时推送 Guard 检查结果

**Event Format**:
```json
{
  "type": "guard_result",
  "report_id": "guard-123",
  "report": {...}
}
```

#### Arch API

##### POST /arch/graph
执行架构分析

**Request Body**:
```json
{
  "root": "/path/to/project",
  "target": "src/main.rs",
  "changed_files": ["src/main.rs", "src/lib.rs"],
  "auto_discover": true
}
```

**Response**:
```json
{
  "summary": "架构影响分析（architecture_summary）...",
  "auto_warnings": [],
  "granularity": "file",
  "impacts": [...],
  "symbol_graph": {...},
  "target": "src/main.rs"
}
```

##### GET /arch/events
SSE 端点，实时推送架构分析结果

---

## 🤖 MCP 工具 API

### scan_opengrep
扫描代码，返回漏洞

**输入**:
```json
{
  "code": "let password = \"123\";",
  "path": "src/main.rs"
}
```

**输出**:
```json
{
  "summary": "扫描结果（scan_opengrep）...",
  "findings": [...],
  "stats": {...},
  "envelope": {
    "version": "scan_envelope_v1",
    "engine": "native+mock",
    ...
  }
}
```

### architecture
分析代码架构和依赖关系

**输入**:
```json
{
  "root": "/path/to/project",
  "target": "src/main.rs",
  "changed_files": ["src/main.rs"],
  "auto_discover": true
}
```

**输出**:
```json
{
  "summary": "...",
  "auto_warnings": [],
  "granularity": "file",
  "impacts": [...],
  "symbol_graph": null
}
```

### suggest_fix
使用 AI 生成修复建议

**输入**:
```json
{
  "finding_id": "G-001",
  "code_snippet": "let password = \"123\";"
}
```

**输出**:
```json
{
  "prompt": "...",
  "code_snippets": [...]
}
```

### fetch_pr_requirements
获取 PR 需求

**输入**:
```json
{
  "pr_number": 123,
  "repo": "owner/repo"
}
```

**输出**:
```json
{
  "title": "PR Title",
  "body": "PR Description",
  "changed_files": ["src/main.rs"]
}
```

### validate_jsonl
验证 JSONL 文件

**输入**:
```json
{
  "file_path": "/path/to/scan.jsonl",
  "kind": "scan_envelope"
}
```

**输出**:
```json
{
  "valid": true,
  "errors": [],
  "summary": "All 50 lines valid"
}
```

---

## 🛠️ CLI API

### gitai scan
扫描代码

```bash
# 基本用法
gitai scan <path>

# 使用 opengrep
gitai scan --opengrep <path>

# 指定规则路径
gitai scan --rules /path/to/rules <path>
```

### gitai guard
Guard 检查

```bash
# 基本用法
gitai guard

# 指定 fail_on 策略
gitai guard --fail-on error

# 指定 PR
gitai guard --pr 123

# 指定分支
gitai guard --branch main
```

### gitai arch
架构分析

```bash
# 基本用法
gitai arch <path>

# 指定目标文件
gitai arch --target src/main.rs <path>

# 自动发现
gitai arch --auto-discover <path>
```

---

## 🦀 Rust API

### gitai-core

#### ScanEnvelopeV1
统一的扫描输出格式

```rust
pub struct ScanEnvelopeV1 {
    pub version: String,
    pub engine: String,
    pub used_fallback: bool,
    pub fallback_reason: Option<String>,
    pub remote_used: bool,
    pub warnings: Vec<String>,
    pub suppressed: Vec<SuppressedFinding>,
    pub stats: FindingStats,
    pub findings: Vec<Vulnerability>,
}
```

#### Vulnerability
漏洞数据结构

```rust
pub struct Vulnerability {
    pub id: String,
    pub severity: Severity,
    pub title: String,
    pub description: String,
    pub remediation: String,
    pub location: Location,
}
```

#### FindingStats
统计数据

```rust
pub struct FindingStats {
    pub critical: u32,
    pub high: u32,
    pub medium: u32,
    pub low: u32,
    pub total: u32,
}
```

### gitai-scanner

#### scan_pipeline
统一扫描流水线

```rust
pub async fn scan_pipeline(
    inputs: ScanInputs,
    config: PipelineConfig,
) -> Result<PipelineResult, PipelineError>
```

#### ScanInputs
扫描输入类型

```rust
pub enum ScanInputs {
    Snippet { code: String, path: String },
    Files(Vec<(String, String)>),
}
```

#### PipelineConfig
Pipeline 配置

```rust
pub struct PipelineConfig {
    pub remote_mode: RemoteScanMode,
    pub remote_client: Option<SastClient>,
    pub ignore_root: Option<PathBuf>,
}
```

---

## 🔐 认证

### Token 认证

所有 API 支持通过以下方式进行认证：

1. **HTTP Header**:
   - `X-GitAI-Token`: 认证 token

2. **URL Parameter**:
   - `auth`: 认证 token

3. **Cookie**:
   - `gitai_token`: 认证 token

### Token 获取

从环境变量读取：
```bash
export SCAN_INGEST_TOKEN=your-token
export GUARD_TOKEN=your-token
```

---

## 📝 API 版本

当前 API 版本：v1

---

**生成时间**：2025-12-25
