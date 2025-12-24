# 补充课：ScanEnvelope 契约与跨入口一致性

**Commit**: `22637bd68ed5cc415f6d1d4029e6ef214c412157`
**模块**: gitai-scanner (pipeline) + gitai-core (report)
**版本**: v0.3+

---

## 1. 背景与动机

### 1.1 问题：三入口不一致

在 GitAI 项目中，我们提供了三种扫描入口：

1. **CLI Guard** (`gitai-cli/src/guard.rs`) - 命令行 Guard 扫描
2. **MCP Tools** (`gitai-mcp/src/tools/*.rs`) - AI Agent 工具调用
3. **Web API** (`gitai-web/src/lib.rs`) - HTTP 接口

早期实现中，这三个入口各自实现了扫描逻辑，导致：

- **输出格式不统一**：CLI 使用 `ScanReport`，Web 使用自定义 JSON
- **扫描行为差异**：各入口的 fallback 机制、忽略规则处理不同
- **难以回归测试**：无法保证修改不会破坏某个入口
- **维护成本高**：相同逻辑在三处重复

### 1.2 解决方案：统一 Pipeline + 契约化输出

为此，我们引入了：

1. **统一扫描 Pipeline** (`gitai-scanner/src/pipeline.rs::scan_pipeline`)
   - 跨三入口共享的扫描编排逻辑
   - 确保 Native/Mock/Opengrep/Remote/SAST 的执行顺序一致
   - 统一处理 fallback、.gitaiignore、统计信息

2. **ScanEnvelopeV1 契约** (`gitai-core/src/report.rs`)
   - 版本化的输出格式（version 字段）
   - 机器可消费的结构化数据
   - 包含 engine/fallback/remote/stats/warnings/suppressed 等元信息

---

## 2. ScanEnvelopeV1 契约详解

### 2.1 数据结构

```rust
// gitai-core/src/report.rs:69-113
pub const SCAN_ENVELOPE_VERSION_V1: &str = "scan_envelope_v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanEnvelopeV1 {
    /// 版本标识，用于未来兼容性处理
    pub version: String,

    /// 使用的扫描引擎组合，如 "opengrep+native+mock"
    pub engine: String,

    /// 是否使用了 fallback 机制
    pub used_fallback: bool,

    /// Fallback 原因（如 OpengrepScanner::from_env failed）
    pub fallback_reason: Option<String>,

    /// 是否调用了远程 SAST
    pub remote_used: bool,

    /// 扫描过程中的警告信息（如 opengrep scan failed for xxx）
    pub warnings: Vec<String>,

    /// 被 .gitaiignore 抑制的 findings
    pub suppressed: Vec<SuppressedFinding>,

    /// 统计信息（按 severity 分组）
    pub stats: FindingStats,

    /// 最终的漏洞列表
    pub findings: Vec<Vulnerability>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FindingStats {
    pub critical: usize,
    pub high: usize,
    pub medium: usize,
    pub low: usize,
    pub total: usize,
}
```

### 2.2 设计理念

#### **版本化**
- `version` 字段允许未来格式演进
- 消费者可以根据 version 字段决定解析逻辑
- 未来可能推出 `ScanEnvelopeV2` 增强功能

#### **可追溯**
- `engine` 标签明确使用了哪些扫描器
- `used_fallback` + `fallback_reason` 解释是否降级
- `remote_used` 标识是否调用了外部 SAST
- `warnings` 记录扫描过程中的异常情况

#### **可审计**
- `suppressed` 记录被 .gitaiignore 忽略的 findings
- `stats` 提供按 severity 分组的汇总
- 完整保留所有 `findings` 的原始信息

### 2.3 使用示例

```json
{
  "version": "scan_envelope_v1",
  "engine": "opengrep+native+mock",
  "used_fallback": false,
  "fallback_reason": null,
  "remote_used": false,
  "warnings": [],
  "suppressed": [
    {
      "rule_id": "G-002",
      "path": "test.rs",
      "reason": ".gitaiignore rule: G-002"
    }
  ],
  "stats": {
    "critical": 0,
    "high": 2,
    "medium": 0,
    "low": 1,
    "total": 3
  },
  "findings": [
    {
      "id": "G-002",
      "rule_id": "G-002",
      "severity": "High",
      "message": "Hardcoded password detected",
      "path": "src/auth.rs",
      "start_line": 15,
      "end_line": 15,
      "code_snippet": "let password = \"admin123\";",
      "category": "security"
    }
  ]
}
```

