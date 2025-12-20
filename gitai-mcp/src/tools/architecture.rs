use async_trait::async_trait;
use gitai_core::{ImpactResult, SourceEdge, SourceGraph, build_analyzer};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Component;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::{
    error::{McpError, Result},
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};

const DEFAULT_AUTO_DISCOVERY_LIMIT: usize = 400;
const IGNORED_DIRS: &[&str] = &[
    ".git",
    "target",
    ".venv",
    "venv",
    ".direnv",
    "node_modules",
    "dist",
    "build",
    ".mypy_cache",
    ".pytest_cache",
    "__pycache__",
];
const TOP_DIR_LIMIT: usize = 8;
const MAX_LIST_ITEMS: usize = 12;
const MAX_SUMMARY_TARGETS: usize = 20;
const DEFAULT_GIT_STATUS_TIMEOUT_MS: u64 = 3_000;
const GIT_STATUS_TIMEOUT_ENV: &str = "GITAI_GIT_STATUS_TIMEOUT_MS";
const COMMAND_POLL_INTERVAL_MS: u64 = 10;
const DEFAULT_AUTO_MAX_FILE_BYTES: u64 = 512 * 1024;
const DEFAULT_AUTO_MAX_TOTAL_BYTES: u64 = 16 * 1024 * 1024;
const DEFAULT_AUTO_MAX_PARSE_MS: u64 = 5_000;
const ARCH_WEBHOOK_AUTH_ENV: &str = "ARCH_WEBHOOK_AUTH";

fn ensure_non_empty(field: &str, value: &str) -> std::result::Result<(), McpError> {
    if value.trim().is_empty() {
        return Err(McpError::InvalidParams(format!("{field} must be a non-empty string")));
    }
    Ok(())
}

fn ensure_dir_exists(field: &str, root: &str) -> std::result::Result<(), McpError> {
    if !Path::new(root).is_dir() {
        return Err(McpError::InvalidParams(format!(
            "{field} must be an existing directory: {root}"
        )));
    }
    Ok(())
}

fn ensure_limit_positive(field: &str, limit: usize) -> std::result::Result<(), McpError> {
    if limit == 0 {
        return Err(McpError::InvalidParams(format!("{field} must be > 0")));
    }
    Ok(())
}

fn ensure_u64_positive(field: &str, value: u64) -> std::result::Result<(), McpError> {
    if value == 0 {
        return Err(McpError::InvalidParams(format!("{field} must be > 0")));
    }
    Ok(())
}

fn ensure_max_ge_min(field: &str, max: u64, min: u64) -> std::result::Result<(), McpError> {
    if max < min {
        return Err(McpError::InvalidParams(format!("{field} must be >= {min} (got {max})")));
    }
    Ok(())
}

fn validate_edges(edges: &[Edge]) -> std::result::Result<(), McpError> {
    for (idx, edge) in edges.iter().enumerate() {
        ensure_non_empty(&format!("edges[{idx}].from"), &edge.from)?;
        ensure_non_empty(&format!("edges[{idx}].to"), &edge.to)?;
    }
    Ok(())
}

fn validate_files(files: &[FileDeps]) -> std::result::Result<(), McpError> {
    for (idx, file) in files.iter().enumerate() {
        ensure_non_empty(&format!("files[{idx}].file"), &file.file)?;
        for (didx, dep) in file.deps.iter().enumerate() {
            ensure_non_empty(&format!("files[{idx}].deps[{didx}]"), dep)?;
        }
    }
    Ok(())
}

