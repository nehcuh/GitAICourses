//! 统一扫描 Pipeline
//!
//! 本模块提供跨 CLI/MCP/Web 的统一扫描编排逻辑，确保三入口对同一输入产生一致的 ScanEnvelopeV1 输出。
//!
//! # 设计目标
//!
//! - **入口一致性**：CLI/MCP/Web 对同一输入给出相同的扫描结论与元信息
//! - **契约可机器消费**：输出 ScanEnvelopeV1（版本化），包含 engine/fallback/remote/ignore/stats
//! - **可测试可回归**：pipeline 行为可被单元测试覆盖，变化可被集成测试捕获
//!
//! # 扫描引擎组合策略
//!
//! 统一 Pipeline 始终按以下顺序执行：
//!
//! 1. **Native Scanner (Tree-sitter)** - 始终运行，快速 AST 检查
//! 2. **Mock Scanner (关键词)** - 始终运行，捕获 secrets/TODOs
//! 3. **Opengrep Scanner** - 可选，如可用则运行，失败时添加 SCAN_FALLBACK
//! 4. **Remote SAST** - 根据 ScanMode 决定是否调用
//! 5. **.gitaiignore 应用** - 如存在配置文件，抑制匹配的 findings
//!
//! # 使用示例
//!
//! ```no_run
//! use gitai_scanner::pipeline::{scan_pipeline, PipelineConfig, RemoteScanMode, ScanInputs};
//! use std::path::PathBuf;
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let inputs = vec![
//!     ("src/main.rs".to_string(), "let password = \"123\";".to_string()),
//! ];
//!
//! let config = PipelineConfig {
//!     remote_mode: RemoteScanMode::Auto,
//!     remote_client: None,
//!     ignore_root: Some(PathBuf::from(".")),
//! };
//!
//! let result = scan_pipeline(ScanInputs::Files(inputs), config).await?;
//!
//! println!("Engine: {}", result.envelope.engine);
//! println!("Findings: {}", result.envelope.findings.len());
//! # Ok(())
//! # }
//! ```

use crate::{
    GitAiIgnore, MockScanner, OpengrepScanner, ScannerError, SuppressedFinding, Vulnerability,
};
use gitai_core::ScanEnvelopeV1;
use gitai_devtools::sast::{
    SastClient, SastScanInput, SastScanRequest, remote_sast_fallback_finding,
};
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// 扫描输入类型
#[derive(Debug, Clone)]
pub enum ScanInputs {
    /// 扫描代码片段（单条）
    Snippet { code: String, path: String },
    /// 扫描多个文件
    Files(Vec<(String, String)>), // (path, code)
}

/// 远程 SAST 扫描模式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteScanMode {
    /// 关闭远程扫描
    Off,
    /// 自动模式：opengrep 不可用或失败时启用
    Auto,
    /// 始终使用远程扫描
    Always,
}

/// Pipeline 配置
#[derive(Debug, Clone)]
pub struct PipelineConfig {
    /// 远程 SAST 模式
    pub remote_mode: RemoteScanMode,
    /// 可选的远程 SAST 客户端
    pub remote_client: Option<SastClient>,
    /// 可选的 .gitaiignore root 路径
    pub ignore_root: Option<PathBuf>,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self { remote_mode: RemoteScanMode::Auto, remote_client: None, ignore_root: None }
    }
}

/// Pipeline 执行结果
#[derive(Debug)]
pub struct PipelineResult {
    /// 统一扫描信封
    pub envelope: ScanEnvelopeV1,
    /// 额外的警告信息（不包含在 envelope.warnings 中）
    pub extra_warnings: Vec<String>,
}

/// Pipeline 错误
#[derive(Debug, Error)]
pub enum PipelineError {
    #[error("IO error: {0}")]
    Io(String),

    #[error("Invalid input: {0}")]
    InvalidInput(String),

    #[error("Remote SAST error: {0}")]
    RemoteSast(String),
}

