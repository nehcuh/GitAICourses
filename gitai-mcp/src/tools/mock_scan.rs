//! scan_opengrep tool: returns vulnerabilities via unified scan pipeline.

use async_trait::async_trait;
use gitai_core::{ScanEnvelopeV1, Severity};
use gitai_scanner::{ScanInputs, Vulnerability};
use gitai_services::scan::scan_inputs;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;
use tracing::{info, warn};

use crate::{
    error::{McpError, Result},
    path_input::normalize_path_input,
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};

const MAX_FINDINGS_IN_SUMMARY: usize = 20;
const MAX_SCAN_FILES: usize = 200;
const MAX_FILE_BYTES: u64 = 1024 * 1024; // 1MB per file
const ALLOWED_EXTS: &[&str] = &["rs", "ts", "tsx", "js", "jsx", "py", "java", "go"];

pub struct MockScanTool;
pub struct ScanCodeTool;

#[derive(Deserialize)]
struct ScanRequest {
    code: Option<String>,
    path: Option<String>,
    scan_file: Option<bool>,
}

impl MockScanTool {
    pub fn new() -> Self {
        Self
    }
}

impl Default for MockScanTool {
    fn default() -> Self {
        Self::new()
    }
}

impl ScanCodeTool {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ScanCodeTool {
    fn default() -> Self {
        Self::new()
    }
}

fn scan_input_schema() -> InputSchema {
    let mut properties = std::collections::HashMap::new();
    properties.insert(
        "code".to_string(),
        json!({
            "type": "string",
            "description": "Source code snippet to scan (required unless scan_file=true)"
        }),
    );
    properties.insert(
        "path".to_string(),
        json!({
            "type": "string",
            "description": "Optional file path for reporting; when scan_file=true and code is empty, read from this file/dir."
        }),
    );
    properties.insert(
        "scan_file".to_string(),
        json!({
            "type": "boolean",
            "description": "If true and code is empty, read from path (file or directory). When code is non-empty, scans code only.",
            "default": false
        }),
    );

    InputSchema::new("object").with_properties(properties)
}

async fn call_unified_scan(arguments: Option<Value>) -> Result<CallToolResult> {
    let args = arguments.unwrap_or_else(|| json!({}));
    let req: ScanRequest =
        serde_json::from_value(args).map_err(|e| McpError::InvalidParams(e.to_string()))?;

    let scan_file = req.scan_file.unwrap_or(false);
    let code = req.code.unwrap_or_default();

    // 准备输入
    let inputs = prepare_inputs(code, req.path, scan_file)?;

    // 推断 .gitaiignore root
    let ignore_root = infer_ignore_root();

    // 执行统一扫描（通过 services 统一封装）
    let envelope = scan_inputs(inputs, ignore_root)
        .await
        .map_err(|e| McpError::InternalError(e.to_string()))?;

    // Webhook 推送（如果配置）
    // Note: put the status near the top of summary (many MCP clients truncate long output).
    let webhook_note = match std::env::var("SCAN_WEBHOOK_URL") {
        Ok(url) if !url.trim().is_empty() => {
            let token = std::env::var("SCAN_INGEST_TOKEN").ok();
            post_scan_webhook(url, token, &envelope).await
        }
        Ok(_) => "Webhook: disabled (empty SCAN_WEBHOOK_URL)".to_string(),
        Err(_) => {
            "Webhook: disabled (set SCAN_WEBHOOK_URL=http://127.0.0.1:8080/scan/ingest)".to_string()
        }
    };

    // 格式化输出
    let files: Vec<String> = envelope
        .findings
        .iter()
        .map(|f| f.location.file.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let summary_text = format_scan_summary(
        &files,
        &envelope.findings,
        envelope.suppressed.len(),
        &envelope.warnings,
        &envelope.engine,
        &webhook_note,
    );

    let json_text = serde_json::to_string_pretty(&envelope).unwrap_or_else(|_| "[]".to_string());

    Ok(CallToolResult::success(vec![ToolContent::text(summary_text), ToolContent::text(json_text)]))
}

#[async_trait]
impl Tool for MockScanTool {
    fn info(&self) -> ToolInfo {
        ToolInfo::new(
            "scan_opengrep",
            "Legacy name (prefer `scan_code`). Returns vulnerabilities via unified scan pipeline (Opengrep if configured, Native/Tree-sitter, Mock keywords). Outputs ScanEnvelopeV1 for consistency across CLI/MCP/Web.",
            scan_input_schema(),
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        call_unified_scan(arguments).await
    }
}

#[async_trait]
impl Tool for ScanCodeTool {
    fn info(&self) -> ToolInfo {
        ToolInfo::new(
            "scan_code",
            "Scans code (snippet or file/dir) via GitAI unified scan pipeline. Outputs ScanEnvelopeV1.",
            scan_input_schema(),
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        call_unified_scan(arguments).await
    }
}

async fn post_scan_webhook(
    url: String,
    token: Option<String>,
    envelope: &ScanEnvelopeV1,
) -> String {
    let url = url.trim().to_string();
    if url.is_empty() {
        return "Webhook: skipped (empty SCAN_WEBHOOK_URL)".to_string();
    }

    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        // Avoid system proxy auto-detection (can panic in restricted/sandboxed environments).
        .no_proxy()
        .build()
    {
        Ok(c) => c,
        Err(err) => return format!("Webhook: client init failed: {err}"),
    };

    let mut req = client.post(&url).json(envelope);
    if let Some(token) = token.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        // Compatibility: web accepts Bearer and x-scan-token.
        req = req.bearer_auth(token).header("x-scan-token", token);
    }

    match req.send().await {
        Ok(resp) => {
            let status = resp.status();
            if status.is_success() {
                info!(%url, %status, "scan webhook delivered");
                format!("Webhook: ok ({status})")
            } else {
                let body = resp.text().await.unwrap_or_default();
                warn!(%url, %status, body = %body.trim(), "scan webhook failed");
                if body.trim().is_empty() {
                    format!("Webhook: failed ({status})")
                } else {
                    format!("Webhook: failed ({status}): {}", body.trim())
                }
            }
        }
        Err(err) => {
            warn!(%url, %err, "scan webhook send error");
            format!("Webhook: send error: {err}")
        }
    }
}

fn prepare_inputs(
    code: String,
    path: Option<String>,
    scan_file: bool,
) -> crate::error::Result<ScanInputs> {
    let code_trimmed = code.trim().to_string();
    let path = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());

    // 优先扫描 code snippet
    if !code_trimmed.is_empty() || !scan_file {
        if code_trimmed.is_empty() {
            return Err(McpError::InvalidParams(
                "code must be non-empty unless scan_file is true".to_string(),
            ));
        }
        let scan_path = path.unwrap_or_else(|| "snippet.rs".to_string());
        return Ok(ScanInputs::Snippet { code: code_trimmed, path: scan_path });
    }

    // 扫描文件
    let Some(path_str) = path else {
        return Err(McpError::InvalidParams(
            "when scan_file is true and code is empty, path must point to file/dir".to_string(),
        ));
    };

    let path_str = normalize_path_input(&path_str);

    // 添加调试信息
    tracing::debug!(
        original_path = %path_str,
        cwd = ?std::env::current_dir(),
        gitai_root = ?std::env::var("GITAI_ROOT"),
        cwd_env = ?std::env::var("cwd"),
        "prepare_inputs: resolving path"
    );

    let (path_buf, resolved_root) = resolve_scan_fs_path(&path_str);

    tracing::debug!(
        resolved_path = %path_buf.display(),
        resolved_root = ?resolved_root,
        path_exists = %path_buf.exists(),
        "prepare_inputs: path resolution result"
    );

    if !path_buf.exists() {
        let resolved = if resolved_root.is_some() && !path_buf.is_absolute() {
            String::new()
        } else {
            format!(" (resolved to {})", path_buf.display())
        };
        return Err(McpError::InvalidParams(format!("path does not exist: {path_str}{resolved}")));
    }

    // 单个文件
    if path_buf.is_file() {
        let content = std::fs::read_to_string(&path_buf)
            .map_err(|e| McpError::InvalidParams(format!("failed to read file: {e}")))?;
        if content.trim().is_empty() {
            return Err(McpError::InvalidParams("file is empty".to_string()));
        }
        return Ok(ScanInputs::Snippet { code: content, path: path_str });
    }

    // 目录扫描：收集所有源文件
    let mut inputs = Vec::new();
    let mut queue = vec![path_buf.clone()];
    let mut count = 0usize;

    while let Some(dir) = queue.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };

        for entry in entries.flatten() {
            if count >= MAX_SCAN_FILES {
                break;
            }

            let path = entry.path();

            if path.is_dir() {
                if should_ignore_dir(&path) {
                    continue;
                }
                queue.push(path);
                continue;
            }

            if !is_allowed_source(&path) {
                continue;
            }

            let meta = match std::fs::metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            };

            if meta.len() > MAX_FILE_BYTES {
                continue;
            }

            let content = match std::fs::read_to_string(&path) {
                Ok(c) => c,
                Err(_) => continue,
            };

            if content.trim().is_empty() {
                continue;
            }

            let rel = match resolved_root
                .as_ref()
                .and_then(|r| path.strip_prefix(r).ok())
            {
                Some(p) => p.to_string_lossy().replace('\\', "/"),
                None => path.to_string_lossy().replace('\\', "/"),
            };
            inputs.push((rel, content));
            count += 1;
        }
    }

    if inputs.is_empty() {
        return Err(McpError::InvalidParams("no readable source files found in path".to_string()));
    }

    Ok(ScanInputs::Files(inputs))
}