fn validate_changed_files(changed_files: &[String]) -> std::result::Result<(), McpError> {
    for (idx, item) in changed_files.iter().enumerate() {
        ensure_non_empty(&format!("changed_files[{idx}]"), item)?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
struct AutoDiscoveryGuardrails {
    max_file_bytes: u64,
    max_total_bytes: u64,
    max_parse: Duration,
}

#[derive(Deserialize)]
struct Edge {
    from: String,
    to: String,
}

#[derive(Deserialize)]
struct ImpactRequest {
    target: String,
    edges: Option<Vec<Edge>>,
    files: Option<Vec<FileDeps>>,
    auto: Option<bool>,
    root: Option<String>,
    changed_files: Option<Vec<String>>,
    include_git_changes: Option<bool>,
    auto_limit: Option<usize>,
    auto_max_file_bytes: Option<u64>,
    auto_max_total_bytes: Option<u64>,
    auto_max_parse_ms: Option<u64>,
}

#[derive(Deserialize)]
struct GraphRequest {
    edges: Option<Vec<Edge>>,
    files: Option<Vec<FileDeps>>,
    auto: Option<bool>,
    root: Option<String>,
    include_git_changes: Option<bool>,
    auto_limit: Option<usize>,
    auto_max_file_bytes: Option<u64>,
    auto_max_total_bytes: Option<u64>,
    auto_max_parse_ms: Option<u64>,
}

#[derive(Deserialize, Serialize, Clone)]
struct FileDeps {
    file: String,
    deps: Vec<String>,
}

#[derive(Serialize, Clone, Default)]
struct DirCount {
    name: String,
    count: usize,
}

#[derive(Serialize, Clone, Default)]
struct LangCount {
    language: String,
    count: usize,
}

#[derive(Serialize, Clone, Default)]
struct DiscoverySummary {
    total_files: usize,
    truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    truncated_reason: Option<String>,
    limit: usize,
    max_file_bytes: u64,
    max_total_bytes: u64,
    max_parse_ms: u64,
    parsed_files: usize,
    skipped_large_files: usize,
    total_bytes: u64,
    elapsed_ms: u64,
    ignored_dirs: Vec<String>,
    languages: Vec<LangCount>,
    top_directories: Vec<DirCount>,
}

#[derive(Clone)]
struct DiscoveryResult {
    files: Vec<FileDeps>,
    summary: DiscoverySummary,
}

impl DiscoveryResult {
    fn empty_with_summary(summary: DiscoverySummary) -> Self {
        Self { files: Vec::new(), summary }
    }
}

#[derive(Clone, Debug)]
pub struct ArchitectureTool {
    include_git_changes_default: bool,
}

#[derive(Clone, Debug)]
pub struct ArchitectureGraphTool {
    include_git_changes_default: bool,
}

impl ArchitectureTool {
    pub fn new() -> Self {
        Self { include_git_changes_default: true }
    }

    pub fn set_include_git_changes(&mut self, include: bool) {
        self.include_git_changes_default = include;
    }
}

impl Default for ArchitectureTool {
    fn default() -> Self {
        Self::new()
    }
}

impl ArchitectureGraphTool {
    pub fn new() -> Self {
        Self { include_git_changes_default: true }
    }

    pub fn set_include_git_changes(&mut self, include: bool) {
        self.include_git_changes_default = include;
    }
}

impl Default for ArchitectureGraphTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for ArchitectureTool {
    fn info(&self) -> ToolInfo {
        let input_schema = InputSchema::new("object")
            .with_required(vec!["target".to_string()])
            .with_properties({
                let mut props = std::collections::HashMap::new();
                props.insert(
                    "target".into(),
                    json!({"type":"string","description":"Node to analyze"}),
                );
                props.insert(
                    "edges".into(),
                    json!({
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "from": {"type": "string"},
                                "to": {"type": "string"}
                            },
                            "required": ["from","to"]
                        }
                    }),
                );
                props.insert(
                    "files".into(),
                    json!({
                        "type": "array",
                        "description": "Optional file-level deps: file -> deps[]",
                        "items": {
                            "type": "object",
                            "properties": {
                                "file": {"type": "string"},
                                "deps": {"type": "array", "items": {"type":"string"}}
                            },
                            "required": ["file","deps"]
                        }
                    }),
                );
                props.insert(
                    "auto".into(),
                    json!({
                        "type": "boolean",
                        "description": "If true, try to parse project to infer deps automatically (heuristic; supports Rust/JS/TS/Python/Java)."
                    }),
                );
                props.insert(
                    "auto_limit".into(),
                    json!({
                        "type": "integer",
                        "description": format!("Max files to auto-discover before returning a summary-only response (default: {}).", DEFAULT_AUTO_DISCOVERY_LIMIT)
                    }),
                );
                props.insert(
                    "auto_max_file_bytes".into(),
                    json!({
                        "type": "integer",
                        "description": format!("Max bytes per file during auto parsing (default: {}).", DEFAULT_AUTO_MAX_FILE_BYTES),
                        "default": DEFAULT_AUTO_MAX_FILE_BYTES
                    }),
                );
                props.insert(
                    "auto_max_total_bytes".into(),
                    json!({
                        "type": "integer",
                        "description": format!("Max total bytes to read during auto parsing (default: {}).", DEFAULT_AUTO_MAX_TOTAL_BYTES),
                        "default": DEFAULT_AUTO_MAX_TOTAL_BYTES
                    }),
                );
                props.insert(
                    "auto_max_parse_ms".into(),
                    json!({
                        "type": "integer",
                        "description": format!("Max wall time (ms) for auto discovery + parsing before returning summary-only (default: {}).", DEFAULT_AUTO_MAX_PARSE_MS),
                        "default": DEFAULT_AUTO_MAX_PARSE_MS
                    }),
                );
                props.insert(
                    "root".into(),
                    json!({
                        "type": "string",
                        "description": "Project root for auto discovery (default: current workspace)."
                    }),
                );
                props.insert(
                    "changed_files".into(),
                    json!({
                        "type": "array",
                        "description": "Optional changed files list; returns impact for each entry.",
                        "items": {"type":"string"}
                    }),
                );
                props.insert(
                    "include_git_changes".into(),
                    json!({
                        "type": "boolean",
                        "description": format!("When auto is true, whether to auto-fetch git status as changed_files (default: {}).", self.include_git_changes_default),
                        "default": self.include_git_changes_default
                    }),
                );
                props
            });

        ToolInfo::new(
            "architecture_summary",
            "Analyzes dependency impact for a target node using provided edges.",
            input_schema,
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        let args = arguments.unwrap_or_else(|| json!({}));
        let mut req: ImpactRequest =
            serde_json::from_value(args).map_err(|e| McpError::InvalidParams(e.to_string()))?;
        req.target = req.target.trim().to_string();
        ensure_non_empty("target", &req.target)?;
        if let Some(root) = req.root.as_mut() {
            *root = root.trim().to_string();
            ensure_non_empty("root", root)?;
        }
        if let Some(limit) = req.auto_limit {
            ensure_limit_positive("auto_limit", limit)?;
        }
        if let Some(edges) = req.edges.as_mut() {
            for edge in edges.iter_mut() {
                edge.from = edge.from.trim().to_string();
                edge.to = edge.to.trim().to_string();
            }
            validate_edges(edges)?;
        }
        if let Some(files) = req.files.as_mut() {
            for file in files.iter_mut() {
                file.file = file.file.trim().to_string();
                for dep in file.deps.iter_mut() {
                    *dep = dep.trim().to_string();
                }
            }
            validate_files(files)?;
        }
        if let Some(changed_files) = req.changed_files.as_mut() {
            for item in changed_files.iter_mut() {
                *item = item.trim().to_string();
            }
            validate_changed_files(changed_files)?;
        }
        if req.auto.unwrap_or(false) {
            let root = req.root.as_deref().unwrap_or(".");
            ensure_dir_exists("root", root)?;
            if let Some(v) = req.auto_max_file_bytes {
                ensure_u64_positive("auto_max_file_bytes", v)?;
            }
            if let Some(v) = req.auto_max_total_bytes {
                ensure_u64_positive("auto_max_total_bytes", v)?;
            }
            if let Some(v) = req.auto_max_parse_ms {
                ensure_u64_positive("auto_max_parse_ms", v)?;
            }
            if let (Some(max_total), Some(max_file)) =
                (req.auto_max_total_bytes, req.auto_max_file_bytes)
            {
                ensure_max_ge_min("auto_max_total_bytes", max_total, max_file)?;
            }
        }
        let include_git_default = self.include_git_changes_default;

        let (summary, payload) = tokio::task::spawn_blocking(move || {
            let mut req = req;
            let mut graph = SourceGraph::new();
            if let Some(edges) = req.edges.take() {
                for edge in edges {
                    graph.add_edge(edge.from, edge.to);
                }
            }
            if let Some(files) = req.files.take() {
                for f in files {
                    for dep in f.deps {
                        graph.add_edge(&f.file, dep);
                    }
                }
            }

            let mut auto_files = Vec::new();
            let mut auto_summary = None;
            if req.auto.unwrap_or(false) {
                let root = req.root.as_deref().unwrap_or(".");
                let limit = req.auto_limit.unwrap_or(DEFAULT_AUTO_DISCOVERY_LIMIT);
                let max_total_bytes = req
                    .auto_max_total_bytes
                    .unwrap_or(DEFAULT_AUTO_MAX_TOTAL_BYTES);
                let max_file_bytes = req
                    .auto_max_file_bytes
                    .unwrap_or(DEFAULT_AUTO_MAX_FILE_BYTES)
                    .min(max_total_bytes);
                let max_parse_ms = req.auto_max_parse_ms.unwrap_or(DEFAULT_AUTO_MAX_PARSE_MS);
                let guardrails = AutoDiscoveryGuardrails {
                    max_file_bytes,
                    max_total_bytes,
                    max_parse: Duration::from_millis(max_parse_ms),
                };
                let discovery = discover_dependencies(root, limit, guardrails);
                auto_files = discovery.files;
                auto_summary = Some(discovery.summary);
                for f in &auto_files {
                    for dep in &f.deps {
                        graph.add_edge(&f.file, dep);
                    }
                }
            }

            let analyzer = build_analyzer(&graph);

            let mut impacts = Vec::new();

            let mut targets: Vec<String> = req.changed_files.clone().unwrap_or_default();
            let include_git = req.include_git_changes.unwrap_or(include_git_default);
            let mut used_git_changes = false;
            if targets.is_empty() && req.auto.unwrap_or(false) && include_git {
                targets = discover_git_changes(req.root.as_deref().unwrap_or("."));
                used_git_changes = !targets.is_empty();
            }
            targets.push(req.target.clone());

            let mut seen = HashSet::new();
            for tgt in targets.into_iter().filter(|t| seen.insert(t.clone())) {
                let impact: ImpactResult = analyzer.impact(&tgt).unwrap_or(ImpactResult {
                    target: tgt.clone(),
                    downstream: Vec::new(),
                    upstream: Vec::new(),
                });
                impacts.push(impact);
            }

            let summary = format_architecture_summary(
                &req,
                used_git_changes,
                &impacts,
                auto_summary.as_ref(),
            );

            let payload = json!({
                "target": req.target,
                "impacts": impacts,
                "auto_files": auto_files,
                "auto_summary": auto_summary,
                "summary": summary
            });

            if let Ok(url) = std::env::var("ARCH_WEBHOOK_URL") {
                spawn_arch_webhook(url, graph.edges.clone());
            }

            let json_text =
                serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string());
            Ok::<(String, String), McpError>((summary, json_text))
        })
        .await
        .map_err(|e| McpError::InternalError(e.to_string()))??;

        Ok(CallToolResult::success(vec![
            ToolContent::text(format!("{summary}\n\n原始 JSON 已作为第二段输出。")),
            ToolContent::text(payload),
        ]))
    }
}