---

## 3. 统一扫描 Pipeline 实现

### 3.1 执行流程

```rust
// gitai-scanner/src/pipeline.rs:137-290
pub async fn scan_pipeline(
    inputs: ScanInputs,
    config: PipelineConfig,
) -> Result<PipelineResult, PipelineError>
```

**执行顺序**（严格遵守）：

1. **Native Scanner** (Tree-sitter) - 始终运行
   - 快速 AST 检查，支持多语言语法
   - 扫描结构化代码模式（如 `let password = "..."`）

2. **Mock Scanner** (关键词) - 始终运行
   - 基于正则的简单匹配
   - 捕获 secrets、TODOs 等关键词

3. **Opengrep Scanner** - 可选
   - 如果 `OpengrepScanner::from_env()` 成功
   - 执行规则扫描（类似 Semgrep）
   - 失败时添加 fallback finding

4. **Remote SAST** - 条件触发
   - 根据 `RemoteScanMode` 决定：
     - `Off`: 不使用
     - `Auto`: Opengrep 不可用或失败时启用
     - `Always`: 始终使用
   - 调用 `gitai-devtools` 的 Mock SAST Server

5. **.gitaiignore 应用**
   - 从项目根目录加载 `.gitaiignore`
   - 抑制匹配的 findings
   - 记录到 `suppressed` 字段

6. **构造 ScanEnvelopeV1**
   - 汇总所有 findings
   - 计算统计信息
   - 生成 engine 标签
   - 设置 fallback 标志

### 3.2 关键设计

#### **输入抽象**

```rust
pub enum ScanInputs {
    Snippet { code: String, path: String },
    Files(Vec<(String, String)>),  // (path, code)
}
```

- **Snippet**: 单条代码片段扫描（MCP/Web 常用）
- **Files**: 多文件批量扫描（CLI Guard 常用）

#### **配置灵活性**

```rust
pub struct PipelineConfig {
    pub remote_mode: RemoteScanMode,
    pub remote_client: Option<SastClient>,
    pub ignore_root: Option<PathBuf>,
}
```

- 支持不同的远程扫描策略
- 允许注入自定义 SAST 客户端（测试友好）
- 可指定 .gitaiignore 根路径

#### **错误处理策略**

- **Best Effort**: 单个扫描器失败不中断整体流程
- **Fallback**: Opengrep 失败时自动降级到 Native+Mock
- **Warnings**: 所有异常都记录到 `warnings` 字段
- **Never Crash**: Pipeline 内部捕获所有异常，返回完整 envelope

---

## 4. 跨入口一致性验证

### 4.1 测试脚本

我们提供了两个测试脚本验证三入口一致性：

#### **统一 Pipeline 测试** (`scripts/test_unified_pipeline.sh`)

测试 `scan_pipeline` 函数本身的行为：

```bash
bash scripts/test_unified_pipeline.sh
```

覆盖：
- Snippet 扫描基础功能
- 多文件扫描
- Opengrep fallback 场景
- .gitaiignore 应用
- ScanEnvelopeV1 字段完整性
- 统计信息准确性

#### **跨入口一致性测试** (`scripts/test_cross_entry_consistency.sh`)

测试 CLI/MCP/Web 三入口对同一输入的一致性：

```bash
bash scripts/test_cross_entry_consistency.sh
```

覆盖：
- Web API `/scan/submit` 扫描
- MCP `scan_opengrep` 工具调用
- CLI `guard` 命令扫描
- 对比 engine 标签、findings 数量、stats、version 字段

### 4.2 验收标准

三入口对同一输入必须满足：

1. **version** 字段均为 `"scan_envelope_v1"`
2. **engine** 标签一致（至少都包含 `native+mock`）
3. **findings** 数量基本一致（差异 ≤ 1）
4. **stats.total** 等于 `findings.len()`
5. 关键 findings（如 G-002 password）在三者中都存在