fn resolve_scan_fs_path(path_str: &str) -> (PathBuf, Option<PathBuf>) {
    let path = PathBuf::from(path_str);
    if path.is_absolute() {
        return (path, None);
    }

    // 优先使用环境变量设置
    if let Some(root) = scan_root_env_path() {
        let resolved = root.join(&path);
        if resolved.exists() {
            return (resolved, Some(root));
        }
    }

    // 如果环境变量配置的路径不存在，尝试自动推断项目根目录
    if let Some(root) = infer_project_root() {
        let resolved = root.join(&path);
        if resolved.exists() {
            return (resolved, Some(root));
        }
    }

    // 最后尝试当前工作目录
    if let Ok(cwd) = std::env::current_dir() {
        let resolved = cwd.join(&path);
        if resolved.exists() {
            return (resolved, Some(cwd));
        }
    }

    (path, None)
}

fn scan_root_env_path() -> Option<PathBuf> {
    // 优先检查 GITAI_ROOT
    if let Ok(v) = std::env::var("GITAI_ROOT") {
        let v = v.trim();
        if !v.is_empty() {
            tracing::debug!("Using GITAI_ROOT: {}", v);
            return Some(PathBuf::from(v));
        }
    }

    // Compatibility: some MCP client examples set `cwd` in env (not process cwd).
    if let Ok(v) = std::env::var("cwd") {
        let v = v.trim();
        if !v.is_empty() {
            tracing::debug!("Using cwd env: {}", v);
            return Some(PathBuf::from(v));
        }
    }

    tracing::debug!("No GITAI_ROOT or cwd environment variable set");
    None
}