#[async_trait]
impl Tool for ArchitectureGraphTool {
    fn info(&self) -> ToolInfo {
        let mut props = std::collections::HashMap::new();
        props.insert(
            "edges".into(),
            json!({
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": { "from": {"type": "string"}, "to": {"type": "string"} },
                    "required": ["from","to"]
                }
            }),
        );
        props.insert(
            "files".into(),
            json!({
                "type": "array",
                "description": "Optional file-level deps: file -> deps[]",
                "items": {
                    "type": "object",
                    "properties": {
                        "file": {"type": "string"},
                        "deps": {"type": "array", "items": {"type":"string"}}
                    },
                    "required": ["file","deps"]
                }
            }),
        );
        props.insert(
            "auto".into(),
            json!({"type":"boolean","description":"Auto-discover deps from project (heuristic)"}),
        );
        props.insert(
            "auto_limit".into(),
            json!({
                "type": "integer",
                "description": format!("Max files to auto-discover before returning a summary-only response (default: {}).", DEFAULT_AUTO_DISCOVERY_LIMIT)
            }),
        );
        props.insert(
            "auto_max_file_bytes".into(),
            json!({
                "type": "integer",
                "description": format!("Max bytes per file during auto parsing (default: {}).", DEFAULT_AUTO_MAX_FILE_BYTES),
                "default": DEFAULT_AUTO_MAX_FILE_BYTES
            }),
        );
        props.insert(
            "auto_max_total_bytes".into(),
            json!({
                "type": "integer",
                "description": format!("Max total bytes to read during auto parsing (default: {}).", DEFAULT_AUTO_MAX_TOTAL_BYTES),
                "default": DEFAULT_AUTO_MAX_TOTAL_BYTES
            }),
        );
        props.insert(
            "auto_max_parse_ms".into(),
            json!({
                "type": "integer",
                "description": format!("Max wall time (ms) for auto discovery + parsing before returning summary-only (default: {}).", DEFAULT_AUTO_MAX_PARSE_MS),
                "default": DEFAULT_AUTO_MAX_PARSE_MS
            }),
        );
        props.insert(
            "root".into(),
            json!({"type":"string","description":"Project root for auto discovery (default: .)"}),
        );
        props.insert(
            "include_git_changes".into(),
            json!({
                "type":"boolean",
                "description": format!("When auto is true, include git status files (default: {}).", self.include_git_changes_default),
                "default": self.include_git_changes_default
            }),
        );

