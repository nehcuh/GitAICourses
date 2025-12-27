use async_trait::async_trait;
use gitai_core::graph::ast_parser::AstParser;
use gitai_core::graph::discovery::{AutoDiscoveryGuardrails, DiscoverySummary, FileDeps};
use gitai_core::graph::parser::BasicRegexParser;
use gitai_core::graph::symbol_graph::SymbolGraphV1;
use gitai_core::{ImpactResult, SourceEdge, SourceGraph, build_analyzer};
use gitai_io::discovery::DiscoveryEngine;
use gitai_io::queries::FsQuerySource;
use gitai_io::rust_semantic::discover_rust_symbol_graph;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crate::{
    error::{McpError, Result},
    path_input::normalize_path_input,
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};
use gitai_services::architecture::Granularity as ServicesGranularity;

const DEFAULT_AUTO_DISCOVERY_LIMIT: usize = 400;
const TOP_DIR_LIMIT: usize = 8;
const MAX_LIST_ITEMS: usize = 12;
const MAX_SUMMARY_TARGETS: usize = 20;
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

fn normalize_granularity(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}

fn ensure_granularity(field: &str, value: &str) -> std::result::Result<(), McpError> {
    match value {
        "file" | "symbol" => Ok(()),
        _ => Err(McpError::InvalidParams(format!(
            "{field} must be one of: file, symbol (got {value})"
        ))),
    }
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
    granularity: Option<String>,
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
    granularity: Option<String>,
    root: Option<String>,
    include_git_changes: Option<bool>,
    auto_limit: Option<usize>,
    auto_max_file_bytes: Option<u64>,
    auto_max_total_bytes: Option<u64>,
    auto_max_parse_ms: Option<u64>,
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
                    "granularity".into(),
                    json!({
                        "type": "string",
                        "enum": ["file", "symbol"],
                        "description": "Graph granularity: file (import deps) or symbol (Rust call graph).",
                        "default": "file"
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
        if let Some(granularity) = req.granularity.as_mut() {
            *granularity = normalize_granularity(granularity);
            ensure_granularity("granularity", granularity)?;
        }
        if let Some(root) = req.root.as_mut() {
            *root = normalize_path_input(root);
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
        if req.granularity.as_deref() == Some("symbol") && !req.auto.unwrap_or(false) {
            return Err(McpError::InvalidParams(
                "granularity=symbol requires auto=true".to_string(),
            ));
        }
        let include_git_default = self.include_git_changes_default;
        let include_git = req.include_git_changes.unwrap_or(include_git_default);

        // Fast path: delegate default auto mode (no manual edges/files + no custom auto params + no webhook)
        // to gitai-services, so MCP tool stays thin.
        let is_default_auto = req.auto.unwrap_or(false)
            && req.edges.is_none()
            && req.files.is_none()
            && req.auto_limit.is_none()
            && req.auto_max_file_bytes.is_none()
            && req.auto_max_total_bytes.is_none()
            && req.auto_max_parse_ms.is_none()
            && std::env::var("ARCH_WEBHOOK_URL").is_err();
        if is_default_auto {
            let root = req.root.as_deref().unwrap_or(".");
            let granularity = match req.granularity.as_deref().unwrap_or("file") {
                "symbol" => ServicesGranularity::Symbol,
                _ => ServicesGranularity::File,
            };
            let changed_files = req.changed_files.clone().unwrap_or_default();

            let out = gitai_services::architecture::run_architecture_summary(
                Path::new(root),
                &req.target,
                &changed_files,
                include_git,
                granularity,
            )
            .await
            .map_err(|e| match e {
                gitai_services::architecture::ArchitectureError::InvalidParams(msg) => {
                    McpError::InvalidParams(msg)
                }
                gitai_services::architecture::ArchitectureError::Internal(msg) => {
                    McpError::InternalError(msg)
                }
            })?;

            let payload =
                serde_json::to_string_pretty(&out.payload).unwrap_or_else(|_| "{}".to_string());
            return Ok(CallToolResult::success(vec![
                ToolContent::text(out.summary),
                ToolContent::text(payload),
            ]));
        }

        // Pre-calculate git changes asynchronously if needed
        let mut git_changes_opt = None;
        let targets_empty = req.changed_files.as_ref().is_none_or(|v| v.is_empty());
        if targets_empty && req.auto.unwrap_or(false) && include_git {
            git_changes_opt =
                gitai_io::git::discover_git_changes(req.root.as_deref().unwrap_or("."))
                    .await
                    .ok();
        }

        let (summary, payload) = tokio::task::spawn_blocking(move || {
            let mut req = req;
            let granularity = req.granularity.take().unwrap_or_else(|| "file".to_string());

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
            let mut auto_warnings: Vec<String> = Vec::new();
            let mut symbol_graph: Option<SymbolGraphV1> = None;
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

                if granularity == "symbol" {
                    let had_manual_inputs = !graph.edges.is_empty();
                    let discovered = discover_rust_symbol_graph(Path::new(root), limit, guardrails);
                    auto_summary = Some(discovered.summary);
                    auto_warnings = discovered.warnings;
                    if had_manual_inputs {
                        auto_warnings.push(
                            "granularity=symbol ignores edges/files input; using Rust symbol graph only"
                                .to_string(),
                        );
                        graph.edges.clear();
                    }
                    symbol_graph = Some(SymbolGraphV1::from_rust_nodes(discovered.graph.nodes));
                    for e in discovered.graph.edges {
                        graph.add_edge(e.from, e.to);
                    }
                } else {
                    let mut engine = DiscoveryEngine::new(limit, guardrails);
                    // Use AstParser for all supported languages
                    engine.register_parser(Arc::new(AstParser::with_query_source(Arc::new(
                        FsQuerySource::new(),
                    ))));

                    let discovery = engine.discover(root);
                    auto_files = discovery.files;
                    auto_summary = Some(discovery.summary);
                    for f in &auto_files {
                        for dep in &f.deps {
                            graph.add_edge(&f.file, dep);
                        }
                    }
                }
            }

            let analyzer = build_analyzer(&graph);

            let mut targets: Vec<String> = req.changed_files.clone().unwrap_or_default();
            let include_git = req.include_git_changes.unwrap_or(include_git_default);
            let mut used_git_changes = false;
            if targets.is_empty() && req.auto.unwrap_or(false) && include_git {
                targets = git_changes_opt.unwrap_or_default();
                used_git_changes = !targets.is_empty();
            }
            targets.push(req.target.clone());

            let mut seen = HashSet::new();
            let mut impacts_file = Vec::new();
            let mut impacts_symbol: Option<Vec<SymbolImpact>> = None;

            if granularity == "symbol"
                && let Some(symbol_graph) = symbol_graph.as_ref()
            {
                let mut id_to_file: HashMap<String, String> = HashMap::new();
                let mut file_to_symbols: HashMap<String, Vec<String>> = HashMap::new();
                for n in &symbol_graph.nodes {
                    id_to_file.insert(n.id.clone(), n.file.clone());
                    file_to_symbols
                        .entry(n.file.clone())
                        .or_default()
                        .push(n.id.clone());
                }

                let mut sym_impacts = Vec::new();
                for tgt in targets.into_iter().filter(|t| seen.insert(t.clone())) {
                    let changed_symbols = if tgt.starts_with("rust::") {
                        if id_to_file.contains_key(&tgt) { vec![tgt.clone()] } else { Vec::new() }
                    } else {
                        file_to_symbols.get(&tgt).cloned().unwrap_or_default()
                    };

                    let mut upstream_syms = HashSet::<String>::new();
                    let mut downstream_syms = HashSet::<String>::new();
                    for sym in &changed_symbols {
                        if let Some(impact) = analyzer.impact(sym) {
                            upstream_syms.extend(impact.upstream);
                            downstream_syms.extend(impact.downstream);
                        }
                    }

                    let upstream_symbols = sorted_strings(upstream_syms);
                    let downstream_symbols = sorted_strings(downstream_syms);
                    let upstream_files = map_symbol_files(&upstream_symbols, &id_to_file);
                    let downstream_files = map_symbol_files(&downstream_symbols, &id_to_file);

                    impacts_file.push(ImpactResult {
                        target: tgt.clone(),
                        upstream: upstream_files.clone(),
                        downstream: downstream_files.clone(),
                    });

                    sym_impacts.push(SymbolImpact {
                        target: tgt,
                        changed_symbols,
                        upstream_symbols,
                        downstream_symbols,
                        upstream: upstream_files,
                        downstream: downstream_files,
                    });
                }
                impacts_symbol = Some(sym_impacts);
            } else {
                for tgt in targets.into_iter().filter(|t| seen.insert(t.clone())) {
                    let impact: ImpactResult = analyzer.impact(&tgt).unwrap_or(ImpactResult {
                        target: tgt.clone(),
                        downstream: Vec::new(),
                        upstream: Vec::new(),
                    });
                    impacts_file.push(impact);
                }
            }

            let summary = if let Some(sym) = impacts_symbol.as_ref() {
                format_symbol_architecture_summary(
                    &req,
                    used_git_changes,
                    sym,
                    auto_summary.as_ref(),
                    &auto_warnings,
                )
            } else {
                format_architecture_summary(
                    &req,
                    used_git_changes,
                    &impacts_file,
                    auto_summary.as_ref(),
                )
            };

            let impacts_value = if let Some(sym) = impacts_symbol.as_ref() {
                serde_json::to_value(sym).unwrap_or_else(|_| json!([]))
            } else {
                serde_json::to_value(&impacts_file).unwrap_or_else(|_| json!([]))
            };

            let payload = json!({
                "target": req.target,
                "granularity": granularity,
                "impacts": impacts_value,
                "auto_files": auto_files,
                "auto_summary": auto_summary,
                "symbol_graph": symbol_graph,
                "auto_warnings": auto_warnings,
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
            "granularity".into(),
            json!({
                "type": "string",
                "enum": ["file", "symbol"],
                "description": "Graph granularity: file (import deps) or symbol (Rust call graph).",
                "default": "file"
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
        if let Some(granularity) = req.granularity.as_mut() {
            *granularity = normalize_granularity(granularity);
            ensure_granularity("granularity", granularity)?;
        }
        if let Some(root) = req.root.as_mut() {
            *root = normalize_path_input(root);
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
        if req.granularity.as_deref() == Some("symbol") && !req.auto.unwrap_or(false) {
            return Err(McpError::InvalidParams(
                "granularity=symbol requires auto=true".to_string(),
            ));
        }
        let include_git_default = self.include_git_changes_default;

        // Pre-calculate git changes asynchronously if needed
        let mut git_changes_opt = None;
        let include_git = req.include_git_changes.unwrap_or(include_git_default);
        if include_git {
            git_changes_opt =
                gitai_io::git::discover_git_changes(req.root.as_deref().unwrap_or("."))
                    .await
                    .ok();
        }

        let (summary, payload) = tokio::task::spawn_blocking(move || {
            let mut req = req;
            let granularity = req.granularity.take().unwrap_or_else(|| "file".to_string());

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
            let mut auto_warnings: Vec<String> = Vec::new();
            let mut symbol_graph: Option<SymbolGraphV1> = None;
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

                if granularity == "symbol" {
                    let discovered = discover_rust_symbol_graph(Path::new(root), limit, guardrails);
                    auto_summary = Some(discovered.summary);
                    auto_warnings = discovered.warnings;
                    if !graph.edges.is_empty() || !auto_files.is_empty() {
                        auto_warnings.push(
                            "granularity=symbol ignores edges/files input; using Rust symbol graph only"
                                .to_string(),
                        );
                    }
                    symbol_graph = Some(SymbolGraphV1::from_rust(
                        discovered.graph.nodes,
                        discovered.graph.edges,
                    ));
                } else {
                    let mut engine = DiscoveryEngine::new(limit, guardrails);
                    engine.register_parser(Arc::new(BasicRegexParser::new()));
                    engine.register_parser(Arc::new(AstParser::with_query_source(Arc::new(
                        FsQuerySource::new(),
                    ))));

                    let discovery = engine.discover(root);
                    auto_summary = Some(discovery.summary);
                    auto_files = discovery.files;
                    for f in &auto_files {
                        for dep in &f.deps {
                            graph.add_edge(&f.file, dep);
                        }
                    }
                if req.include_git_changes.unwrap_or(include_git_default)
                    && let Some(changes) = git_changes_opt
                {
                    for ch in changes {
                        graph.add_edge("git-changed", ch);
                    }
                }
                }
            }

            let mut nodes: HashSet<String> = HashSet::new();
            if let Some(symbol_graph) = symbol_graph.as_ref() {
                for node in &symbol_graph.nodes {
                    nodes.insert(node.id.clone());
                }
            } else {
                for edge in &graph.edges {
                    nodes.insert(edge.from.clone());
                    nodes.insert(edge.to.clone());
                }
            }

            let payload = if let Some(symbol_graph) = symbol_graph.as_ref() {
                json!({
                    "granularity": granularity,
                    "symbol_graph": symbol_graph,
                    "auto_files": auto_files,
                    "auto_summary": auto_summary,
                    "auto_warnings": auto_warnings
                })
            } else {
                json!({
                    "nodes": nodes.into_iter().collect::<Vec<_>>(),
                    "edges": graph.edges,
                    "granularity": granularity,
                    "auto_files": auto_files,
                    "auto_summary": auto_summary,
                    "auto_warnings": auto_warnings
                })
            };

            if let Ok(url) = std::env::var("ARCH_WEBHOOK_URL") {
                let edges = if let Some(symbol_graph) = symbol_graph.as_ref() {
                    symbol_graph
                        .edges
                        .iter()
                        .map(|e| SourceEdge { from: e.from.clone(), to: e.to.clone() })
                        .collect::<Vec<_>>()
                } else {
                    graph.edges.clone()
                };
                spawn_arch_webhook(url, edges);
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

fn format_architecture_summary(
    req: &ImpactRequest,
    used_git_changes: bool,
    impacts: &[ImpactResult],
    auto_summary: Option<&DiscoverySummary>,
) -> String {
    let mut lines = Vec::new();
    lines.push("架构影响分析（architecture_summary）".to_string());
    lines.push(format!("目标: {}", req.target));
    if let Some(granularity) = req.granularity.as_deref() {
        lines.push(format!("粒度: {granularity}"));
    }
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

#[derive(Debug, Clone, Serialize)]
struct SymbolImpact {
    target: String,
    changed_symbols: Vec<String>,
    upstream_symbols: Vec<String>,
    downstream_symbols: Vec<String>,
    // Keep file-level lists in `upstream`/`downstream` for compatibility.
    upstream: Vec<String>,
    downstream: Vec<String>,
}

fn format_symbol_architecture_summary(
    req: &ImpactRequest,
    used_git_changes: bool,
    impacts: &[SymbolImpact],
    auto_summary: Option<&DiscoverySummary>,
    auto_warnings: &[String],
) -> String {
    let mut lines = Vec::new();
    lines.push("架构影响分析（architecture_summary）".to_string());
    lines.push(format!("目标: {}", req.target));
    lines.push("粒度: symbol (Rust)".to_string());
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
    lines.push(format!("分析目标: {}（展示 {shown}）", impacts.len()));
    lines.push(String::new());

    for impact in impacts.iter().take(MAX_SUMMARY_TARGETS) {
        lines.push(format!("• {}", impact.target));
        lines.push(format!(
            "  changed_symbols: {} -> {}",
            impact.changed_symbols.len(),
            format_compact_list(&impact.changed_symbols, MAX_LIST_ITEMS)
        ));
        lines.push(format!(
            "  downstream(symbol): {} -> {}",
            impact.downstream_symbols.len(),
            format_compact_list(&impact.downstream_symbols, MAX_LIST_ITEMS)
        ));
        lines.push(format!(
            "  upstream(symbol): {} -> {}",
            impact.upstream_symbols.len(),
            format_compact_list(&impact.upstream_symbols, MAX_LIST_ITEMS)
        ));
        lines.push(format!(
            "  downstream(file): {} -> {}",
            impact.downstream.len(),
            format_compact_list(&impact.downstream, MAX_LIST_ITEMS)
        ));
        lines.push(format!(
            "  upstream(file): {} -> {}",
            impact.upstream.len(),
            format_compact_list(&impact.upstream, MAX_LIST_ITEMS)
        ));
    }
    if impacts.len() > MAX_SUMMARY_TARGETS {
        lines.push(format!("… 省略 {} 个目标。", impacts.len() - MAX_SUMMARY_TARGETS));
    }

    if !auto_warnings.is_empty() {
        lines.push(String::new());
        lines.push("自动发现警告:".to_string());
        for w in auto_warnings.iter().take(5) {
            lines.push(format!("- {w}"));
        }
        if auto_warnings.len() > 5 {
            lines.push(format!("… 省略 {} 条。", auto_warnings.len() - 5));
        }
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
        if summary.truncated {
            if let Some(reason) = summary.truncated_reason.as_deref() {
                lines.push(format!("截断原因: {reason}"));
            }
            lines.push("提示: 已触发自动发现截断，详见 JSON 中的 auto_summary。".to_string());
        }
    }

    lines.join("\n")
}

fn sorted_strings(set: HashSet<String>) -> Vec<String> {
    let mut out = set.into_iter().collect::<Vec<_>>();
    out.sort();
    out
}

fn map_symbol_files(symbol_ids: &[String], id_to_file: &HashMap<String, String>) -> Vec<String> {
    let mut files = HashSet::<String>::new();
    for id in symbol_ids {
        if let Some(file) = id_to_file.get(id) {
            files.insert(file.clone());
        }
    }
    let mut out = files.into_iter().collect::<Vec<_>>();
    out.sort();
    out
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
    let (nodes, edges) = if let Some(sym) = payload.get("symbol_graph").and_then(Value::as_object) {
        let n = sym
            .get("nodes")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let e = sym
            .get("edges")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        (n, e)
    } else {
        let n = payload
            .get("nodes")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let e = payload
            .get("edges")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        (n, e)
    };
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
    if payload.get("symbol_graph").is_some() {
        lines.push("粒度: symbol (Rust)".to_string());
    }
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
