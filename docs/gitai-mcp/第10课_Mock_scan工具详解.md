# 第10课: Mock_scan 工具详解

> **目标**：深入理解 `mock_scan` 工具的实现，掌握统一 Scan Pipeline 的使用

---

## 📋 本课目标

完成本课后，你将能够：
- ✅ 理解统一 Scan Pipeline 的架构和设计
- ✅ 掌握多扫描器（Native、Mock、Opengrep、Remote）的集成
- ✅ 理解 .gitaiignore 规则的应用
- ✅ 掌握 ScanEnvelopeV1 的生成和使用
- ✅ 理解 Webhook 推送的实现

---

## 🏗️ 统一 Scan Pipeline 架构

### 设计目标

1. **一致性**：CLI、MCP、Web 对同一输入产生相同的输出
2. **可扩展性**：支持多种扫描器的组合
3. **智能回退**：当主要扫描器不可用时，自动回退到备用方案
4. **规则过滤**：支持 .gitaiignore 过滤误报

### 扫描器组合

```
输入（代码片段）
    ↓
1. Native Scanner (Tree-sitter) - 始终运行
    ↓
2. Mock Scanner (关键词）- 始终运行
    ↓
3. Opengrep Scanner - 可选
    ↓
4. Remote Scanner (SAST) - 可选
    ↓
5. .gitaiignore 过滤 - 如果配置
    ↓
6. 生成 ScanEnvelopeV1
```

---

## 🔍 扫描器实现

### 1. Native Scanner (Tree-sitter)

**职责**：AST 级别的静态分析

**实现**：
```rust
use gitai_scanner::native::NativeScanner;

fn run_native_scanner(code: &str, path: &str) -> Vec<Vulnerability> {
    let scanner = NativeScanner::new();
    let path_buf = PathBuf::from(path);
    scanner.scan_file(&path_buf, code)
}
```

**优势**：
- ✅ 高度准确：AST 级别的分析，误报少
- ✅ 语言感知：理解语言语义
- ✅ 增量友好：Tree-sitter 支持增量解析

**劣势**：
- ⚠️ 覆盖范围有限：需要为每种语言编写规则
- ⚠️ 性能相对较慢：AST 解析较耗时

### 2. Mock Scanner (关键词)

**职责**：关键词匹配（secrets、TODOs 等）

**实现**：
```rust
use gitai_scanner::mock::MockScanner;

fn run_mock_scanner(code: &str, path: Option<&str>) -> Vec<Vulnerability> {
    MockScanner::scan_snippet(code, path)
}
```

**优势**：
- ✅ 性能高：正则匹配很快
- ✅ 覆盖范围广：可以匹配各种模式
- ✅ 易于扩展：添加新的关键词规则简单

**劣势**：
- ⚠️ 误报较多：正则匹配不够准确
- ⚠️ 上下文缺失：不考虑代码语义

### 3. Opengrep Scanner

**职责**：基于 Semgrep 的扫描

**实现**：
```rust
use gitai_scanner::OpengrepScanner;

async fn run_opengrep_scanner(
    scanner: &OpengrepScanner,
    code: &str,
    path: &str,
) -> Result<Vec<Vulnerability>, ScannerError> {
    scanner.scan_snippet(code, path).await
}
```

**优势**：
- ✅ 规则丰富：Semgrep 有大量现成规则
- ✅ 社区活跃：规则更新快
- ✅ 性能优化：Semgrep 有很多性能优化

**劣势**：
- ⚠️ 依赖外部二进制：需要安装 Opengrep
- ⚠️ 配置复杂：需要配置规则路径

### 4. Remote Scanner (SAST)

**职责**：调用远程 SAST 服务进行扫描

