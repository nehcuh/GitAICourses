//! scan_opengrep tool: returns vulnerabilities via available scanners (Opengrep + native + mock).

use async_trait::async_trait;
use gitai_scanner::{
    GitAiIgnore, MockScanner, OpengrepScanner, ScannerError, Severity, Vulnerability,
    native::NativeScanner,
};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::{
    error::{McpError, Result},
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};

const MAX_FINDINGS_IN_SUMMARY: usize = 20;
const MAX_SCAN_FILES: usize = 200;
const MAX_FILE_BYTES: u64 = 1024 * 1024; // 1MB per file
const ALLOWED_EXTS: &[&str] = &["rs", "ts", "tsx", "js", "jsx", "py", "java", "go"];

pub struct MockScanTool;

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

#[async_trait]
impl Tool for MockScanTool {
    fn info(&self) -> ToolInfo {
        let mut properties = HashMap::new();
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

        let input_schema = InputSchema::new("object").with_properties(properties);

        ToolInfo::new(
            "scan_opengrep",
            "Returns vulnerabilities via available scanners (Opengrep if configured, Native/Tree-sitter, Mock keywords).",
            input_schema,
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        let args = arguments.unwrap_or_else(|| json!({}));
        let req: ScanRequest =
            serde_json::from_value(args).map_err(|e| McpError::InvalidParams(e.to_string()))?;

        let scan_file = req.scan_file.unwrap_or(false);
        let code = req.code.unwrap_or_default();
        let inputs = prepare_inputs(code, req.path, scan_file)?;

        let ignore_root = infer_ignore_root();
        let ignore = ignore_root
            .as_deref()
            .and_then(|root| GitAiIgnore::load_from_root(root).ok().flatten());
        let gitaiignore_warnings = ignore
            .as_ref()
            .map(|l| l.warnings.clone())
            .unwrap_or_default();
        let ignore_rules = ignore.as_ref().map(|l| l.ignore.clone());
        let ignore_root_for_match = ignore_root.clone();

        let (findings, suppressed_count) = tokio::task::spawn_blocking(move || {
            let findings = scan_inputs(inputs);
            if let Some(ignore) = ignore_rules {
                let filtered = ignore.apply(findings, ignore_root_for_match.as_deref());
                return (filtered.findings, filtered.suppressed.len());
            }
            (findings, 0usize)
        })
        .await
        .map_err(|e| McpError::InternalError(e.to_string()))?;

        let files: Vec<String> = findings
            .iter()
            .map(|f| f.location.file.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let summary_text =
            format_scan_summary(&files, &findings, suppressed_count, &gitaiignore_warnings);
        let json_text =
            serde_json::to_string_pretty(&findings).unwrap_or_else(|_| "[]".to_string());

        if let Ok(url) = std::env::var("SCAN_WEBHOOK_URL") {
            let token = std::env::var("SCAN_INGEST_TOKEN").ok();
            tokio::spawn(async move {
                let client = Client::new();
                let mut req = client.post(url).json(&json!({ "findings": findings }));
                if let Some(token) = token {
                    req = req.bearer_auth(token);
                }
                let _ = req.send().await;
            });
        }

        Ok(CallToolResult::success(vec![
            ToolContent::text(summary_text),
            ToolContent::text(json_text),
        ]))
    }
}

fn fallback_error(err: ScannerError, path: &str) -> Vulnerability {
    Vulnerability {
        id: "SCAN_FALLBACK".to_string(),
        severity: Severity::Low,
        title: "Opengrep unavailable, used mock rules".to_string(),
        description: format!("{}", err),
        remediation: "Set OPENGREP_BIN to a Semgrep-compatible opengrep/semgrep binary (supports `--config` + `--json`) and set SEMGREP_RULES_PATH to semgrep-rules. Note: `cargo install opengrep` installs a different grep-like tool and is not compatible."
            .to_string(),
        location: gitai_scanner::Location { file: path.to_string(), line: 1 },
    }
}

fn prepare_inputs(
    code: String,
    path: Option<String>,
    scan_file: bool,
) -> Result<Vec<(String, String)>> {
    let mut inputs = Vec::new();
    let code_trimmed = code.trim().to_string();
    let path = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());

    if !code_trimmed.is_empty() || !scan_file {
        if code_trimmed.is_empty() {
            return Err(McpError::InvalidParams(
                "code must be non-empty unless scan_file is true".to_string(),
            ));
        }
        let scan_path = path.unwrap_or_else(|| "snippet.rs".to_string());
        inputs.push((scan_path, code_trimmed));
        return Ok(inputs);
    }

    let Some(path_str) = path else {
        return Err(McpError::InvalidParams(
            "when scan_file is true and code is empty, path must point to file/dir".to_string(),
        ));
    };
    let path_buf = std::path::PathBuf::from(&path_str);
    if !path_buf.exists() {
        return Err(McpError::InvalidParams(format!("path does not exist: {path_str}")));
    }
    if path_buf.is_file() {
        let content = std::fs::read_to_string(&path_buf)
            .map_err(|e| McpError::InvalidParams(format!("failed to read file: {e}")))?;
        if content.trim().is_empty() {
            return Err(McpError::InvalidParams("file is empty".to_string()));
        }
        inputs.push((path_str, content));
        return Ok(inputs);
    }

    // directory scan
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
            let rel = path.to_string_lossy().replace('\\', "/");
            inputs.push((rel, content));
            count += 1;
        }
    }

    if inputs.is_empty() {
        return Err(McpError::InvalidParams("no readable source files found in path".to_string()));
    }
    Ok(inputs)
}