### 4.3 复现步骤

#### **场景：扫描硬编码密码**

**测试代码**：
```rust
let password = "123";
let api_key = "secret";
```

**预期结果**：

| 入口 | engine | findings | G-002 | G-003 |
|------|--------|----------|-------|-------|
| CLI | `opengrep+native+mock` | ≥2 | ✓ | ✓ |
| MCP | `opengrep+native+mock` | ≥2 | ✓ | ✓ |
| Web | `opengrep+native+mock` | ≥2 | ✓ | ✓ |

**验证命令**：

```bash
# 1. 启动 Web 服务器
cargo build
./target/debug/gitai-cli web --addr 127.0.0.1:8080 &

# 2. 测试 Web API
curl -X POST http://127.0.0.1:8080/scan/submit \
  -H "Content-Type: application/json" \
  -d '{"code": "let password = \"123\";", "path": "test.rs"}' \
  | jq '.'

# 3. 测试 MCP
cat <<EOF | ./target/debug/gitai-cli mcp --once
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "tools/call",
  "params": {
    "name": "scan_opengrep",
    "arguments": {
      "code": "let password = \"123\";",
      "path": "test.rs"
    }
  }
}
EOF

# 4. 测试 CLI Guard
mkdir /tmp/gitai-test
echo 'let password = "123";' > /tmp/gitai-test/test.rs
./target/debug/gitai-cli guard --root /tmp/gitai-test --format json
```

---

## 5. 回归测试指南

### 5.1 开发流程

**修改扫描逻辑后，必须执行**：

1. **运行单元测试**
   ```bash
   cargo test -p gitai-scanner
   ```

2. **运行统一 Pipeline 测试**
   ```bash
   bash scripts/test_unified_pipeline.sh
   ```

3. **运行跨入口一致性测试**
   ```bash
   bash scripts/test_cross_entry_consistency.sh
   ```

4. **手动验证关键场景**
   - 单文件 snippet 扫描
   - 多文件批量扫描
   - .gitaiignore 抑制
   - Opengrep fallback

### 5.2 破坏性变更检测

如果测试失败，检查：

1. **engine 标签是否一致**
   - 查看 `build_engine_label()` 函数是否被修改
   - 确认 Opengrep/Remote 状态判断逻辑

2. **findings 数量差异**
   - 查看是否修改了扫描器规则
   - 确认 .gitaiignore 规则是否一致

3. **stats 统计不准确**
   - 检查 `FindingStats::from_findings()` 逻辑
   - 确认 severity 映射是否正确

### 5.3 版本演进指南

**如果需要修改 ScanEnvelope 格式**：

1. **创建新版本**
   ```rust
   pub const SCAN_ENVELOPE_VERSION_V2: &str = "scan_envelope_v2";

   #[derive(Debug, Clone, Serialize, Deserialize)]
   pub struct ScanEnvelopeV2 {
       pub version: String,
       // ... 新字段 ...
   }
   ```

2. **保持向后兼容**
   - `scan_pipeline` 继续返回 V1
   - 新增 `scan_pipeline_v2` 函数
   - 提供转换函数 `V1::into_v2()`

3. **更新消费者**
   - CLI/MCP/Web 根据需求选择版本
   - 测试脚本增加 V2 验证

---

## 6. 实战案例

### 6.1 案例 1：Opengrep 不可用场景

**场景**：CI 环境中未安装 Opengrep

**行为**：
```rust
// OpengrepScanner::from_env() 失败
let (opengrep_scanner, opengrep_available) = match OpengrepScanner::from_env() {
    Ok(s) => (Some(s), true),
    Err(err) => {
        tracing::warn!(error = %err, "opengrep unavailable");
        (None, false)  // ← 触发 fallback
    }
};

// 添加 fallback finding
if !opengrep_available {
    findings.push(crate::opengrep_fallback_finding(
        ScannerError::BinaryMissing("opengrep not configured".to_string()),
        &fallback_path,
    ));
}

// 构造 envelope
let envelope = ScanEnvelopeV1::new(
    "native+mock".to_string(),  // ← engine 不包含 opengrep
    true,                        // ← used_fallback = true
    Some("OpengrepScanner::from_env failed; used native+mock".to_string()),
    false,
    warnings,
    suppressed,
    filtered_findings,
);
```