**实现**：
```rust
use gitai_devtools::sast::{SastClient, SastScanRequest, SastScanInput};

async fn run_remote_scanner(
    client: &SastClient,
    code: &str,
    path: &str,
) -> Result<Vec<Vulnerability>, String> {
    let request = SastScanRequest::new(vec![SastScanInput {
        path: path.to_string(),
        code: code.to_string(),
    }]);
    
    let response = client.scan(&request).await?;
    Ok(response.findings)
}
```

**优势**：
- ✅ 无需本地资源：使用云端计算能力
- ✅ 功能强大：云端 SAST 服务功能完善

**劣势**：
- ⚠️ 网络依赖：需要稳定的网络连接
- ⚠️ 成本高：云端 SAST 服务通常收费

---

## 🛡️ .gitaiignore 规则应用

### .gitaiignore 语法

```gitignore
# 忽略所有测试文件的密码问题
**/test/**.rs:
  id: password-secret-*
  enabled: true

# 忽略 src/config.rs 中的硬编码密钥
src/config.rs:
  id: password-hardcoded
  enabled: true

# 忽略 node_modules 中的安全问题
node_modules/**
  enabled: false
```

### .gitaiignore 应用流程

```rust
use gitai_scanner::{GitAiIgnore, apply_gitaiignore_if_configured};

fn apply_ignore_rules(
    findings: Vec<Vulnerability>,
    root: Option<&Path>,
) -> (Vec<Vulnerability>, Vec<SuppressedFinding>, Vec<String>) {
    // 调用 apply_gitaiignore_if_configured
    apply_gitaiignore_if_configured(findings, root)
        .unwrap_or_else(|(findings, suppressed, warnings)| {
            (findings, suppressed, warnings)
        })
}
```

---

## 📊 ScanEnvelopeV1 生成

### 定义

```rust
use gitai_core::{ScanEnvelopeV1, FindingStats, Vulnerability, SuppressedFinding};

fn build_envelope(
    engine: String,
    used_fallback: bool,
    fallback_reason: Option<String>,
    remote_used: bool,
    warnings: Vec<String>,
    suppressed: Vec<SuppressedFinding>,
    findings: Vec<Vulnerability>,
) -> ScanEnvelopeV1 {
    ScanEnvelopeV1::new(
        engine,
        used_fallback,
        fallback_reason,
        remote_used,
        warnings,
        suppressed,
        findings,
    )
}
```

### 字段说明

| 字段 | 说明 |
|------|------|
| `version` | 版本标识，固定为 `"scan_envelope_v1"` |
| `engine` | 扫描引擎标识，如 `"native+mock"` |
| `used_fallback` | 是否使用了回退方案 |
| `fallback_reason` | 回退原因，如 `"opengrep unavailable"` |
| `remote_used` | 是否使用了远程扫描 |
| `warnings` | 扫描过程中的警告 |
| `suppressed` | 被 .gitaiignore 忽略的漏洞 |
| `stats` | 统计信息（critical、high、medium、low） |
| `findings` | 扫描结果（漏洞列表） |

---

## 🔄 Webhook 推送

### Webhook 实现

```rust
async fn post_scan_webhook(
    url: String,
    token: Option<String>,
    envelope: &ScanEnvelopeV1,
) -> String {
    // 构建请求
    let client = reqwest::Client::new();
    let request = client.post(&url);
    
    // 添加认证
    if let Some(t) = token {
        request = request.header("X-GitAI-Token", t);
    }
    
    // 发送请求
    let response = request.json(envelope).send().await;
    
    match response {
        Ok(resp) => {
            if resp.status().is_success() {
                "Webhook: success".to_string()
            } else {
                format!("Webhook: HTTP {}", resp.status())
            }
        },
        Err(e) => format!("Webhook: failed: {}", e),
    }
}
```

### Webhook 配置

```bash
# 设置 Webhook URL
export SCAN_WEBHOOK_URL=http://127.0.0.1:8080/scan/ingest

# 设置 Webhook Token（可选）
export SCAN_INGEST_TOKEN=your-token
```

---