/// 自动推断项目根目录（查找 .git 或 .gitai 目录）
fn infer_project_root() -> Option<PathBuf> {
    if let Ok(mut current) = std::env::current_dir() {
        let max_levels = 20; // 最多向上查找 20 层
        for _ in 0..max_levels {
            // 查找 .git 或 .gitai 目录
            if current.join(".git").exists() || current.join(".gitai").exists() {
                return Some(current);
            }

            // 查找 Cargo.toml 或 package.json 等项目标识文件
            if current.join("Cargo.toml").exists()
                || current.join("package.json").exists()
                || current.join("pyproject.toml").exists()
            {
                return Some(current);
            }

            if !current.pop() {
                break; // 已经到达文件系统根目录
            }
        }
    }
    None
}

fn infer_ignore_root() -> Option<PathBuf> {
    if let Some(root) = scan_root_env_path() {
        return Some(root);
    }
    std::env::current_dir().ok()
}

fn is_allowed_source(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ALLOWED_EXTS.contains(&ext))
        .unwrap_or(false)
}

fn should_ignore_dir(path: &std::path::Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|name| {
            name.starts_with('.')
                || name == "target"
                || name == "node_modules"
                || name == "dist"
                || name == "build"
                || name == "__pycache__"
        })
        .unwrap_or(false)
}