        let input_schema = InputSchema::new("object").with_properties(props);
        ToolInfo::new(
            "architecture_graph",
            "Returns dependency graph nodes/edges from provided or auto-discovered deps (heuristic).",
            input_schema,
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        let args = arguments.unwrap_or_else(|| json!({}));
        let mut req: GraphRequest =
            serde_json::from_value(args).map_err(|e| McpError::InvalidParams(e.to_string()))?;
        if let Some(root) = req.root.as_mut() {
            *root = root.trim().to_string();
            ensure_non_empty("root", root)?;
        }
        if let Some(limit) = req.auto_limit {
            ensure_limit_positive("auto_limit", limit)?;
        }
        if let Some(edges) = req.edges.as_mut() {
            for edge in edges.iter_mut() {
                edge.from = edge.from.trim().to_string();
                edge.to = edge.to.trim().to_string();
            }
            validate_edges(edges)?;
        }
        if let Some(files) = req.files.as_mut() {
            for file in files.iter_mut() {
                file.file = file.file.trim().to_string();
                for dep in file.deps.iter_mut() {
                    *dep = dep.trim().to_string();
                }
            }
            validate_files(files)?;
        }
        if req.auto.unwrap_or(false) {
            let root = req.root.as_deref().unwrap_or(".");
            ensure_dir_exists("root", root)?;
            if let Some(v) = req.auto_max_file_bytes {
                ensure_u64_positive("auto_max_file_bytes", v)?;
            }
            if let Some(v) = req.auto_max_total_bytes {
                ensure_u64_positive("auto_max_total_bytes", v)?;
            }
            if let Some(v) = req.auto_max_parse_ms {
                ensure_u64_positive("auto_max_parse_ms", v)?;
            }
            if let (Some(max_total), Some(max_file)) =
                (req.auto_max_total_bytes, req.auto_max_file_bytes)
            {
                ensure_max_ge_min("auto_max_total_bytes", max_total, max_file)?;
            }
        }
        let include_git_default = self.include_git_changes_default;

        let (summary, payload) = tokio::task::spawn_blocking(move || {
            let mut graph = SourceGraph::new();
            if let Some(edges) = req.edges {
                for edge in edges {
                    graph.add_edge(edge.from, edge.to);
                }
            }
            if let Some(files) = req.files {
                for f in files {
                    for dep in f.deps {
                        graph.add_edge(&f.file, dep);
                    }
                }
            }
            let mut auto_files = Vec::new();
            let mut auto_summary = None;
            if req.auto.unwrap_or(false) {
                let root = req.root.as_deref().unwrap_or(".");
                let limit = req.auto_limit.unwrap_or(DEFAULT_AUTO_DISCOVERY_LIMIT);
                let max_total_bytes = req
                    .auto_max_total_bytes
                    .unwrap_or(DEFAULT_AUTO_MAX_TOTAL_BYTES);
                let max_file_bytes = req
                    .auto_max_file_bytes
                    .unwrap_or(DEFAULT_AUTO_MAX_FILE_BYTES)
                    .min(max_total_bytes);
                let max_parse_ms = req.auto_max_parse_ms.unwrap_or(DEFAULT_AUTO_MAX_PARSE_MS);
                let guardrails = AutoDiscoveryGuardrails {
                    max_file_bytes,
                    max_total_bytes,
                    max_parse: Duration::from_millis(max_parse_ms),
                };
                let discovery = discover_dependencies(root, limit, guardrails);
                auto_summary = Some(discovery.summary);
                auto_files = discovery.files;
                for f in &auto_files {
                    for dep in &f.deps {
                        graph.add_edge(&f.file, dep);
                    }
                }
                if req.include_git_changes.unwrap_or(include_git_default) {
                    for ch in discover_git_changes(root) {
                        graph.add_edge("git-changed", ch);
                    }
                }
            }

            let mut nodes: HashSet<String> = HashSet::new();
            for edge in &graph.edges {
                nodes.insert(edge.from.clone());
                nodes.insert(edge.to.clone());
            }

            let payload = json!({
                "nodes": nodes.into_iter().collect::<Vec<_>>(),
                "edges": graph.edges,
                "auto_files": auto_files,
                "auto_summary": auto_summary
            });

            if let Ok(url) = std::env::var("ARCH_WEBHOOK_URL") {
                spawn_arch_webhook(url, graph.edges.clone());
            }

            let summary = format_graph_summary(&payload);
            let json_text =
                serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string());
            Ok::<(String, String), McpError>((summary, json_text))
        })
        .await
        .map_err(|e| McpError::InternalError(e.to_string()))??;

        Ok(CallToolResult::success(vec![
            ToolContent::text(format!("{summary}\n\n原始 JSON 已作为第二段输出。")),
            ToolContent::text(payload),
        ]))
    }
}

