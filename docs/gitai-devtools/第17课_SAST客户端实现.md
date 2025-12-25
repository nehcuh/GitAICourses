# 第17课: SAST 客户端实现

> **目标**：掌握 SAST (Static Application Security Testing) 客户端的实现，能够调用远程 SAST 服务

---

## 📋 本课目标

完成本课后，你将能够：
- ✅ 理解 SAST 的基本概念和工作原理
- ✅ 掌握 SAST 客户端的实现
- ✅ 掌握 SAST 扫描的配置和执行
- ✅ 掌握 SAST 结果的解析和处理
- ✅ 能够将 SAST 客户端集成到 GitAI

---

## 🔍 SAST 基础

### 什么是 SAST？

**SAST (Static Application Security Testing)** 是一种应用程序安全测试方法，通过分析源代码或字节代码来发现安全漏洞。

### SAST 的优势

| 优势 | 说明 |
|------|------|
| **全面性** | 可以分析整个代码库，包括未被调用的代码 |
| **早期发现** | 在开发生命周期的早期发现漏洞 |
| **准确性高** | 上下文感知，误报相对较少 |
| **可自动化** | 易于集成到 CI/CD 流程 |

### SAST 的劣势

| 劣势 | 说明 |
|------|------|
| **配置复杂** | 需要为不同语言和框架配置规则 |
| **误报** | 可能产生误报，需要人工审核 |
| **性能消耗** | 扫描大型代码库需要较长时间 |

---

## 🛠️ SAST 客户端实现

### 1. SAST 扫描请求

#### SAST 扫描输入

```rust
#[derive(Debug, Clone, Serialize)]
pub struct SastScanRequest {
    pub project_name: String,
    pub target: String,
    pub code: String,
    pub language: String,
    pub rules: Vec<String>,
    #[serde(default = "default")]
    pub profile: String,
    #[serde(default = "false")]
    pub quick_scan: bool,
}

impl SastScanRequest {
    pub fn new(code: &str, language: &str) -> Self {
        Self {
            project_name: "project".to_string(),
            target: "untitled".to_string(),
            code: code.to_string(),
            language: language.to_string(),
            rules: vec![],
            profile: "default".to_string(),
            quick_scan: false,
        }
    }
}
```

### 2. SAST 扫描响应

#### SAST 扫描输出

```rust
#[derive(Debug, Clone, Deserialize)]
pub struct SastScanResponse {
    pub scan_id: String,
    pub status: String,
    pub findings: Vec<SastFinding>,
    pub stats: SastStats,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SastFinding {
    pub id: String,
    pub severity: String,
    pub title: String,
    pub description: String,
    pub remediation: String,
    pub location: SastLocation,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SastLocation {
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub snippet: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SastStats {
    pub critical: u32,
    pub high: u32,
    pub medium: u32,
    pub low: u32,
    pub total: u32,
}
```

### 3. SAST 客户端

#### 客户端实现

```rust
use gitai_core::{Vulnerability, Location, Severity};
use reqwest::Client;
use serde_json::Value;
use tokio;

#[derive(Debug, Clone)]
pub struct SastClient {
    base_url: String,
    client: Client,
    api_key: Option<String>,
}

impl SastClient {
    pub fn new(base_url: String) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/'),
            client: Client::new(),
            api_key: None,
        }
    }

    pub fn with_api_key(mut self, api_key: String) -> Self {
        self.api_key = Some(api_key);
        self
    }

    pub async fn scan(&self, request: &SastScanRequest) -> Result<Vec<Vulnerability>, String> {
        let url = format!("{}/scan", self.base_url);
        
        let mut http_request = self.client
            .post(&url)
            .json(request);

        if let Some(key) = &self.api_key {
            http_request = http_request.header("X-API-Key", key);
        }

        let response = http_request
            .send()
            .await
            .map_err(|e| format!("SAST request failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            return Err(format!("SAST scan failed with status: {}", status));
        }

        let sast_response: SastScanResponse = response
            .json()
            .await
            .map_err(|e| format!("Failed to parse SAST response: {}", e))?;

        // 将 SAST 结果转换为 GitAI 格式
        let findings = sast_response.findings.into_iter()
            .map(|s| Vulnerability {
                id: s.id,
                severity: s.severity.parse().unwrap_or(Severity::Low),
                title: s.title,
                description: s.description,
                remediation: s.remediation,
                location: Location {
                    file: s.location.file,
                    line: s.location.line,
                },
            })
            .collect();

        Ok(findings)
    }
}

impl Default for SastClient {
    fn default() -> Self {
        Self::new("http://localhost:8080/sast".to_string())
    }
}
```