fn format_scan_summary(
    files: &[String],
    findings: &[Vulnerability],
    suppressed: usize,
    gitaiignore_warnings: &[String],
    engine_label: &str,
    webhook_note: &str,
) -> String {
    let total = findings.len();
    let file_label = if files.len() == 1 {
        files.first().cloned().unwrap_or_default()
    } else {
        format!("{} files", files.len())
    };

    let mut lines = Vec::new();
    lines.push("扫描结果".to_string());
    lines.push(format!("路径: {file_label}"));
    lines.push(format!("引擎: {engine_label}"));
    if !webhook_note.trim().is_empty() {
        lines.push(webhook_note.trim().to_string());
    }

    // 统计各严重级别的数量
    let mut critical = 0;
    let mut high = 0;
    let mut medium = 0;
    let mut low = 0;

    for f in findings {
        match f.severity {
            Severity::Critical => critical += 1,
            Severity::High => high += 1,
            Severity::Medium => medium += 1,
            Severity::Low => low += 1,
        }
    }

    lines.push(format!(
        "发现: {total}（Critical {critical} / High {high} / Medium {medium} / Low {low}）",
    ));

    if suppressed > 0 {
        lines.push(format!("忽略: {suppressed}（.gitaiignore）"));
    }

    if !gitaiignore_warnings.is_empty() {
        lines.push("gitaiignore warnings:".to_string());
        for w in gitaiignore_warnings.iter().take(3) {
            lines.push(format!("- {w}"));
        }
        if gitaiignore_warnings.len() > 3 {
            lines.push(format!("… omitted {}", gitaiignore_warnings.len() - 3));
        }
    }

    if total == 0 {
        lines.push("未发现问题。".to_string());
        return lines.join("\n");
    }

    lines.push(String::new());
    lines.push("明细（按严重度排序，最多展示 20 条）：".to_string());

    let mut idx: Vec<usize> = (0..findings.len()).collect();
    idx.sort_by_key(|&i| {
        let f = &findings[i];
        (severity_rank(&f.severity), &f.location.file, f.location.line, &f.id)
    });

    for &i in idx.iter().take(MAX_FINDINGS_IN_SUMMARY) {
        let f = &findings[i];
        let location_display = format_location(f.location.file.as_str(), f.location.line);
        lines.push(format!(
            "- [{}] {} {} {}",
            severity_label(&f.severity),
            f.id,
            f.title,
            location_display
        ));
        if !f.remediation.is_empty() {
            lines.push(format!("  建议: {}", f.remediation));
        }
    }

    if total > MAX_FINDINGS_IN_SUMMARY {
        lines.push(format!(
            "… 省略 {} 条（原始 JSON 已作为第二段输出）。",
            total - MAX_FINDINGS_IN_SUMMARY
        ));
    } else {
        lines.push("原始 JSON 已作为第二段输出。".to_string());
    }

    let used_fallback = findings.iter().any(|f| f.id == "SCAN_FALLBACK");
    if used_fallback {
        lines.push(String::new());
        lines.push("提示: 当前未启用 opengrep 真实扫描。".to_string());
        if let Some(reason) = findings
            .iter()
            .find(|f| f.id == "SCAN_FALLBACK")
            .map(|f| f.description.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            lines.push(format!("原因: {reason}"));
        }
        lines.push("设置 OPENGREP_BIN 与 SEMGREP_RULES_PATH 可启用真实扫描。".to_string());
    }

    lines.join("\n")
}

fn severity_rank(sev: &Severity) -> u8 {
    match sev {
        Severity::Critical => 0,
        Severity::High => 1,
        Severity::Medium => 2,
        Severity::Low => 3,
    }
}

fn severity_label(sev: &Severity) -> &'static str {
    match sev {
        Severity::Critical => "Critical",
        Severity::High => "High",
        Severity::Medium => "Medium",
        Severity::Low => "Low",
    }
}

/// 格式化文件位置信息，使其在 IDE 中可点击
/// 对于存在的文件，生成文件 URI 格式；对于代码片段，使用简化格式
fn format_location(file: &str, line: u32) -> String {
    // 检查是否是真实存在的文件
    if is_real_file(file) {
        // 尝试获取绝对路径
        if let Some(abs_path) = get_absolute_path(file) {
            // 使用绝对路径 + 行号的格式（不使用 file:// 前缀，更兼容 VSCode AI）
            return format!("{}{}", abs_path, if line > 0 { format!(":{}", line) } else { String::new() });
        }
        // 降级到简单格式
        return format!("{}{}", file, if line > 0 { format!(":{}", line) } else { String::new() });
    }

    // 对于代码片段（如 snippet.rs），显示为代码片段
    if file.contains("snippet") || file.contains("demo.") {
        return format!("[代码片段] 第 {} 行", line);
    }

    // 默认格式
    format!("{}{}", file, if line > 0 { format!(":{}", line) } else { String::new() })
}

/// 检查文件路径是否指向真实存在的文件
fn is_real_file(file: &str) -> bool {
    // 排除明显的虚拟文件名（如 snippet.rs）
    let virtual_patterns = ["snippet", "demo.rs", "snippet.rs", "<stdin>"];
    for pattern in virtual_patterns {
        if file.contains(pattern) || file == pattern {
            return false;
        }
    }

    // 尝试检查文件是否存在
    let path = PathBuf::from(file);
    if path.is_absolute() {
        return path.exists();
    } else {
        // 对于相对路径，尝试从当前目录解析
        return std::env::current_dir()
            .ok()
            .and_then(|cwd| cwd.join(&path).canonicalize().ok())
            .map(|p| p.exists())
            .unwrap_or(false);
    }
}

/// 获取文件的绝对路径（标准化为 POSIX 风格）
fn get_absolute_path(file: &str) -> Option<String> {
    let path = PathBuf::from(file);
    let abs_path = if path.is_absolute() {
        path.canonicalize().ok()?
    } else {
        std::env::current_dir().ok()?.join(&path).canonicalize().ok()?
    };
    Some(abs_path.to_string_lossy().replace('\\', "/"))
}