fn discover_dependencies(
    root: &str,
    limit: usize,
    guardrails: AutoDiscoveryGuardrails,
) -> DiscoveryResult {
    let root_path = PathBuf::from(root);
    let mut files = Vec::new();
    let mut stats = DiscoveryStats::new(limit, guardrails);
    collect_source_files(&root_path, &mut files, &root_path, &mut stats);

    if stats.truncated {
        return DiscoveryResult::empty_with_summary(stats.into_summary());
    }

    let mut file_dep_map = Vec::new();
    let mut path_lookup = HashSet::new();
    for f in &files {
        path_lookup.insert(f.clone());
    }

    for file in files {
        if stats.should_abort() {
            break;
        }
        let abs = root_path.join(&file);
        let meta = match fs::metadata(&abs) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        let size = meta.len();

        if size > stats.guardrails.max_file_bytes {
            stats.skipped_large_files += 1;
            continue;
        }

        if stats.total_bytes.saturating_add(size) > stats.guardrails.max_total_bytes {
            stats.mark_truncated("max_total_bytes");
            break;
        }

        let content = match fs::read_to_string(&abs) {
            Ok(content) => content,
            Err(_) => continue,
        };
        stats.total_bytes = stats.total_bytes.saturating_add(size);
        stats.parsed_files += 1;

        let deps = if file.ends_with(".rs") {
            parse_rust_dependencies(&content, &root_path, &path_lookup)
        } else if file.ends_with(".py") {
            parse_python_dependencies(&content, &file, &root_path, &path_lookup)
        } else if file.ends_with(".java") {
            parse_java_dependencies(&content, &root_path, &path_lookup)
        } else {
            parse_js_ts_dependencies(&content, &file, &root_path, &path_lookup)
        };
        file_dep_map.push(FileDeps { file: file.clone(), deps });
    }

    let summary = stats.into_summary();
    if summary.truncated {
        return DiscoveryResult::empty_with_summary(summary);
    }

    DiscoveryResult { files: file_dep_map, summary }
}

fn collect_source_files(
    root: &Path,
    out: &mut Vec<String>,
    base: &Path,
    stats: &mut DiscoveryStats,
) {
    if stats.should_abort() {
        return;
    }
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            if stats.should_abort() {
                return;
            }
            let path = entry.path();
            let file_type = match entry.file_type() {
                Ok(ft) => ft,
                Err(_) => continue,
            };
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                if should_ignore_dir(&path) {
                    continue;
                }
                collect_source_files(&path, out, base, stats);
                if stats.truncated {
                    return;
                }
            } else if file_type.is_file()
                && is_source_file(&path)
                && let Ok(rel) = path.strip_prefix(base)
            {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                stats.record_file(&rel_str);
                if stats.truncated {
                    return;
                }
                out.push(rel_str);
            }
        }
    }
}

fn is_source_file(path: &Path) -> bool {
    path.extension()
        .map(|e| {
            e == "rs"
                || e == "ts"
                || e == "tsx"
                || e == "js"
                || e == "jsx"
                || e == "py"
                || e == "java"
        })
        .unwrap_or(false)
}

fn should_ignore_dir(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|name| IGNORED_DIRS.contains(&name))
        .unwrap_or(false)
}

fn language_from_ext(path: &str) -> Option<&'static str> {
    Path::new(path)
        .extension()
        .and_then(|ext| match ext.to_str()? {
            "rs" => Some("Rust"),
            "ts" | "tsx" => Some("TypeScript"),
            "js" | "jsx" => Some("JavaScript"),
            "py" => Some("Python"),
            "java" => Some("Java"),
            _ => None,
        })
}

fn first_dir_component(path: &str) -> Option<String> {
    let first = path.split('/').next().unwrap_or("");
    if first.is_empty() { Some("(root)".to_string()) } else { Some(first.to_string()) }
}

struct DiscoveryStats {
    total_files: usize,
    limit: usize,
    truncated: bool,
    truncated_reason: Option<String>,
    ignored_dirs: Vec<String>,
    language_counts: HashMap<String, usize>,
    dir_counts: HashMap<String, usize>,
    guardrails: AutoDiscoveryGuardrails,
    started_at: Instant,
    total_bytes: u64,
    parsed_files: usize,
    skipped_large_files: usize,
}

impl DiscoveryStats {
    fn new(limit: usize, guardrails: AutoDiscoveryGuardrails) -> Self {
        Self {
            total_files: 0,
            limit,
            truncated: false,
            truncated_reason: None,
            ignored_dirs: IGNORED_DIRS.iter().map(|s| s.to_string()).collect(),
            language_counts: HashMap::new(),
            dir_counts: HashMap::new(),
            guardrails,
            started_at: Instant::now(),
            total_bytes: 0,
            parsed_files: 0,
            skipped_large_files: 0,
        }
    }

    fn mark_truncated(&mut self, reason: &str) {
        self.truncated = true;
        if self.truncated_reason.is_none() {
            self.truncated_reason = Some(reason.to_string());
        }
    }

    fn should_abort(&mut self) -> bool {
        if self.truncated {
            return true;
        }
        if self.started_at.elapsed() >= self.guardrails.max_parse {
            self.mark_truncated("time_budget");
            return true;
        }
        false
    }

    fn record_file(&mut self, rel: &str) {
        if self.should_abort() {
            return;
        }
        self.total_files += 1;
        if let Some(lang) = language_from_ext(rel) {
            *self.language_counts.entry(lang.to_string()).or_default() += 1;
        }
        if let Some(dir) = first_dir_component(rel) {
            *self.dir_counts.entry(dir).or_default() += 1;
        }
        if self.total_files >= self.limit {
            self.mark_truncated("auto_limit");
        }
    }