/// 统一扫描 Pipeline 入口
///
/// # 参数
///
/// - `inputs`: 扫描输入（Snippet 或 Files）
/// - `config`: Pipeline 配置
///
/// # 返回
///
/// 返回 `PipelineResult`，包含 `ScanEnvelopeV1` 和额外警告。
///
/// # 扫描流程
///
/// 1. 准备输入数据
/// 2. 运行 Native + Mock 扫描（始终）
/// 3. 尝试 Opengrep 扫描（可选）
/// 4. 根据模式决定是否调用 Remote SAST
/// 5. 应用 .gitaiignore 规则
/// 6. 构造并返回 ScanEnvelopeV1
pub async fn scan_pipeline(
    inputs: ScanInputs,
    config: PipelineConfig,
) -> Result<PipelineResult, PipelineError> {
    // 1. 准备输入
    let files = match inputs {
        ScanInputs::Snippet { code, path } => {
            vec![(path, code)]
        }
        ScanInputs::Files(files) => files,
    };

    if files.is_empty() {
        return Err(PipelineError::InvalidInput("no input files".to_string()));
    }

    let fallback_path = files[0].0.clone();

    // 2. 初始化本地扫描器
    let (opengrep_scanner, opengrep_available, init_error) = match OpengrepScanner::from_env() {
        Ok(s) => (Some(s), true, None),
        Err(err) => {
            tracing::warn!(error = %err, "opengrep unavailable");
            (None, false, Some(err))
        }
    };

    let native_scanner = crate::native::NativeScanner::new();

    // 3. 执行本地扫描 (使用并行处理)
    let mut findings = Vec::new();
    let mut opengrep_failed = false;
    let mut local_warnings = Vec::new();

    // 3.1 如 opengrep 不可用，先添加 fallback finding
    if let Some(err) = init_error {
        findings.push(crate::opengrep_fallback_finding(err, &fallback_path));
    } else if !opengrep_available {
        // Should not happen if init_error is None but available is false, unless logic changes
        findings.push(crate::opengrep_fallback_finding(
            ScannerError::BinaryMissing("opengrep not configured".to_string()),
            &fallback_path,
        ));
    }

    // 3.2 并行执行 Native + Mock 扫描 (CPU 密集型)
    let file_scan_results: Vec<(String, Vec<Vulnerability>, Vec<String>)> = files
        .par_iter()  // 使用并行迭代器
        .map(|(path, code)| {
            let mut file_findings = Vec::new();
            let file_warnings = Vec::new();
            let path_buf = PathBuf::from(path);

            // Native Scanner (always) - CPU 密集
            file_findings.extend(native_scanner.scan_file(&path_buf, code));

            // Mock Scanner (always) - CPU 密集
            file_findings.extend(MockScanner::scan_snippet(code, Some(path)));

            (path.clone(), file_findings, file_warnings)
        })
        .collect();

    // 3.3 合并 Native + Mock 结果
    for (path, mut f, w) in file_scan_results {
        findings.append(&mut f);
        local_warnings.extend(w);

        // Opengrep Scanner (optional) - 保持串行,避免过多子进程
        if let Some(scanner) = &opengrep_scanner {
            // 需要重新获取 code
            let code = files.iter().find(|(p, _)| p == &path).map(|(_, c)| c);
            if let Some(code) = code {
                match scanner.scan_snippet(code, &path).await {
                    Ok(mut v) => findings.append(&mut v),
                    Err(err) => {
                        opengrep_failed = true;
                        local_warnings.push(format!("opengrep scan failed for {path}: {err}"));
                        findings.push(crate::opengrep_fallback_finding(err.clone(), &path));
                    }
                }
            }
        }
    }

    // 4. 决定是否使用远程 SAST
    let should_use_remote = match config.remote_mode {
        RemoteScanMode::Off => false,
        RemoteScanMode::Always => true,
        RemoteScanMode::Auto => !opengrep_available || opengrep_failed,
    };

    let mut remote_used = false;
    let mut remote_warnings = Vec::new();

    // 5. 调用远程 SAST（如果需要）
    if should_use_remote {
        let remote_inputs: Vec<SastScanInput> = files
            .iter()
            .map(|(path, code)| SastScanInput { path: path.clone(), code: code.clone() })
            .collect();

        if let Some(remote) = &config.remote_client {
            match remote.scan(&SastScanRequest::new(remote_inputs)).await {
                Ok(resp) => {
                    remote_used = true;
                    findings.extend(resp.findings);
                    remote_warnings.extend(resp.warnings);
                }
                Err(err) => {
                    remote_warnings.push(format!("remote SAST failed: {err}"));
                    findings.push(remote_sast_fallback_finding(err, &fallback_path));
                }
            }
        } else {
            // 尝试从环境变量创建客户端
            match SastClient::from_env() {
                Ok(Some(remote)) => match remote.scan(&SastScanRequest::new(remote_inputs)).await {
                    Ok(resp) => {
                        remote_used = true;
                        findings.extend(resp.findings);
                        remote_warnings.extend(resp.warnings);
                    }
                    Err(err) => {
                        remote_warnings.push(format!("remote SAST failed: {err}"));
                        findings.push(remote_sast_fallback_finding(err, &fallback_path));
                    }
                },
                Ok(None) => {
                    // Remote not configured, ignore
                }
                Err(err) => {
                    remote_warnings.push(format!("remote SAST unavailable: {err}"));
                }
            }
        }
    }

    // 6. 应用 .gitaiignore
    let (filtered_findings, suppressed, ignore_warnings) =
        apply_gitaiignore_if_configured(findings, config.ignore_root.as_deref());

    // 合并所有警告
    let mut all_warnings = local_warnings;
    all_warnings.extend(remote_warnings);
    all_warnings.extend(ignore_warnings);

    // 7. 构造 ScanEnvelopeV1
    let engine = build_engine_label(opengrep_available, remote_used);
    let used_fallback = !opengrep_available || opengrep_failed;
    let fallback_reason = build_fallback_reason(opengrep_available, opengrep_failed, remote_used);

    let envelope = ScanEnvelopeV1::new(
        engine,
        used_fallback,
        fallback_reason,
        remote_used,
        all_warnings,
        suppressed,
        filtered_findings,
    );

    Ok(PipelineResult {
        envelope,
        extra_warnings: Vec::new(), // 目前所有警告都在 envelope 中
    })
}