## 🛠️ Mock_scan Tool 实现

### Tool 定义

```rust
use gitai_mcp::tool::{Tool, ToolError};
use gitai_scanner::{
    PipelineConfig, RemoteScanMode, ScanInputs, scan_pipeline,
};
use serde_json::Value;

pub struct MockScanTool {
    config: PipelineConfig,
}

impl MockScanTool {
    pub fn new() -> Self {
        Self {
            config: PipelineConfig {
                remote_mode: RemoteScanMode::Auto,
                remote_client: None,
                ignore_root: None,
            },
        }
    }
}

#[async_trait]
impl Tool for MockScanTool {
    fn name(&self) -> &str {
        "scan_opengrep"
    }

    fn description(&self) -> &str {
        "Returns vulnerabilities via unified scan pipeline (Opengrep if configured, Native/Tree-sitter, Mock keywords). Now outputs ScanEnvelopeV1 for consistency across CLI/MCP/Web."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "code": {
                    "type": "string",
                    "description": "Code to scan"
                },
                "path": {
                    "type": "string",
                    "description": "File path (optional)"
                },
                "changed_files": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Changed files (optional, for gitai-guard)"
                }
            },
            "required": ["code"]
        })
    }

    async fn execute(&self, input: Value) -> Result<Value, ToolError> {
        // 1. 反序列化输入
        let code = input.get("code")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ToolError::InvalidInput("code is required".to_string()))?;
        
        let path = input.get("path")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        
        // 2. 构造输入
        let inputs = match (code, path) {
            (Some(code), Some(path)) => {
                ScanInputs::Snippet {
                    code: code.to_string(),
                    path: path.clone(),
                }
            },
            (Some(code), None) => {
                // 如果没有路径，使用默认路径
                ScanInputs::Snippet {
                    code: code.to_string(),
                    path: "untitled".to_string(),
                }
            },
            (None, Some(path)) => {
                // 如果没有代码，从文件读取
                let content = tokio::fs::read_to_string(path).await
                    .map_err(|e| ToolError::InvalidInput(
                        format!("Failed to read file: {}", e)
                    ))?;
                ScanInputs::Snippet {
                    code: content,
                    path: path.clone(),
                }
            },
            (None, None) => {
                return Err(ToolError::InvalidInput("code is required".to_string()));
            },
        };

        // 3. 执行扫描
        let pipeline_result = scan_pipeline(inputs, self.config.clone())
            .await
            .map_err(|e| ToolError::ExecutionFailed(e.to_string()))?;

        let envelope = pipeline_result.envelope;

        // 4. Webhook 推送
        let webhook_note = match std::env::var("SCAN_WEBHOOK_URL") {
            Ok(url) if !url.trim().is_empty() => {
                let token = std::env::var("SCAN_INGEST_TOKEN").ok();
                post_scan_webhook(url, token, &envelope).await
            },
            Ok(_) => "Webhook: disabled (empty SCAN_WEBHOOK_URL)".to_string(),
            Err(_) => "Webhook: disabled (set SCAN_WEBHOOK_URL=http://127.0.0.1:8080/scan/ingest)".to_string(),
        };

        // 5. 生成总结
        let summary = format_scan_summary(&envelope, &webhook_note);

        // 6. 构造输出
        let json_text = serde_json::to_string_pretty(&envelope)
            .unwrap_or_else(|_| "[]".to_string());

        Ok(json!({
            "summary": summary,
            "findings": envelope.findings,
            "envelope": envelope,
            "stats": envelope.stats,
            "engine": envelope.engine,
            "used_fallback": envelope.used_fallback,
            "remote_used": envelope.remote_used,
            "webhook": webhook_note,
        }))
    }
}

fn format_scan_summary(envelope: &ScanEnvelopeV1, webhook_note: &str) -> String {
    let files: Vec<String> = envelope.findings.iter()
        .map(|f| f.location.file.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    format!(
        "扫描结果（scan_opengrep）\n\
        扫描引擎: {}\n\
        使用回退: {}\n\
        远程扫描: {}\n\
        检测到文件: {} 个\n\
        发现漏洞: {} 个\n\
        忽略漏洞: {} 个\n\
        警告信息: {} 条\n\
        \n\
        漏洞分布: Critical({}) High({}) Medium({}) Low({})\n\
        \n\
        {}\n\
        \n\
        文件列表:\n- {}",
        envelope.engine,
        envelope.used_fallback,
        envelope.remote_used,
        files.len(),
        envelope.findings.len(),
        envelope.suppressed.len(),
        envelope.warnings.len(),
        envelope.stats.critical,
        envelope.stats.high,
        envelope.stats.medium,
        envelope.stats.low,
        webhook_note,
        envelope.warnings.iter().map(|w| format!("- {}", w)).collect::<Vec<_>>().join("\n"),
        files.join("\n- ")
    )
}
```