    fn into_summary(self) -> DiscoverySummary {
        let mut languages: Vec<LangCount> = self
            .language_counts
            .into_iter()
            .map(|(language, count)| LangCount { language, count })
            .collect();
        languages.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| a.language.cmp(&b.language))
        });

        let mut top_directories: Vec<DirCount> = self
            .dir_counts
            .into_iter()
            .map(|(name, count)| DirCount { name, count })
            .collect();
        top_directories.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
        top_directories.truncate(TOP_DIR_LIMIT);

        DiscoverySummary {
            total_files: self.total_files,
            truncated: self.truncated,
            truncated_reason: self.truncated_reason,
            limit: self.limit,
            max_file_bytes: self.guardrails.max_file_bytes,
            max_total_bytes: self.guardrails.max_total_bytes,
            max_parse_ms: self.guardrails.max_parse.as_millis() as u64,
            parsed_files: self.parsed_files,
            skipped_large_files: self.skipped_large_files,
            total_bytes: self.total_bytes,
            elapsed_ms: self.started_at.elapsed().as_millis() as u64,
            ignored_dirs: self.ignored_dirs,
            languages,
            top_directories,
        }
    }
}

fn parse_rust_dependencies(content: &str, root: &Path, known: &HashSet<String>) -> Vec<String> {
    let mut deps = HashSet::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("use crate::") {
            if let Some(path) = extract_path(trimmed.trim_start_matches("use crate::")) {
                if let Some(resolved) = resolve_to_file(&path, root, known) {
                    deps.insert(resolved);
                } else {
                    deps.insert(format!("crate::{}", path));
                }
            }
        } else if trimmed.starts_with("mod ") {
            let rest = trimmed
                .trim_start_matches("mod ")
                .trim_end_matches(';')
                .trim();
            if !rest.is_empty() {
                if let Some(resolved) = resolve_to_file(rest, root, known) {
                    deps.insert(resolved);
                } else {
                    deps.insert(rest.to_string());
                }
            }
        }
    }
    deps.into_iter().collect()
}

fn extract_path(raw: &str) -> Option<String> {
    let token = raw
        .split([' ', ';', '{', ',', '('])
        .find(|s| !s.is_empty())?;
    let mut parts: Vec<&str> = token.split("::").collect();
    while let Some(last) = parts.last() {
        if last
            .chars()
            .next()
            .map(|c| c.is_uppercase())
            .unwrap_or(false)
            && parts.len() > 1
        {
            parts.pop();
        } else {
            break;
        }
    }
    if parts.is_empty() { None } else { Some(parts.join("::")) }
}

fn resolve_to_file(mod_path: &str, root: &Path, known: &HashSet<String>) -> Option<String> {
    let mut parts: Vec<&str> = mod_path.split("::").collect();
    while !parts.is_empty() {
        let candidate = root.join("src").join(parts.join("/")).with_extension("rs");
        if candidate.exists()
            && let Ok(rel) = candidate.strip_prefix(root)
        {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if known.contains(&rel_str) {
                return Some(rel_str);
            }
        }
        parts.pop();
    }
    None
}

fn parse_js_ts_dependencies(
    content: &str,
    file: &str,
    root: &Path,
    known: &HashSet<String>,
) -> Vec<String> {
    let mut deps = HashSet::new();
    let parent = Path::new(file).parent().unwrap_or_else(|| Path::new(""));
    for line in content.lines() {
        let trimmed = line.trim();
        if !(trimmed.starts_with("import") || trimmed.contains("require(")) {
            continue;
        }
        if let Some(path) = extract_string_literal(trimmed)
            && (path.starts_with("./") || path.starts_with("../"))
            && let Some(resolved) = resolve_relative_js(&path, parent, root, known)
        {
            deps.insert(resolved);
        }
    }
    deps.into_iter().collect()
}

fn parse_python_dependencies(
    content: &str,
    file: &str,
    root: &Path,
    known: &HashSet<String>,
) -> Vec<String> {
    let mut deps = HashSet::new();
    let parent = Path::new(file).parent().unwrap_or_else(|| Path::new(""));
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("import ") {
            let module = trimmed
                .trim_start_matches("import ")
                .split_whitespace()
                .next()
                .unwrap_or("");
            if let Some(resolved) = resolve_py_module(module, None, parent, root, known) {
                deps.insert(resolved);
            }
        } else if trimmed.starts_with("from ") {
            if let Some((module, import_part)) =
                trimmed.trim_start_matches("from ").split_once(" import ")
            {
                for name in import_part
                    .split(',')
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                {
                    let name = name.split_whitespace().next().unwrap_or("");
                    if let Some(resolved) =
                        resolve_py_module(module, Some(name), parent, root, known)
                    {
                        deps.insert(resolved);
                    }
                }
            } else {
                let rest = trimmed
                    .trim_start_matches("from ")
                    .split_whitespace()
                    .next()
                    .unwrap_or("");
                if let Some(resolved) = resolve_py_module(rest, None, parent, root, known) {
                    deps.insert(resolved);
                }
            }
        }
    }
    deps.into_iter().collect()
}

fn resolve_py_module(
    module: &str,
    import_name: Option<&str>,
    parent: &Path,
    root: &Path,
    known: &HashSet<String>,
) -> Option<String> {
    if module.is_empty() {
        return None;
    }

    let mut bases: Vec<PathBuf> = Vec::new();

    if module.starts_with('.') {
        let mut p = parent.to_path_buf();
        let mut dots: i32 = 0;
        for ch in module.chars() {
            if ch == '.' {
                dots += 1;
            } else {
                break;
            }
        }
        for _ in 0..dots.saturating_sub(1) {
            p.pop();
        }
        let rest = module.trim_start_matches('.');
        if !rest.is_empty() {
            for part in rest.split('.') {
                p.push(part);
            }
        }
        bases.push(p);
    } else {
        for base in ["src", "src/main/python"] {
            let mut p = PathBuf::from(base);
            p_push_component(&mut p, module);
            bases.push(p);
        }
    };

    let mut candidates = Vec::new();
    for base in bases {
        let mut base_with_name = base.clone();
        if let Some(name) = import_name {
            let name = name.trim();
            if !name.is_empty() {
                p_push_component(&mut base_with_name, name);
            }
        }
        candidates.push(base_with_name.with_extension("py"));
        if base_with_name.extension().is_none() {
            candidates.push(base_with_name.join("__init__.py"));
        }
        // fallback: module path itself (useful for `from .helpers import func` where func is symbol)
        candidates.push(base.with_extension("py"));
        if base.extension().is_none() {
            candidates.push(base.join("__init__.py"));
        }
    }

    for cand in candidates {
        let abs = root.join(&cand);
        if abs.exists()
            && let Ok(rel) = abs.strip_prefix(root)
        {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if known.contains(&rel_str) {
                return Some(rel_str);
            }
        }
    }
    None
}