/// 应用 .gitaiignore 规则
fn apply_gitaiignore_if_configured(
    findings: Vec<Vulnerability>,
    root: Option<&Path>,
) -> (Vec<Vulnerability>, Vec<SuppressedFinding>, Vec<String>) {
    // Convert None to actual path or return early
    let root_path: PathBuf = match root {
        Some(r) => r.to_path_buf(),
        None => {
            // 尝试从环境变量或当前目录推断
            if let Ok(v) = std::env::var("GITAI_ROOT") {
                let trimmed = v.trim();
                if !trimmed.is_empty() {
                    PathBuf::from(trimmed)
                } else {
                    return (findings, Vec::new(), Vec::new());
                }
            } else if let Ok(cwd) = std::env::current_dir() {
                cwd
            } else {
                return (findings, Vec::new(), Vec::new());
            }
        }
    };

    let load = match GitAiIgnore::load_from_root(&root_path) {
        Ok(Some(v)) => v,
        Ok(None) => return (findings, Vec::new(), Vec::new()),
        Err(err) => {
            tracing::warn!(error = %err, "failed to load .gitaiignore");
            return (findings, Vec::new(), vec![format!("gitaiignore load failed: {err}")]);
        }
    };

    let warnings = load.warnings.clone();
    for w in &warnings {
        tracing::warn!(warning = %w, "gitaiignore warning");
    }

    if load.ignore.is_empty() {
        return (findings, Vec::new(), warnings);
    }

    let filtered = load.ignore.apply(findings, Some(&root_path));
    if !filtered.suppressed.is_empty() {
        tracing::info!(
            suppressed = filtered.suppressed.len(),
            path = %load.path.display(),
            "suppressed findings via .gitaiignore"
        );
    }

    (filtered.findings, filtered.suppressed, warnings)
}

/// 构造引擎标签
fn build_engine_label(opengrep_available: bool, remote_used: bool) -> String {
    let mut parts: Vec<&'static str> = Vec::new();

    if opengrep_available {
        parts.push("opengrep");
    }
    if remote_used {
        parts.push("remote");
    }
    parts.push("native");
    parts.push("mock");

    parts.join("+")
}

/// 构造 fallback 原因
fn build_fallback_reason(
    opengrep_available: bool,
    opengrep_failed: bool,
    remote_used: bool,
) -> Option<String> {
    if !opengrep_available {
        Some(format!(
            "OpengrepScanner::from_env failed; used {}",
            build_engine_label(false, remote_used)
        ))
    } else if opengrep_failed {
        Some(format!(
            "opengrep scan failed for some files; used {}",
            build_engine_label(true, remote_used)
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_pipeline_snippet_basic() {
        let code = r#"
        let password = "123";
        let api_key = "secret";
        "#;

        let result = scan_pipeline(
            ScanInputs::Snippet { code: code.to_string(), path: "test.rs".to_string() },
            PipelineConfig::default(),
        )
        .await
        .unwrap();

        assert!(!result.envelope.findings.is_empty());
        assert!(
            result
                .envelope
                .findings
                .iter()
                .any(|f| f.id == "G-002" || f.id == "G-003")
        );
        assert!(result.envelope.engine.contains("native"));
        assert!(result.envelope.engine.contains("mock"));
    }

    #[tokio::test]
    async fn test_pipeline_multiple_files() {
        let inputs = vec![
            ("src/main.rs".to_string(), "let pass = \"123\";".to_string()),
            ("src/lib.rs".to_string(), "TODO: fix this".to_string()),
        ];

        let result = scan_pipeline(ScanInputs::Files(inputs), PipelineConfig::default())
            .await
            .unwrap();

        assert!(result.envelope.findings.len() >= 2);
    }

    #[test]
    fn test_build_engine_label() {
        assert_eq!(build_engine_label(false, false), "native+mock");
        assert_eq!(build_engine_label(true, false), "opengrep+native+mock");
        assert_eq!(build_engine_label(false, true), "remote+native+mock");
        assert_eq!(build_engine_label(true, true), "opengrep+remote+native+mock");
    }
}