**结果**：
- `engine = "native+mock"`
- `used_fallback = true`
- `fallback_reason = "OpengrepScanner::from_env failed; used native+mock"`
- 仍然返回扫描结果（降级但不失败）

### 6.2 案例 2：.gitaiignore 抑制

**.gitaiignore 文件**：
```gitignore
# 忽略测试文件中的 G-002
G-002  test/  *.test.ts

# 忽略所有 TODOs
G-003
```

**扫描 `test/auth.test.ts`**：
```typescript
const password = "admin"; // G-002
// TODO: fix this later  // G-003
```

**结果**：
```json
{
  "findings": [],  // 空（两个都被抑制）
  "suppressed": [
    {
      "rule_id": "G-002",
      "path": "test/auth.test.ts",
      "reason": ".gitaiignore rule: G-002 test/ *.test.ts"
    },
    {
      "rule_id": "G-003",
      "path": "test/auth.test.ts",
      "reason": ".gitaiignore rule: G-003"
    }
  ],
  "stats": {
    "total": 0,
    "high": 0,
    "low": 0
  }
}
```

### 6.3 案例 3：远程 SAST 触发

**场景**：Opengrep 扫描失败，自动切换到 Remote SAST

```rust
let opengrep_failed = true;
let should_use_remote = match config.remote_mode {
    RemoteScanMode::Auto => !opengrep_available || opengrep_failed,  // ← 触发
    _ => false,
};
```

**调用远程 SAST**：
```rust
if let Some(remote) = &config.remote_client {
    match remote.scan(&SastScanRequest::new(remote_inputs)).await {
        Ok(resp) => {
            remote_used = true;  // ← 标记已使用
            findings.extend(resp.findings);
            remote_warnings.extend(resp.warnings);
        }
        Err(err) => {
            findings.push(remote_sast_fallback_finding(err, &fallback_path));
        }
    }
}
```

**结果**：
- `engine = "remote+native+mock"`（opengrep 失败，remote 补位）
- `remote_used = true`
- 仍然返回扫描结果（多层 fallback）

---

## 7. 总结

### 7.1 关键要点

1. **统一 Pipeline** 是核心
   - 三入口共享 `scan_pipeline` 函数
   - 确保扫描逻辑的唯一来源

2. **ScanEnvelopeV1** 是契约
   - 版本化的输出格式
   - 机器可消费的结构化数据
   - 完整的元信息和统计

3. **测试脚本** 是保障
   - `test_unified_pipeline.sh` 验证 pipeline 行为
   - `test_cross_entry_consistency.sh` 验证三入口一致性
   - 任何修改都必须通过这两个测试

4. **Best Effort** 是策略
   - 单个扫描器失败不中断整体流程
   - 多层 fallback 机制（Opengrep → Remote → Native+Mock）
   - 始终返回可用的扫描结果

### 7.2 后续改进方向

1. **并发扫描优化**
   - 当前文件扫描是串行的
   - 可使用 `tokio::spawn_blocking` 或 `rayon` 并行化

2. **增量扫描**
   - 缓存已扫描文件
   - 只扫描变更的文件

3. **ScanEnvelopeV2**
   - 增加扫描耗时字段
   - 增加文件哈希（用于缓存）
   - 增加规则版本信息

4. **流式输出**
   - 大型项目扫描时，边扫描边返回结果
   - 与 SSE 事件模型结合

---

## 8. 参考文档

- **Pipeline 实现**: `gitai-scanner/src/pipeline.rs`
- **契约定义**: `gitai-core/src/report.rs:69-113`
- **Web 集成**: `gitai-web/src/lib.rs:scan_events`
- **MCP 工具**: `gitai-mcp/src/tools/scan_opengrep.rs`
- **测试脚本**:
  - `scripts/test_unified_pipeline.sh`
  - `scripts/test_cross_entry_consistency.sh`

---

**文档版本**: v1.0
**最后更新**: 2025-12-23
**维护者**: GitAI Team
