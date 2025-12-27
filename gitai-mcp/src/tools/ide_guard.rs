use async_trait::async_trait;
use gitai_core::{RequirementContext, ScanEnvelopeV1, Severity, Vulnerability};
use gitai_scanner::{PipelineConfig, RemoteScanMode, ScanInputs, scan_pipeline};
use gitai_services::{
    architecture::{Granularity, run_architecture_summary},
    snippets::{read_snippet_under_root, snippet_from_source},
    suggest_fix::{SuggestFixInput, SuggestFixMode, suggest_fix},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::{
    error::{McpError, Result},
    path_input::normalize_path_input,
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};

const DEFAULT_THRESHOLD: Severity = Severity::Medium;
const DEFAULT_BUDGET_MS: u64 = 2000;
const DEFAULT_CONTEXT_LINES: usize = 4;
const DEFAULT_MAX_SNIPPET_CHARS: usize = 4096;

pub struct IdeGuardTool;

impl IdeGuardTool {
    pub fn new() -> Self {
        Self
    }
}

impl Default for IdeGuardTool {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IdeGuardRequest {
    version: u32,
    event: IdeGuardEvent,
    root: String,
    snippet: IdeSnippet,
    #[serde(default)]
    files: HashMap<String, String>,
    threshold_severity: Option<IdeSeverity>,
    budget_ms: Option<u64>,
    include_snippets: Option<bool>,
    snippet_context_lines: Option<usize>,
    requirements: Option<IdeRequirements>,
    arch: Option<IdeArch>,
    ext: Option<HashMap<String, Value>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum IdeGuardEvent {
    ManualScan,
    PostGeneration,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IdeSnippet {
    path: String,
    code: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum IdeSeverity {
    Low,
    Medium,
    High,
    Critical,
}

impl IdeSeverity {
    fn to_core(&self) -> Severity {
        match self {
            IdeSeverity::Low => Severity::Low,
            IdeSeverity::Medium => Severity::Medium,
            IdeSeverity::High => Severity::High,
            IdeSeverity::Critical => Severity::Critical,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IdeRequirements {
    manual_text: Option<String>,
    github: Option<IdeGitHubIssue>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IdeGitHubIssue {
    repo: String,
    issue: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IdeArch {
    enable: Option<bool>,
    granularity: Option<IdeArchGranularity>,
    changed_files: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum IdeArchGranularity {
    File,
    Symbol,
}

impl IdeArchGranularity {
    fn to_services(&self) -> Granularity {
        match self {
            IdeArchGranularity::File => Granularity::File,
            IdeArchGranularity::Symbol => Granularity::Symbol,
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct IdeGuardToml {
    #[serde(default)]
    _version: Option<u32>,
    #[serde(default)]
    ide_guard: IdeGuardDefaults,
    #[serde(default)]
    scan: IdeScanDefaults,
    #[serde(default)]
    architecture: IdeArchitectureDefaults,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct IdeGuardDefaults {
    #[serde(default = "default_threshold_severity")]
    threshold_severity: String,
    #[serde(default = "default_budget_ms")]
    budget_ms: u64,
    #[serde(default = "default_include_snippets")]
    include_snippets: bool,
    #[serde(default = "default_snippet_context_lines")]
    snippet_context_lines: usize,
    #[serde(default = "default_max_snippet_chars")]
    max_snippet_chars: usize,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct IdeScanDefaults {
    #[serde(default = "default_enable_opengrep")]
    enable_opengrep: bool,
    #[serde(default = "default_remote_mode")]
    remote_mode: String,
    #[serde(default = "default_allow_disk_read")]
    allow_disk_read: bool,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct IdeArchitectureDefaults {
    #[serde(default = "default_arch_enable")]
    enable: bool,
    #[serde(default = "default_arch_trigger")]
    trigger: String,
    #[serde(default = "default_arch_granularity")]
    granularity: String,
}

fn default_threshold_severity() -> String {
    "medium".to_string()
}
fn default_budget_ms() -> u64 {
    DEFAULT_BUDGET_MS
}
fn default_include_snippets() -> bool {
    true
}
fn default_snippet_context_lines() -> usize {
    DEFAULT_CONTEXT_LINES
}
fn default_max_snippet_chars() -> usize {
    DEFAULT_MAX_SNIPPET_CHARS
}
fn default_enable_opengrep() -> bool {
    true
}
fn default_remote_mode() -> String {
    "auto".to_string()
}
fn default_allow_disk_read() -> bool {
    true
}
fn default_arch_enable() -> bool {
    true
}
fn default_arch_trigger() -> String {
    "imports_or_cross_file".to_string()
}
fn default_arch_granularity() -> String {
    "symbol".to_string()
}

impl Default for IdeGuardDefaults {
    fn default() -> Self {
        Self {
            threshold_severity: default_threshold_severity(),
            budget_ms: default_budget_ms(),
            include_snippets: default_include_snippets(),
            snippet_context_lines: default_snippet_context_lines(),
            max_snippet_chars: default_max_snippet_chars(),
        }
    }
}

impl Default for IdeScanDefaults {
    fn default() -> Self {
        Self {
            enable_opengrep: default_enable_opengrep(),
            remote_mode: default_remote_mode(),
            allow_disk_read: default_allow_disk_read(),
        }
    }
}

impl Default for IdeArchitectureDefaults {
    fn default() -> Self {
        Self {
            enable: default_arch_enable(),
            trigger: default_arch_trigger(),
            granularity: default_arch_granularity(),
        }
    }
}

impl Default for IdeGuardToml {
    fn default() -> Self {
        Self {
            _version: Some(1),
            ide_guard: IdeGuardDefaults::default(),
            scan: IdeScanDefaults::default(),
            architecture: IdeArchitectureDefaults::default(),
        }
    }
}

#[derive(Debug, Serialize)]
struct IdeGuardResponse {
    version: u32,
    scan: IdeScanOut,
    findings: Vec<IdeFinding>,
    suggest_fix: IdeSuggestFixOut,
    architecture: IdeArchitectureOut,
    meta: IdeMeta,
}

#[derive(Debug, Serialize)]
struct IdeScanOut {
    envelope: ScanEnvelopeV1,
}

#[derive(Debug, Serialize)]
struct IdeFinding {
    vulnerability: Vulnerability,
    #[serde(skip_serializing_if = "Option::is_none")]
    snippet: Option<IdeFindingSnippet>,
}

#[derive(Debug, Serialize)]
struct IdeFindingSnippet {
    path: String,
    line: u32,
    context_lines: usize,
    text: String,
    source: IdeSnippetSource,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum IdeSnippetSource {
    Host,
    Disk,
    Missing,
}

#[derive(Debug, Serialize)]
struct IdeSuggestFixOut {
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    payload: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    explanation: Option<String>,
}

#[derive(Debug, Serialize)]
struct IdeArchitectureOut {
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    payload: Option<Value>,
    violations: Vec<Value>,
}

#[derive(Debug, Serialize)]
struct IdeMeta {
    budget_ms: u64,
    elapsed_ms: u64,
    used_fallback: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
}

#[async_trait]
impl Tool for IdeGuardTool {
    fn info(&self) -> ToolInfo {
        let mut props = HashMap::new();
        props.insert(
            "version".into(),
            json!({"type":"number","description":"Schema version (v1)."}),
        );
        props.insert(
            "event".into(),
            json!({"type":"string","enum":["manual_scan","post_generation"]}),
        );
        props.insert("root".into(), json!({"type":"string","description":"Workspace root."}));
        props.insert(
            "snippet".into(),
            json!({"type":"object","properties":{"path":{"type":"string"},"code":{"type":"string"}}}),
        );
        props.insert(
            "files".into(),
            json!({"type":"object","additionalProperties":{"type":"string"},"description":"Optional full file contents keyed by relative path."}),
        );
        props.insert(
            "threshold_severity".into(),
            json!({"type":"string","enum":["low","medium","high","critical"]}),
        );
        props.insert("budget_ms".into(), json!({"type":"number"}));
        props.insert("include_snippets".into(), json!({"type":"boolean"}));
        props.insert("snippet_context_lines".into(), json!({"type":"number"}));
        props.insert(
            "requirements".into(),
            json!({"type":"object","description":"Optional requirements context (manual/github)."}),
        );
        props.insert(
            "arch".into(),
            json!({"type":"object","description":"Optional architecture settings."}),
        );
        props.insert("ext".into(), json!({"type":"object"}));

        ToolInfo::new(
            "ide_guard",
            "IDE-friendly guard: scan + snippets + optional suggest_fix + optional architecture summary.",
            InputSchema::new("object")
                .with_required(vec![
                    "version".into(),
                    "event".into(),
                    "root".into(),
                    "snippet".into(),
                ])
                .with_properties(props),
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        let args = arguments.unwrap_or_else(|| json!({}));
        let req: IdeGuardRequest =
            serde_json::from_value(args).map_err(|e| McpError::InvalidParams(e.to_string()))?;

        if req.version != 1 {
            return Err(McpError::InvalidParams("ide_guard.version must be 1".to_string()));
        }
        if req.ext.as_ref().is_some_and(|m| !m.is_empty()) {
            return Err(McpError::InvalidParams(
                "ext must be empty in v1 strict schema".to_string(),
            ));
        }

        let started = Instant::now();
        let root = PathBuf::from(normalize_path_input(req.root.as_str()));
        let cfg = IdeGuardToml::load(&root);

        let threshold = req
            .threshold_severity
            .as_ref()
            .map(IdeSeverity::to_core)
            .unwrap_or_else(|| {
                parse_threshold(&cfg.ide_guard.threshold_severity).unwrap_or(DEFAULT_THRESHOLD)
            });
        let budget_ms = req.budget_ms.unwrap_or(cfg.ide_guard.budget_ms).max(1);
        let include_snippets = req
            .include_snippets
            .unwrap_or(cfg.ide_guard.include_snippets);
        let context_lines = req
            .snippet_context_lines
            .unwrap_or(cfg.ide_guard.snippet_context_lines);
        let max_snippet_chars = cfg.ide_guard.max_snippet_chars.max(64);

        let mut notes = Vec::new();
        if let Some(r) = req.requirements.as_ref()
            && let Some(github) = r.github.as_ref()
        {
            notes.push(format!("github requirements requested: {}#{}", github.repo, github.issue));
            notes.push(
                "github requirements are not fetched by ide_guard v1; call github_issue_context explicitly".to_string(),
            );
        }

        let snippet_path = normalize_rel_path(&req.snippet.path).map_err(|e| {
            McpError::InvalidParams(format!(
                "invalid snippet.path '{}': {}. Must be a relative path without '..' components.",
                req.snippet.path, e
            ))
        })?;
        if req.snippet.code.trim().is_empty() {
            return Err(McpError::InvalidParams("snippet.code must be non-empty".to_string()));
        }

        let scan_inputs = build_scan_inputs(&snippet_path, &req.snippet.code, &req.files);
        let (envelope, used_fallback, mut scan_notes) =
            run_scan_with_budget(scan_inputs, budget_ms, &cfg).await;
        notes.append(&mut scan_notes);

        let mut findings_out = Vec::new();
        for v in &envelope.findings {
            let snippet = if include_snippets {
                Some(render_finding_snippet(
                    &root,
                    &req.files,
                    &v.location.file,
                    v.location.line,
                    context_lines,
                    max_snippet_chars,
                    cfg.scan.allow_disk_read,
                ))
            } else {
                None
            };
            findings_out.push(IdeFinding { vulnerability: v.clone(), snippet });
        }

        let suggest_enabled = envelope
            .findings
            .iter()
            .any(|v| severity_ge(&v.severity, &threshold));

        let suggest_fix = if suggest_enabled {
            let (prompt, payload, explanation) =
                build_suggest_fix(&root, &envelope, &findings_out, req.requirements.as_ref());
            IdeSuggestFixOut {
                enabled: true,
                prompt: Some(prompt),
                payload: Some(payload),
                explanation: Some(explanation),
            }
        } else {
            IdeSuggestFixOut { enabled: false, prompt: None, payload: None, explanation: None }
        };

        let architecture = build_architecture(&root, &req, &cfg, &envelope, budget_ms).await;

        let elapsed_ms = started.elapsed().as_millis() as u64;
        let resp = IdeGuardResponse {
            version: 1,
            scan: IdeScanOut { envelope },
            findings: findings_out,
            suggest_fix,
            architecture,
            meta: IdeMeta { budget_ms, elapsed_ms, used_fallback, notes },
        };

        let json_text = serde_json::to_string_pretty(&resp).unwrap_or_else(|_| {
            serde_json::to_string(&resp).unwrap_or_else(|_| "{\"version\":1}".into())
        });
        Ok(CallToolResult::success(vec![ToolContent::text(json_text)]))
    }
}

impl IdeGuardToml {
    fn load(root: &Path) -> Self {
        let project = root.join(".gitai").join("ide_guard.toml");
        if let Some(cfg) = try_read_toml::<Self>(&project) {
            return cfg;
        }
        if let Some(home) = home_dir() {
            let user = home.join(".config").join("gitai").join("ide_guard.toml");
            if let Some(cfg) = try_read_toml::<Self>(&user) {
                return cfg;
            }
        }
        Self::default()
    }
}

fn try_read_toml<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let content = fs::read_to_string(path).ok()?;
    toml::from_str(&content).ok()
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn parse_threshold(raw: &str) -> Option<Severity> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "low" => Some(Severity::Low),
        "medium" => Some(Severity::Medium),
        "high" => Some(Severity::High),
        "critical" => Some(Severity::Critical),
        _ => None,
    }
}

fn severity_ge(a: &Severity, b: &Severity) -> bool {
    severity_rank(a) >= severity_rank(b)
}

fn severity_rank(s: &Severity) -> u8 {
    match s {
        Severity::Low => 1,
        Severity::Medium => 2,
        Severity::High => 3,
        Severity::Critical => 4,
    }
}

fn build_scan_inputs(
    snippet_path: &str,
    snippet_code: &str,
    files: &HashMap<String, String>,
) -> ScanInputs {
    if files.is_empty() {
        return ScanInputs::Snippet {
            code: snippet_code.to_string(),
            path: snippet_path.to_string(),
        };
    }
    let mut list = Vec::new();
    let mut seen = HashSet::new();
    for (p, c) in files {
        if let Ok(rel) = normalize_rel_path(p)
            && seen.insert(rel.clone())
        {
            list.push((rel, c.clone()));
        }
    }
    if !seen.contains(snippet_path) {
        list.push((snippet_path.to_string(), snippet_code.to_string()));
    }
    ScanInputs::Files(list)
}

async fn run_scan_with_budget(
    inputs: ScanInputs,
    budget_ms: u64,
    cfg: &IdeGuardToml,
) -> (ScanEnvelopeV1, bool, Vec<String>) {
    let mut notes = Vec::new();
    let remote_client = match gitai_scanner::remote_sast::SastClient::from_env() {
        Ok(v) => v,
        Err(err) => {
            notes.push(format!("remote_sast client unavailable: {err}"));
            None
        }
    };

    let remote_mode = match cfg.scan.remote_mode.trim().to_ascii_lowercase().as_str() {
        "off" => RemoteScanMode::Off,
        "always" => RemoteScanMode::Always,
        _ => RemoteScanMode::Auto,
    };

    // If the user disabled opengrep in config, we can force it off by masking env availability.
    // For v1, we rely on scan_pipeline internals; disable is best-effort (note-only).
    if !cfg.scan.enable_opengrep {
        notes.push("enable_opengrep=false is best-effort in v1; pipeline may still attempt opengrep if configured".to_string());
    }

    let config = PipelineConfig { remote_mode, remote_client, ignore_root: None };
    let budget = Duration::from_millis(budget_ms);
    let res = tokio::time::timeout(budget, scan_pipeline(inputs, config)).await;
    match res {
        Ok(Ok(out)) => {
            let used_fallback = out.envelope.used_fallback;
            if !out.extra_warnings.is_empty() {
                notes.extend(out.extra_warnings);
            }
            (out.envelope, used_fallback, notes)
        }
        Ok(Err(err)) => {
            notes.push(format!("scan_pipeline failed: {err}"));
            (
                ScanEnvelopeV1::new(
                    "scan_pipeline_error".to_string(),
                    true,
                    Some(err.to_string()),
                    false,
                    notes.clone(),
                    Vec::new(),
                    Vec::new(),
                ),
                true,
                notes,
            )
        }
        Err(_) => {
            notes.push("scan timed out by budget_ms".to_string());
            (
                ScanEnvelopeV1::new(
                    "scan_pipeline_timeout".to_string(),
                    true,
                    Some("time_budget".to_string()),
                    false,
                    notes.clone(),
                    Vec::new(),
                    Vec::new(),
                ),
                true,
                notes,
            )
        }
    }
}

fn render_finding_snippet(
    root: &Path,
    host_files: &HashMap<String, String>,
    file: &str,
    line: u32,
    context_lines: usize,
    max_chars: usize,
    allow_disk_read: bool,
) -> IdeFindingSnippet {
    let rel = normalize_rel_path(file).unwrap_or_else(|_| file.trim().to_string());
    if let Some(src) = host_files.get(&rel) {
        let mut text = snippet_from_source(src, line, context_lines);
        text.truncate(max_chars);
        return IdeFindingSnippet {
            path: rel,
            line,
            context_lines,
            text,
            source: IdeSnippetSource::Host,
        };
    }
    if allow_disk_read
        && let Some(mut text) = read_snippet_under_root(root, &rel, line, context_lines)
    {
        text.truncate(max_chars);
        return IdeFindingSnippet {
            path: rel,
            line,
            context_lines,
            text,
            source: IdeSnippetSource::Disk,
        };
    }
    IdeFindingSnippet {
        path: rel,
        line,
        context_lines,
        text: String::new(),
        source: IdeSnippetSource::Missing,
    }
}

fn build_suggest_fix(
    root: &Path,
    envelope: &ScanEnvelopeV1,
    findings: &[IdeFinding],
    requirements: Option<&IdeRequirements>,
) -> (String, Value, String) {
    let mut code_snippets = HashMap::<String, String>::new();
    for f in findings {
        if let Some(s) = f.snippet.as_ref()
            && !s.text.trim().is_empty()
        {
            code_snippets.insert(s.path.clone(), s.text.clone());
        }
    }

    let req_ctx = requirements
        .and_then(|r| r.manual_text.as_deref())
        .and_then(build_manual_requirement_context);

    let out = suggest_fix(SuggestFixInput {
        vulnerabilities: envelope.findings.clone(),
        code_snippets: Some(code_snippets),
        dependencies: None,
        requirements: req_ctx,
        language: None,
        mode: SuggestFixMode::Both,
        resolve_downstream: false,
        root: Some(root.to_path_buf()),
    })
    .unwrap_or_else(|e| {
        let payload = json!({"prompt":"","error": e.to_string()});
        gitai_services::suggest_fix::SuggestFixOutput {
            summary: format!("suggest_fix failed: {e}"),
            payload_json: payload,
        }
    });

    let prompt = out
        .payload_json
        .get("prompt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    (prompt, out.payload_json, out.summary)
}

fn build_manual_requirement_context(raw: &str) -> Option<RequirementContext> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }

    let mut ac = Vec::new();
    for line in raw.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        let l = l
            .trim_start_matches("- [ ]")
            .trim_start_matches("- [x]")
            .trim_start_matches("-")
            .trim_start_matches('*')
            .trim();
        if !l.is_empty() {
            ac.push(l.to_string());
        }
        if ac.len() >= 20 {
            break;
        }
    }
    if ac.is_empty() {
        ac.push(raw.lines().next().unwrap_or(raw).to_string());
    }

    Some(RequirementContext {
        source: "manual".to_string(),
        repo: "".to_string(),
        kind: "manual".to_string(),
        number: 0,
        title: "Manual Requirements".to_string(),
        url: "".to_string(),
        labels: Vec::new(),
        assignees: Vec::new(),
        body_excerpt: raw.chars().take(5000).collect(),
        acceptance_criteria: ac,
        truncated: raw.len() > 5000,
        truncated_reason: (raw.len() > 5000).then_some("max_len".to_string()),
    })
}

async fn build_architecture(
    root: &Path,
    req: &IdeGuardRequest,
    cfg: &IdeGuardToml,
    envelope: &ScanEnvelopeV1,
    budget_ms: u64,
) -> IdeArchitectureOut {
    let arch_req = req.arch.as_ref();
    let enabled = arch_req
        .and_then(|a| a.enable)
        .unwrap_or(cfg.architecture.enable);
    if !enabled {
        return IdeArchitectureOut {
            enabled: false,
            summary: None,
            payload: None,
            violations: Vec::new(),
        };
    }

    let trigger = cfg.architecture.trigger.trim().to_ascii_lowercase();
    let cross_file_signal = envelope
        .findings
        .iter()
        .map(|v| v.location.file.as_str())
        .collect::<HashSet<_>>()
        .len()
        > 1
        || !req.files.is_empty()
        || matches!(req.event, IdeGuardEvent::PostGeneration);
    let should_run = match trigger.as_str() {
        "always" => true,
        "never" => false,
        _ => cross_file_signal,
    };
    if !should_run {
        return IdeArchitectureOut {
            enabled: false,
            summary: None,
            payload: None,
            violations: Vec::new(),
        };
    }

    let granularity = arch_req
        .and_then(|a| a.granularity.as_ref())
        .map(IdeArchGranularity::to_services)
        .unwrap_or_else(|| {
            match cfg
                .architecture
                .granularity
                .trim()
                .to_ascii_lowercase()
                .as_str()
            {
                "file" => Granularity::File,
                _ => Granularity::Symbol,
            }
        });

    let changed_files = arch_req
        .and_then(|a| a.changed_files.clone())
        .unwrap_or_else(|| vec![req.snippet.path.clone()]);

    let target = normalize_rel_path(&req.snippet.path).unwrap_or_else(|_| req.snippet.path.clone());
    let budget = Duration::from_millis(budget_ms.min(3000));
    let res = tokio::time::timeout(
        budget,
        run_architecture_summary(root, &target, &changed_files, false, granularity),
    )
    .await;
    match res {
        Ok(Ok(out)) => IdeArchitectureOut {
            enabled: true,
            summary: Some(out.summary),
            payload: Some(out.payload),
            violations: Vec::new(),
        },
        Ok(Err(err)) => IdeArchitectureOut {
            enabled: true,
            summary: None,
            payload: Some(json!({"error": err.to_string()})),
            violations: Vec::new(),
        },
        Err(_) => IdeArchitectureOut {
            enabled: true,
            summary: None,
            payload: Some(json!({"error": "time_budget"})),
            violations: Vec::new(),
        },
    }
}

fn normalize_rel_path(input: &str) -> std::result::Result<String, String> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err("empty path".to_string());
    }
    if raw.starts_with('/') || raw.contains('\\') {
        return Err("absolute or non-posix path".to_string());
    }
    let raw = raw
        .strip_prefix("a/")
        .or_else(|| raw.strip_prefix("b/"))
        .unwrap_or(raw);
    let mut parts = Vec::new();
    for part in raw.split('/') {
        match part {
            "" | "." => continue,
            ".." => return Err("path traversal".to_string()),
            _ => parts.push(part),
        }
    }
    if parts.is_empty() {
        return Err("empty normalized path".to_string());
    }
    Ok(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    #[tokio::test]
    async fn ide_guard_returns_single_json_text() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().to_string_lossy().to_string();

        let args = json!({
            "version": 1,
            "event": "manual_scan",
            "root": root,
            "snippet": { "path": "src/main.rs", "code": "let password = \"x\";\n" },
            "files": { "src/main.rs": "let password = \"x\";\n" },
            "threshold_severity": "medium",
            "budget_ms": 2000,
            "include_snippets": true,
            "snippet_context_lines": 2,
            "ext": {}
        });

        let tool = IdeGuardTool::new();
        let out = tool.call(Some(args)).await.unwrap();
        assert_eq!(out.content.len(), 1);
        let ToolContent::Text { text } = &out.content[0] else {
            panic!("expected text");
        };
        let v: Value = serde_json::from_str(text).expect("json");
        assert_eq!(v.get("version").and_then(|v| v.as_u64()), Some(1));
        assert!(v.get("scan").is_some());
        assert!(v.get("findings").is_some());
    }
}
