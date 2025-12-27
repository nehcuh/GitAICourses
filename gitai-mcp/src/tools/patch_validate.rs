use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use crate::{
    error::{McpError, Result},
    path_input::normalize_path_input,
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};

const HARD_MAX_FILES: usize = 50;
const HARD_MAX_CHANGED_LINES: usize = 5000;

pub struct PatchValidateTool;

impl PatchValidateTool {
    pub fn new() -> Self {
        Self
    }
}

impl Default for PatchValidateTool {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PatchValidateRequest {
    version: u32,
    root: String,
    diff: String,
    policy: Option<PatchPolicy>,
    findings_files: Option<Vec<String>>,
    ext: Option<HashMap<String, Value>>,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum PatchPolicy {
    Strict,
    Bounded,
}

impl PatchPolicy {
    fn as_str(self) -> &'static str {
        match self {
            PatchPolicy::Strict => "strict",
            PatchPolicy::Bounded => "bounded",
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct PatchValidateToml {
    #[serde(default)]
    _version: Option<u32>,
    #[serde(default)]
    patch_validate: PatchValidateDefaults,
    #[serde(default)]
    lockfiles: LockfilesDefaults,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct PatchValidateDefaults {
    #[serde(default = "default_policy")]
    default_policy: String,
    #[serde(default = "default_max_files")]
    max_files: usize,
    #[serde(default = "default_max_lines")]
    max_lines: usize,
    #[serde(default = "default_deny_globs")]
    deny_globs: Vec<String>,
    #[serde(default = "default_allow_create")]
    allow_create: bool,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct LockfilesDefaults {
    #[serde(default = "default_lockfiles_mode")]
    mode: String,
}

fn default_policy() -> String {
    "strict".to_string()
}
fn default_max_files() -> usize {
    8
}
fn default_max_lines() -> usize {
    400
}
fn default_allow_create() -> bool {
    true
}
fn default_lockfiles_mode() -> String {
    "warn".to_string()
}
fn default_deny_globs() -> Vec<String> {
    vec!["**/.git/**".to_string(), "**/target/**".to_string()]
}

impl Default for PatchValidateDefaults {
    fn default() -> Self {
        Self {
            default_policy: default_policy(),
            max_files: default_max_files(),
            max_lines: default_max_lines(),
            deny_globs: default_deny_globs(),
            allow_create: default_allow_create(),
        }
    }
}

impl Default for LockfilesDefaults {
    fn default() -> Self {
        Self { mode: default_lockfiles_mode() }
    }
}

impl Default for PatchValidateToml {
    fn default() -> Self {
        Self {
            _version: Some(1),
            patch_validate: PatchValidateDefaults::default(),
            lockfiles: LockfilesDefaults::default(),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
struct PatchValidateResponse {
    version: u32,
    ok: bool,
    normalized_diff: Option<String>,
    stats: PatchStats,
    risks: Vec<PatchRisk>,
    explanation: String,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "snake_case")]
struct PatchStats {
    files_touched: usize,
    files_created: usize,
    lines_added: usize,
    lines_removed: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
struct PatchRisk {
    kind: String,
    severity: PatchSeverity,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    evidence: Option<Value>,
}

#[derive(Debug, Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum PatchSeverity {
    Low,
    Medium,
    High,
    Critical,
}

#[async_trait]
impl Tool for PatchValidateTool {
    fn info(&self) -> ToolInfo {
        let mut props = HashMap::new();
        props.insert(
            "version".into(),
            json!({"type":"number","description":"Schema version (v1)."}),
        );
        props.insert(
            "root".into(),
            json!({"type":"string","description":"Workspace root (must be a directory)."}),
        );
        props.insert(
            "diff".into(),
            json!({"type":"string","description":"Unified diff; may omit diff --git header; must include ---/+++ and at least one @@ hunk."}),
        );
        props.insert(
            "policy".into(),
            json!({"type":"string","enum":["strict","bounded"],"description":"Validation policy; default from patch_validate.toml."}),
        );
        props.insert(
            "findings_files".into(),
            json!({"type":"array","items":{"type":"string"},"description":"Allowed files set for policy=strict (relative to root)."}),
        );
        props.insert("ext".into(), json!({"type":"object","description":"Reserved for extensions; keep empty in strict mode."}));

        ToolInfo::new(
            "patch_validate",
            "Validate and normalize a unified diff for IDE patch application.",
            InputSchema::new("object")
                .with_required(vec!["version".into(), "root".into(), "diff".into()])
                .with_properties(props),
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        let args = arguments.unwrap_or_else(|| json!({}));
        let req: PatchValidateRequest =
            serde_json::from_value(args).map_err(|e| McpError::InvalidParams(e.to_string()))?;

        if req.version != 1 {
            return Err(McpError::InvalidParams("patch_validate.version must be 1".to_string()));
        }
        if req.diff.trim().is_empty() {
            return Err(McpError::InvalidParams("diff must be non-empty".to_string()));
        }
        if req.ext.as_ref().is_some_and(|m| !m.is_empty()) {
            return Err(McpError::InvalidParams(
                "ext must be empty in v1 strict schema".to_string(),
            ));
        }

        let root = PathBuf::from(normalize_path_input(&req.root));
        let config = PatchValidateToml::load(&root);
        let policy = req.policy.unwrap_or_else(|| {
            PatchPolicy::from_default_str(&config.patch_validate.default_policy)
        });

        let allowed_files = match policy {
            PatchPolicy::Strict => {
                let Some(files) = req.findings_files else {
                    return Err(McpError::InvalidParams(
                        "findings_files is required when policy=strict".to_string(),
                    ));
                };
                files
                    .into_iter()
                    .map(|p| normalize_rel_path(&p))
                    .collect::<std::result::Result<BTreeSet<_>, _>>()
                    .map_err(|e| {
                        McpError::InvalidParams(format!(
                            "invalid findings_files entry. Must be relative paths without '..' or absolute paths. Error: {}",
                            e
                        ))
                    })?
            }
            PatchPolicy::Bounded => BTreeSet::new(),
        };

        let out = validate_and_normalize(&root, &req.diff, policy, &allowed_files, &config);
        let json_text = serde_json::to_string_pretty(&out).unwrap_or_else(|_| {
            serde_json::to_string(&out).unwrap_or_else(|_| "{\"version\":1,\"ok\":false}".into())
        });
        Ok(CallToolResult::success(vec![ToolContent::text(json_text)]))
    }
}

impl PatchPolicy {
    fn from_default_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "bounded" => PatchPolicy::Bounded,
            _ => PatchPolicy::Strict,
        }
    }
}

impl PatchValidateToml {
    fn load(root: &Path) -> Self {
        let project = root.join(".gitai").join("patch_validate.toml");
        if let Some(cfg) = try_read_toml::<Self>(&project) {
            return cfg;
        }
        if let Some(home) = home_dir() {
            let user = home
                .join(".config")
                .join("gitai")
                .join("patch_validate.toml");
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

fn validate_and_normalize(
    root: &Path,
    diff: &str,
    policy: PatchPolicy,
    allowed_files: &BTreeSet<String>,
    config: &PatchValidateToml,
) -> PatchValidateResponse {
    let mut risks = Vec::new();
    let mut stats = PatchStats::default();

    if !root.is_dir() {
        risks.push(PatchRisk {
            kind: "path_outside_root".to_string(),
            severity: PatchSeverity::High,
            message: format!("root must be an existing directory. Got: '{}'. For IDE integration, use file:/// URIs or Markdown links like [@Project](file:///...)", root.display()),
            files: None,
            evidence: Some(json!({"root": root.to_string_lossy()})),
        });
        return PatchValidateResponse {
            version: 1,
            ok: false,
            normalized_diff: None,
            stats,
            risks,
            explanation: "Invalid root directory.".to_string(),
        };
    }

    if diff.contains("GIT binary patch") {
        risks.push(PatchRisk {
            kind: "binary_patch_detected".to_string(),
            severity: PatchSeverity::Critical,
            message: "Binary patch detected; refusing to normalize.".to_string(),
            files: None,
            evidence: None,
        });
        return PatchValidateResponse {
            version: 1,
            ok: false,
            normalized_diff: None,
            stats,
            risks,
            explanation: "Binary patches are not supported.".to_string(),
        };
    }

    let parsed = match parse_unified_diff(diff) {
        Ok(v) => v,
        Err(kind) => {
            risks.push(PatchRisk {
                kind: kind.to_string(),
                severity: PatchSeverity::Critical,
                message: "Invalid unified diff format.".to_string(),
                files: None,
                evidence: None,
            });
            return PatchValidateResponse {
                version: 1,
                ok: false,
                normalized_diff: None,
                stats,
                risks,
                explanation: "Unable to parse unified diff.".to_string(),
            };
        }
    };

    let max_files = config.patch_validate.max_files.min(HARD_MAX_FILES);
    let max_lines = config.patch_validate.max_lines.min(HARD_MAX_CHANGED_LINES);

    let mut normalized = String::new();
    let mut touched = BTreeSet::<String>::new();
    let mut created_files = 0usize;
    let mut changed_lines = 0usize;

    for fp in &parsed.files {
        let rel = fp
            .target_path()
            .ok_or("ambiguous_file_header")
            .and_then(|p| normalize_rel_path(p).map_err(|_| "ambiguous_file_header"));
        let rel = match rel {
            Ok(r) => r,
            Err(kind) => {
                risks.push(PatchRisk {
                    kind: kind.to_string(),
                    severity: PatchSeverity::High,
                    message: "Unable to determine file path from diff headers.".to_string(),
                    files: None,
                    evidence: None,
                });
                return PatchValidateResponse {
                    version: 1,
                    ok: false,
                    normalized_diff: None,
                    stats,
                    risks,
                    explanation: "Ambiguous file header.".to_string(),
                };
            }
        };

        if fp.is_create() {
            created_files += 1;
            if !config.patch_validate.allow_create {
                risks.push(PatchRisk {
                    kind: "creates_new_files".to_string(),
                    severity: PatchSeverity::High,
                    message: "Creating new files is not allowed by policy.".to_string(),
                    files: Some(vec![rel.clone()]),
                    evidence: None,
                });
            }
        }

        if policy == PatchPolicy::Strict && !allowed_files.contains(&rel) {
            risks.push(PatchRisk {
                kind: "touches_outside_findings".to_string(),
                severity: PatchSeverity::High,
                message: format!("Touched file is not in findings_files: {rel}"),
                files: Some(vec![rel.clone()]),
                evidence: Some(json!({"policy": policy.as_str()})),
            });
        }

        if rel == "target" || rel.starts_with("target/") || rel.contains("/target/") {
            risks.push(PatchRisk {
                kind: "touches_generated_dir".to_string(),
                severity: PatchSeverity::Low,
                message: "Patch touches a generated/build output directory (target/).".to_string(),
                files: Some(vec![rel.clone()]),
                evidence: None,
            });
        }

        if config
            .patch_validate
            .deny_globs
            .iter()
            .any(|g| glob_match(g, &rel))
        {
            risks.push(PatchRisk {
                kind: "denied_path".to_string(),
                severity: PatchSeverity::High,
                message: "Touched path is denied by configuration.".to_string(),
                files: Some(vec![rel.clone()]),
                evidence: Some(json!({"deny_globs": config.patch_validate.deny_globs.clone()})),
            });
        }

        if is_lockfile(&rel) {
            match config.lockfiles.mode.as_str() {
                "deny" => risks.push(PatchRisk {
                    kind: "touches_lockfile".to_string(),
                    severity: PatchSeverity::High,
                    message: "Lockfile modifications are denied by configuration.".to_string(),
                    files: Some(vec![rel.clone()]),
                    evidence: Some(json!({"mode": "deny"})),
                }),
                "warn" => risks.push(PatchRisk {
                    kind: "touches_lockfile".to_string(),
                    severity: PatchSeverity::Medium,
                    message: "Patch touches a lockfile.".to_string(),
                    files: Some(vec![rel.clone()]),
                    evidence: Some(json!({"mode": "warn"})),
                }),
                _ => {}
            }
        }

        if !is_under_root(root, &rel) {
            risks.push(PatchRisk {
                kind: "path_outside_root".to_string(),
                severity: PatchSeverity::High,
                message: "Patch path escapes root.".to_string(),
                files: Some(vec![rel.clone()]),
                evidence: None,
            });
        }

        let mut file_added = 0usize;
        let mut file_removed = 0usize;
        for line in fp.hunk_lines() {
            if line.starts_with('+') && !line.starts_with("+++") {
                file_added += 1;
            } else if line.starts_with('-') && !line.starts_with("---") {
                file_removed += 1;
            }
        }
        changed_lines = changed_lines.saturating_add(file_added + file_removed);
        stats.lines_added += file_added;
        stats.lines_removed += file_removed;

        scan_dangerous_changes(fp, &rel, &mut risks);

        touched.insert(rel.clone());

        normalized.push_str(&fp.to_normalized_diff(&rel));
        if !normalized.ends_with('\n') {
            normalized.push('\n');
        }
    }

    stats.files_touched = touched.len();
    stats.files_created = created_files;

    if stats.files_touched == 0 || !parsed.has_any_hunk {
        risks.push(PatchRisk {
            kind: "invalid_diff_format".to_string(),
            severity: PatchSeverity::High,
            message: "Diff must include at least one file and at least one @@ hunk.".to_string(),
            files: None,
            evidence: None,
        });
    }

    if stats.files_touched > HARD_MAX_FILES || changed_lines > HARD_MAX_CHANGED_LINES {
        risks.push(PatchRisk {
            kind: "too_large_patch".to_string(),
            severity: PatchSeverity::High,
            message: "Patch exceeds hard safety limits.".to_string(),
            files: None,
            evidence: Some(json!({"hard_max_files": HARD_MAX_FILES, "hard_max_lines": HARD_MAX_CHANGED_LINES, "files_touched": stats.files_touched, "changed_lines": changed_lines})),
        });
    }

    if policy == PatchPolicy::Bounded && stats.files_touched > max_files {
        risks.push(PatchRisk {
            kind: "too_large_patch".to_string(),
            severity: PatchSeverity::High,
            message: "Patch exceeds max_files.".to_string(),
            files: None,
            evidence: Some(json!({"max_files": max_files, "files_touched": stats.files_touched})),
        });
    }
    if policy == PatchPolicy::Bounded && changed_lines > max_lines {
        risks.push(PatchRisk {
            kind: "too_large_patch".to_string(),
            severity: PatchSeverity::High,
            message: "Patch exceeds max_lines.".to_string(),
            files: None,
            evidence: Some(json!({"max_lines": max_lines, "changed_lines": changed_lines})),
        });
    }

    let blocking = risks
        .iter()
        .any(|r| matches!(r.severity, PatchSeverity::High | PatchSeverity::Critical));
    let ok = !blocking;
    PatchValidateResponse {
        version: 1,
        ok,
        normalized_diff: ok.then_some(normalized),
        stats,
        risks,
        explanation: if ok {
            "Patch validated and normalized.".to_string()
        } else {
            "Patch rejected due to blocking risks.".to_string()
        },
    }
}

fn scan_dangerous_changes(fp: &ParsedFilePatch, rel: &str, risks: &mut Vec<PatchRisk>) {
    let mut added = String::new();
    let mut removed = String::new();

    for line in fp.hunk_lines() {
        if let Some(rest) = line.strip_prefix('+')
            && !line.starts_with("++")
        {
            added.push_str(rest);
            added.push('\n');
        }
        if let Some(rest) = line.strip_prefix('-')
            && !line.starts_with("---")
        {
            removed.push_str(rest);
            removed.push('\n');
        }
    }

    if added.is_empty() && removed.is_empty() {
        return;
    }

    let mut maybe = Vec::new();

    // Shell execution detection (added lines)
    if added.contains(r#"Command::new("sh")"#)
        || added.contains(r#"Command::new("bash")"#)
        || added.contains("system(")
        || added.contains("eval(")
    {
        maybe.push((
            "introduces_shell_execution",
            PatchSeverity::Medium,
            "Added code may execute shell commands.",
        ));
    }

    // Hardcoded secret detection (added lines)
    if added.contains("API_KEY")
        || added.contains("SECRET")
        || added.contains("PASSWORD")
        || added.contains("TOKEN")
        || added.contains("-----BEGIN")
    {
        maybe.push((
            "introduces_hardcoded_secret",
            PatchSeverity::Medium,
            "Added code may include a hardcoded secret.",
        ));
    }

    // Weakened security checks detection (removed but not added back)
    // Simple heuristic: check if authentication/validation patterns are removed
    let added_auth = added.contains("auth")
        || added.contains("verify")
        || added.contains("check")
        || added.contains("validate")
        || added.contains("authenticate");
    let removed_auth = removed.contains("auth")
        || removed.contains("verify")
        || removed.contains("check")
        || removed.contains("validate")
        || removed.contains("authenticate");

    // If authentication/validation code is removed but not added back
    if removed_auth && !added_auth {
        maybe.push((
            "weakens_security_checks",
            PatchSeverity::Medium,
            "Added code may remove or weaken authentication or validation checks.",
        ));
    }

    if !maybe.is_empty() {
        for (kind, severity, message) in maybe {
            risks.push(PatchRisk {
                kind: kind.to_string(),
                severity,
                message: message.to_string(),
                files: Some(vec![rel.to_string()]),
                evidence: None,
            });
        }
    }
}

fn is_lockfile(rel: &str) -> bool {
    matches!(
        rel,
        "Cargo.lock"
            | "package-lock.json"
            | "pnpm-lock.yaml"
            | "yarn.lock"
            | "go.sum"
            | "poetry.lock"
    )
}

fn is_under_root(root: &Path, rel: &str) -> bool {
    let Ok(p) = normalize_rel_path(rel) else { return false };
    let full = root.join(p);
    match (root.canonicalize(), full.canonicalize()) {
        (Ok(root_can), Ok(full_can)) => full_can.starts_with(root_can),
        _ => full.starts_with(root),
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

fn glob_match(pattern: &str, path: &str) -> bool {
    if let Some(rest) = pattern.strip_prefix("**/")
        && glob_match(rest, path)
    {
        return true;
    }
    glob_match_inner(pattern.as_bytes(), path.as_bytes())
}

fn glob_match_inner(pat: &[u8], text: &[u8]) -> bool {
    let mut memo: Vec<Vec<Option<bool>>> = vec![vec![None; text.len() + 1]; pat.len() + 1];
    glob_match_memo(pat, text, 0, 0, &mut memo)
}

fn glob_match_memo(
    pat: &[u8],
    text: &[u8],
    i: usize,
    j: usize,
    memo: &mut [Vec<Option<bool>>],
) -> bool {
    if let Some(v) = memo[i][j] {
        return v;
    }
    let out = if i == pat.len() {
        j == text.len()
    } else if pat[i] == b'*' {
        let is_double = i + 1 < pat.len() && pat[i + 1] == b'*';
        if is_double {
            glob_match_memo(pat, text, i + 2, j, memo)
                || (j < text.len() && glob_match_memo(pat, text, i, j + 1, memo))
        } else {
            glob_match_memo(pat, text, i + 1, j, memo)
                || (j < text.len() && text[j] != b'/' && glob_match_memo(pat, text, i, j + 1, memo))
        }
    } else if j < text.len() && (pat[i] == text[j] || pat[i] == b'?') {
        glob_match_memo(pat, text, i + 1, j + 1, memo)
    } else {
        false
    };
    memo[i][j] = Some(out);
    out
}

#[derive(Debug)]
struct ParsedUnifiedDiff {
    files: Vec<ParsedFilePatch>,
    has_any_hunk: bool,
}

#[derive(Debug)]
struct ParsedFilePatch {
    old_path: Option<String>,
    new_path: Option<String>,
    lines: Vec<String>,
}

impl ParsedFilePatch {
    fn target_path(&self) -> Option<&str> {
        self.new_path.as_deref().or(self.old_path.as_deref())
    }

    fn is_create(&self) -> bool {
        self.old_path.as_deref() == Some("/dev/null")
            && self.new_path.as_deref() != Some("/dev/null")
    }

    fn hunk_lines(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().map(|s| s.as_str())
    }

    fn to_normalized_diff(&self, rel: &str) -> String {
        let mut out = String::new();
        out.push_str(&format!("diff --git a/{rel} b/{rel}\n"));
        let old_hdr = if self.old_path.as_deref() == Some("/dev/null") {
            "/dev/null".to_string()
        } else {
            format!("a/{rel}")
        };
        let new_hdr = if self.new_path.as_deref() == Some("/dev/null") {
            "/dev/null".to_string()
        } else {
            format!("b/{rel}")
        };
        out.push_str(&format!("--- {old_hdr}\n"));
        out.push_str(&format!("+++ {new_hdr}\n"));
        for l in &self.lines {
            out.push_str(l);
            out.push('\n');
        }
        out
    }
}

fn parse_unified_diff(diff: &str) -> std::result::Result<ParsedUnifiedDiff, &'static str> {
    let mut files = Vec::<ParsedFilePatch>::new();
    let mut current: Option<ParsedFilePatch> = None;
    let mut has_any_hunk = false;

    let mut lines = diff.lines().peekable();
    while let Some(line) = lines.next() {
        if line.starts_with("diff --git ") {
            continue;
        }
        if line.starts_with("--- ") {
            let old = parse_header_path(line, "--- ")?;
            let Some(next) = lines.next() else { return Err("invalid_diff_format") };
            if !next.starts_with("+++ ") {
                return Err("invalid_diff_format");
            }
            let new = parse_header_path(next, "+++ ")?;
            let (old, new) = normalize_header_pair(old, new);

            if let Some(prev) = current.take() {
                files.push(prev);
            }
            current = Some(ParsedFilePatch {
                old_path: Some(old),
                new_path: Some(new),
                lines: Vec::new(),
            });
            continue;
        }

        if let Some(ref mut fp) = current {
            if line.starts_with("@@ ") {
                has_any_hunk = true;
                if !is_valid_hunk_header(line) {
                    return Err("hunk_parse_error");
                }
            }
            fp.lines.push(line.to_string());
        }
    }

    if let Some(prev) = current.take() {
        files.push(prev);
    }
    if files.is_empty() {
        return Err("invalid_diff_format");
    }

    Ok(ParsedUnifiedDiff { files, has_any_hunk })
}

fn parse_header_path(line: &str, prefix: &str) -> std::result::Result<String, &'static str> {
    let rest = line.strip_prefix(prefix).ok_or("invalid_diff_format")?;
    let token = rest
        .split_whitespace()
        .next()
        .ok_or("invalid_diff_format")?;
    if token.is_empty() {
        return Err("invalid_diff_format");
    }
    Ok(token.to_string())
}

fn normalize_header_pair(old: String, new: String) -> (String, String) {
    if old == "/dev/null" {
        if let Some(rest) = new.strip_prefix("b/") {
            return (old, rest.to_string());
        }
        return (old, new);
    }
    if new == "/dev/null" {
        if let Some(rest) = old.strip_prefix("a/") {
            return (rest.to_string(), new);
        }
        return (old, new);
    }

    if let (Some(o), Some(n)) = (old.strip_prefix("a/"), new.strip_prefix("b/"))
        && o == n
    {
        return (o.to_string(), o.to_string());
    }
    if let Some(o) = old.strip_prefix("a/")
        && o == new
    {
        return (o.to_string(), new);
    }
    if let Some(n) = new.strip_prefix("b/")
        && n == old
    {
        return (old, n.to_string());
    }
    (old, new)
}

fn is_valid_hunk_header(line: &str) -> bool {
    // Accept: @@ -l,s +l,s @@  (s optional)
    if !line.starts_with("@@ -") {
        return false;
    }
    let Some(end) = line.rfind("@@") else { return false };
    let core = line[3..end].trim(); // strip leading "@@ "
    // "-l,s +l,s"
    let mut parts = core.split_whitespace();
    let Some(old) = parts.next() else { return false };
    let Some(new) = parts.next() else { return false };
    if !old.starts_with('-') || !new.starts_with('+') {
        return false;
    }
    parse_range(&old[1..]).is_some() && parse_range(&new[1..]).is_some()
}

fn parse_range(s: &str) -> Option<(usize, usize)> {
    let mut it = s.split(',');
    let start = it.next()?.parse::<usize>().ok()?;
    let count = it.next().and_then(|v| v.parse::<usize>().ok()).unwrap_or(1);
    Some((start, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_minimal_unified_diff_without_diff_git() {
        let diff = r#"--- src/lib.rs
+++ src/lib.rs
@@ -1,1 +1,2 @@
 fn a() {}
+fn b() {}
"#;
        let parsed = parse_unified_diff(diff).expect("parse");
        assert_eq!(parsed.files.len(), 1);
        assert!(parsed.has_any_hunk);
        assert_eq!(parsed.files[0].old_path.as_deref(), Some("src/lib.rs"));
        assert_eq!(parsed.files[0].new_path.as_deref(), Some("src/lib.rs"));
    }

    #[test]
    fn glob_match_double_star() {
        assert!(glob_match("**/.git/**", "a/.git/config"));
        assert!(glob_match("**/target/**", "target/debug/a"));
        assert!(!glob_match("**/target/**", "src/target.rs"));
    }

    #[test]
    fn normalize_rel_path_rejects_traversal() {
        assert!(normalize_rel_path("../a").is_err());
        assert!(normalize_rel_path("/a").is_err());
        assert_eq!(normalize_rel_path("a/b").unwrap(), "a/b");
        assert!(normalize_rel_path("a/../b").is_err());
        assert_eq!(normalize_rel_path("a//b").unwrap(), "a/b");
    }
}