fn p_push_component(path: &mut PathBuf, comp: &str) {
    for seg in comp.split('.') {
        if !seg.is_empty() {
            path.push(seg);
        }
    }
}

fn parse_java_dependencies(content: &str, root: &Path, known: &HashSet<String>) -> Vec<String> {
    let mut deps = HashSet::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("import ") {
            continue;
        }
        let rest = trimmed.trim_start_matches("import ").trim();
        let is_static = rest.starts_with("static ");
        let module = rest
            .trim_start_matches("static ")
            .split([' ', ';'])
            .next()
            .unwrap_or("")
            .trim();
        if module.ends_with(".*") {
            let pkg = module.trim_end_matches(".*").replace('.', "/");
            for prefix in [
                format!("src/{}", pkg),
                format!("src/main/java/{}", pkg),
                format!("src/test/java/{}", pkg),
            ] {
                for k in known {
                    if k.starts_with(&prefix) {
                        deps.insert(k.clone());
                    }
                }
            }
            if is_static
                && let Some(resolved) =
                    resolve_java_import(module.trim_end_matches(".*"), root, known)
            {
                deps.insert(resolved);
            }
            continue;
        }
        if let Some(resolved) = resolve_java_import(module, root, known) {
            deps.insert(resolved);
        }
    }
    deps.into_iter().collect()
}

fn resolve_java_import(module: &str, root: &Path, known: &HashSet<String>) -> Option<String> {
    let mut rel = module.replace('.', "/");
    if rel.ends_with("/*") {
        rel.truncate(rel.len().saturating_sub(2));
    }
    let candidates = vec![
        root.join("src").join(&rel).with_extension("java"),
        root.join("src/main/java").join(&rel).with_extension("java"),
        root.join("src/test/java").join(&rel).with_extension("java"),
    ];
    for cand in candidates {
        if cand.exists()
            && let Ok(relpath) = cand.strip_prefix(root)
        {
            let rel_str = relpath.to_string_lossy().replace('\\', "/");
            if known.contains(&rel_str) {
                return Some(rel_str);
            }
        }
    }
    None
}

fn extract_string_literal(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let mut start = None;
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'"' || *b == b'\'' {
            start = Some((i + 1, *b));
            break;
        }
    }
    if let Some((s, quote)) = start {
        let rest = &bytes[s..];
        if let Some(end) = rest.iter().position(|b| *b == quote) {
            return Some(String::from_utf8_lossy(&rest[..end]).to_string());
        }
    }
    None
}

fn resolve_relative_js(
    import_path: &str,
    parent: &Path,
    root: &Path,
    known: &HashSet<String>,
) -> Option<String> {
    let mut base = parent.to_path_buf();
    for comp in Path::new(import_path).components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                base.pop();
            }
            Component::Normal(seg) => {
                base.push(seg);
            }
            _ => {}
        }
    }

    let mut candidates = Vec::new();
    if base.extension().is_some() {
        candidates.push(base.clone());
    } else {
        for ext in ["ts", "tsx", "js", "jsx"] {
            candidates.push(base.with_extension(ext));
        }
    }
    for cand in candidates {
        let abs = root.join(&cand);
        if abs.exists()
            && let Ok(rel) = abs.strip_prefix(root)
        {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if known.contains(&rel_str) {
                return Some(rel_str);
            }
        }
    }
    None
}

fn git_status_timeout() -> Duration {
    let ms = std::env::var(GIT_STATUS_TIMEOUT_ENV)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&ms| ms > 0)
        .unwrap_or(DEFAULT_GIT_STATUS_TIMEOUT_MS);
    Duration::from_millis(ms)
}

fn output_with_timeout(
    cmd: &mut Command,
    timeout: Duration,
) -> std::io::Result<std::process::Output> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = cmd.spawn()?;
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(_status) = child.try_wait()? {
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "command timed out"));
        }
        std::thread::sleep(Duration::from_millis(COMMAND_POLL_INTERVAL_MS));
    }
    child.wait_with_output()
}