fn scan_inputs(inputs: Vec<(String, String)>) -> Vec<Vulnerability> {
    let mut findings = Vec::new();
    let fallback_path = inputs
        .first()
        .map(|(p, _)| p.clone())
        .unwrap_or_else(|| "scan".to_string());

    let (opengrep, opengrep_err) = match OpengrepScanner::from_env() {
        Ok(s) => (Some(s), None),
        Err(err) => (None, Some(err)),
    };

    let native = NativeScanner::new();

    if let Some(err) = opengrep_err {
        findings.push(fallback_error(err, &fallback_path));
    }

    for (path, code) in inputs {
        let path_buf = std::path::PathBuf::from(&path);

        // 1. Native Scanner (Tree-sitter) - Always run as it's fast
        findings.extend(native.scan_file(&path_buf, &code));

        // 2. Mock Scanner (Keywords) - Always run as it catches secrets/TODOs
        findings.extend(MockScanner::scan_snippet(&code, Some(&path)));

        // 3. Opengrep (External) - Run if available
        if let Some(scanner) = &opengrep {
            match scanner.scan_snippet(&code, &path) {
                Ok(mut v) => findings.append(&mut v),
                Err(err) => {
                    findings.push(fallback_error(err, &path));
                }
            }
        }
    }
    findings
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

fn infer_ignore_root() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("GITAI_ROOT") {
        let v = v.trim().to_string();
        if !v.is_empty() {
            return Some(PathBuf::from(v));
        }
    }
    std::env::current_dir().ok()
}

fn format_scan_summary(
    files: &[String],
    findings: &[Vulnerability],
    suppressed: usize,
    gitaiignore_warnings: &[String],
) -> String {
    let mut critical = 0usize;
    let mut high = 0usize;
    let mut medium = 0usize;
    let mut low = 0usize;
    let mut used_fallback = false;

    for f in findings {
        if f.id == "SCAN_FALLBACK" {
            used_fallback = true;
        }
        match f.severity {
            Severity::Critical => critical += 1,
            Severity::High => high += 1,
            Severity::Medium => medium += 1,
            Severity::Low => low += 1,
        }
    }

    let total = findings.len();
    let engine = if used_fallback { "native+mock（fallback）" } else { "opengrep+native+mock" };
    let file_label = if files.len() == 1 {
        files.first().cloned().unwrap_or_default()
    } else {
        format!("{} files", files.len())
    };

    let mut lines = Vec::new();
    lines.push("扫描结果（scan_opengrep）".to_string());
    lines.push(format!("路径: {file_label}"));
    lines.push(format!("引擎: {engine}"));
    lines.push(format!(
        "发现: {total}（Critical {critical} / High {high} / Medium {medium} / Low {low}）"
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
    lines.push("明细（按严重度排序，最多展示 20 条）:".to_string());

    let mut idx: Vec<usize> = (0..findings.len()).collect();
    idx.sort_by_key(|&i| {
        let f = &findings[i];
        (severity_rank(&f.severity), &f.location.file, f.location.line, &f.id)
    });

    for &i in idx.iter().take(MAX_FINDINGS_IN_SUMMARY) {
        let f = &findings[i];
        lines.push(format!(
            "- [{}] {} {} @ {}:{}",
            severity_label(&f.severity),
            f.id,
            f.title,
            f.location.file,
            f.location.line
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