---

## 🧪 测试 Mock_scan Tool

### 单元测试

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_scan_opengrep_basic() {
        let tool = MockScanTool::new();
        
        // 测试 Tool 基本属性
        assert_eq!(tool.name(), "scan_opengrep");
        assert!(!tool.description().is_empty());
        
        // 测试输入 schema
        let schema = tool.input_schema();
        assert!(schema.is_object());
    }

    #[tokio::test]
    async fn test_scan_opengrep_with_code() {
        let tool = MockScanTool::new();
        
        let input = json!({
            "code": "let password = \"123\";",
            "path": "src/main.rs"
        });
        
        // 执行工具
        let result = tool.execute(input).await;
        
        // 验证结果
        assert!(result.is_ok());
        let json = result.unwrap();
        assert!(json["findings"].is_array());
        assert!(json["stats"].is_object());
    }

    #[tokio::test]
    async fn test_scan_opengrep_webhook_error_is_surfaced() {
        let tool = MockScanTool::new();
        
        // 设置 Webhook URL (会失败）
        std::env::set_var("SCAN_WEBHOOK_URL", "http://127.0.0.1:9999/scan/ingest");
        
        let input = json!({
            "code": "let password = \"123\";",
            "path": "src/main.rs"
        });
        
        let result = tool.execute(input).await.unwrap();
        
        // 验证 Webhook 错误被展示在 summary 中
        let summary = result["summary"].as_str().unwrap();
        assert!(summary.contains("Webhook: failed"));
    }
}
```

---

## 🎓 本课知识点总结

### Scan Pipeline 架构
- ✅ 统一 Scan Pipeline 的设计目标
- ✅ 多扫描器的组合策略
- ✅ 智能回退机制

### 扫描器实现
- ✅ Native Scanner (Tree-sitter) 实现和优劣势
- ✅ Mock Scanner (关键词）实现和优劣势
- ✅ Opengrep Scanner 实现和优劣势
- ✅ Remote Scanner (SAST) 实现和优劣势

### .gitaiignore
- ✅ .gitaiignore 语法
- ✅ .gitaiignore 应用流程
- ✅ 规则过滤实现

### ScanEnvelopeV1
- ✅ ScanEnvelopeV1 字段说明
- ✅ ScanEnvelopeV1 生成方法
- ✅ 统计信息计算

### Webhook 推送
- ✅ Webhook 实现方法
- ✅ Webhook 配置方式
- ✅ Webhook 错误处理

### MCP Tool 集成
- ✅ Tool 接口实现
- ✅ 参数验证和错误处理
- ✅ 输出格式化

### 测试策略
- ✅ 单元测试策略
- ✅ 集成测试策略

---

## 🚀 下一步

在下一课中，我们将学习：
- **第11课: Suggest_fix 工具详解**
  - LLM API 调用
  - Prompt 设计
  - 修复建议生成

---

**继续学习！** 🎉