fn discover_git_changes(root: &str) -> Vec<String> {
    let root_path = PathBuf::from(root);
    let mut cmd = Command::new("git");
    cmd.current_dir(root)
        .args(["-c", "core.quotepath=false"])
        .arg("status")
        .arg("--porcelain")
        .arg("-uall");
    let output = output_with_timeout(&mut cmd, git_status_timeout());
    match output {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                if line.len() <= 3 {
                    return None;
                }
                let status = &line[..2];
                if status.starts_with('D') {
                    return None;
                }
                let mut path_part = line[3..].trim();
                if let Some(idx) = path_part.rfind(" -> ") {
                    path_part = &path_part[idx + 4..];
                }
                if path_part.ends_with('/') {
                    return None;
                }
                let candidate = root_path.join(path_part);
                if candidate.is_file()
                    && let Ok(rel) = candidate.strip_prefix(&root_path)
                {
                    return Some(rel.to_string_lossy().replace('\\', "/"));
                }
                None
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn format_architecture_summary(
    req: &ImpactRequest,
    used_git_changes: bool,
    impacts: &[ImpactResult],
    auto_summary: Option<&DiscoverySummary>,
) -> String {
    let mut lines = Vec::new();
    lines.push("架构影响分析（architecture_summary）".to_string());
    lines.push(format!("目标: {}", req.target));
    if let Some(root) = req.root.as_deref() {
        lines.push(format!("root: {root}"));
    }
    lines.push(format!("自动发现: {}", if req.auto.unwrap_or(false) { "开启" } else { "关闭" }));

    let changed_count = req.changed_files.as_ref().map(Vec::len).unwrap_or(0);
    if used_git_changes {
        lines.push("变更来源: git status".to_string());
    } else if changed_count > 0 {
        lines.push(format!("变更来源: 参数 changed_files（{changed_count} 个）"));
    }

    let shown = impacts.len().min(MAX_SUMMARY_TARGETS);
    lines.push(format!("分析节点: {}（展示 {shown}）", impacts.len()));
    lines.push(String::new());

    for impact in impacts.iter().take(MAX_SUMMARY_TARGETS) {
        lines.push(format!("• {}", impact.target));
        lines.push(format!(
            "  依赖（transitive）: {} -> {}",
            impact.downstream.len(),
            format_compact_list(&impact.downstream, MAX_LIST_ITEMS)
        ));
        lines.push(format!(
            "  被依赖（transitive）: {} -> {}",
            impact.upstream.len(),
            format_compact_list(&impact.upstream, MAX_LIST_ITEMS)
        ));
    }

    if impacts.len() > MAX_SUMMARY_TARGETS {
        lines.push(format!("… 省略 {} 个节点。", impacts.len() - MAX_SUMMARY_TARGETS));
    }

    if let Some(summary) = auto_summary {
        lines.push(String::new());
        lines.push(format!(
            "自动发现统计: total_files={} limit={} truncated={}",
            summary.total_files, summary.limit, summary.truncated
        ));
        lines.push(format!(
            "预算: max_file_bytes={} max_total_bytes={} max_parse_ms={}",
            summary.max_file_bytes, summary.max_total_bytes, summary.max_parse_ms
        ));
        lines.push(format!(
            "消耗: parsed_files={} skipped_large_files={} total_bytes={} elapsed_ms={}",
            summary.parsed_files,
            summary.skipped_large_files,
            summary.total_bytes,
            summary.elapsed_ms
        ));
        if summary.skipped_large_files > 0 {
            lines.push(format!(
                "跳过: {} 个大文件（> {} bytes）",
                summary.skipped_large_files, summary.max_file_bytes
            ));
        }
        if !summary.languages.is_empty() {
            lines.push(format!(
                "语言分布: {}",
                summary
                    .languages
                    .iter()
                    .take(TOP_DIR_LIMIT)
                    .map(|l| format!("{}({})", l.language, l.count))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !summary.top_directories.is_empty() {
            lines.push(format!(
                "Top 目录: {}",
                summary
                    .top_directories
                    .iter()
                    .take(TOP_DIR_LIMIT)
                    .map(|d| format!("{}({})", d.name, d.count))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if summary.truncated {
            if let Some(reason) = summary.truncated_reason.as_deref() {
                lines.push(format!("截断原因: {reason}"));
            }
            lines.push("提示: 已触发自动发现截断，详见 JSON 中的 auto_summary。".to_string());
        }
    }

    lines.join("\n")
}

fn spawn_arch_webhook(url: String, edges: Vec<SourceEdge>) {
    tokio::spawn(async move {
        let client = Client::new();
        let mut body = json!({ "edges": edges });
        if let Ok(auth) = std::env::var(ARCH_WEBHOOK_AUTH_ENV) {
            body["auth"] = json!(auth);
        }
        let _ = client.post(url).json(&body).send().await;
    });
}

fn format_graph_summary(payload: &Value) -> String {
    let nodes = payload
        .get("nodes")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    let edges = payload
        .get("edges")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    let git_edges = payload
        .get("edges")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|e| e.get("from").and_then(Value::as_str) == Some("git-changed"))
                .count()
        })
        .unwrap_or(0);

    let mut lines = Vec::new();
    lines.push("依赖图（architecture_graph）".to_string());
    lines.push(format!("节点: {nodes}"));
    lines.push(format!("边: {edges}"));
    if git_edges > 0 {
        lines.push(format!("git 变更边: {git_edges}（from=git-changed）"));
    }
    if let Some(auto) = payload.get("auto_summary").and_then(Value::as_object) {
        let truncated = auto
            .get("truncated")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let skipped_large = auto
            .get("skipped_large_files")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if truncated || skipped_large > 0 {
            let total_files = auto.get("total_files").and_then(Value::as_u64).unwrap_or(0);
            let limit = auto.get("limit").and_then(Value::as_u64).unwrap_or(0);
            lines.push(format!(
                "自动发现统计: total_files={total_files} limit={limit} truncated={truncated}"
            ));
            if skipped_large > 0 {
                lines.push(format!("跳过大文件: {skipped_large}"));
            }
            if truncated {
                if let Some(reason) = auto.get("truncated_reason").and_then(Value::as_str) {
                    lines.push(format!("截断原因: {reason}"));
                }
                lines.push("提示: 已触发自动发现截断，详见 JSON 中的 auto_summary。".to_string());
            }
        }
    }
    lines.join("\n")
}

fn format_compact_list(items: &[String], max: usize) -> String {
    if items.is_empty() {
        return "-".to_string();
    }
    let shown = items
        .iter()
        .take(max)
        .map(String::as_str)
        .collect::<Vec<_>>();
    if items.len() > max {
        format!("{} …(+{})", shown.join(", "), items.len() - max)
    } else {
        shown.join(", ")
    }
}