---

## 🔄 与 Scan Pipeline 集成

### 1. Remote Scanner 模式

```rust
use gitai_scanner::PipelineConfig;
use gitai_core::ScanEnvelopeV1;

async fn scan_with_sast(code: &str, path: &str, sast_client: &SastClient) -> Result<ScanEnvelopeV1, String> {
    // 1. 执行 Native Scanner (Tree-sitter)
    let native_findings = scan_native(code, path).await?;
    
    // 2. 执行 Mock Scanner (关键词)
    let mock_findings = scan_mock(code, path).await?;
    
    // 3. 执行 SAST Scanner (远程)
    let sast_request = SastScanRequest::new(code, detect_language(path));
    let sast_findings = sast_client.scan(&sast_request).await?;
    
    // 4. 合并所有结果
    let mut all_findings = native_findings;
    all_findings.extend(mock_findings);
    all_findings.extend(sast_findings);
    
    // 5. 应用 .gitaiignore 过滤
    let (findings, suppressed, warnings) = apply_gitaiignore(all_findings, None).unwrap_or_else(|(f, s, w)| {
        (f, s, w)
    });
    
    // 6. 生成统计信息
    let stats = FindingStats::from_findings(&findings);
    
    // 7. 构建 ScanEnvelopeV1
    Ok(ScanEnvelopeV1::new(
        "native+mock+sast".to_string(),
        false,
        None,
        true, // 使用了远程 SAST
        warnings,
        suppressed,
        stats,
        findings,
    ))
}
```

### 2. 回退策略

```rust
async fn scan_with_sast_fallback(code: &str, path: &str, sast_client: &SastClient) -> Result<ScanEnvelopeV1, String> {
    // 先尝试使用 SAST
    match scan_with_sast(code, path, sast_client).await {
        Ok(envelope) => Ok(envelope),
        Err(e) => {
            // 如果 SAST 失败，回退到本地扫描
            eprintln!("SAST scan failed: {}, falling back to local scan", e);
            
            let native_findings = scan_native(code, path).await?;
            let mock_findings = scan_mock(code, path).await?;
            
            let mut all_findings = native_findings;
            all_findings.extend(mock_findings);
            
            let (findings, suppressed, warnings) = apply_gitaiignore(all_findings, None).unwrap_or_else(|(f, s, w)| {
                (f, s, w)
            });
            
            let stats = FindingStats::from_findings(&findings);
            
            Ok(ScanEnvelopeV1::new(
                "native+mock".to_string(),
                true, // 使用了回退
                Some(e),
                false,
                warnings,
                suppressed,
                stats,
                findings,
            ))
        }
    }
}
```

---

## 🧪 测试 SAST 客户端

### 单元测试

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_sast_client_default() {
        let client = SastClient::default();
        assert_eq!(client.base_url, "http://localhost:8080/sast");
    }

    #[tokio::test]
    async fn test_sast_request_creation() {
        let request = SastScanRequest::new("let x = 1;", "rust");
        
        assert_eq!(request.project_name, "project");
        assert_eq!(request.target, "untitled");
        assert_eq!(request.code, "let x = 1;");
        assert_eq!(request.language, "rust");
    }

    #[tokio::test]
    async fn test_sast_scan_with_mock_server() {
        // 需要运行 Mock SAST 服务器
        // 测试代码略...
    }
}
```

---

## 🎓 本课知识点总结

### SAST 基础
- ✅ SAST 的定义和优势
- ✅ SAST 的劣势和限制

### SAST 客户端实现
- ✅ SAST 扫描请求定义
- ✅ SAST 扫描响应定义
- ✅ SAST 客户端实现

### Scan Pipeline 集成
- ✅ Remote Scanner 模式
- ✅ 回退策略
- ✅ 结果合并和过滤

### 测试
- ✅ 单元测试策略

---

## 🚀 下一步

在下一课中，我们将学习：
- **第18课: DevOps Story 工具详解**
  - Story 的结构和管理
  - RequirementProvider 的实现
  - Story 的创建和更新

---

**继续学习！** 🎉
