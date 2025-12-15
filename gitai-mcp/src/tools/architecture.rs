use async_trait::async_trait;
use gitai_core::{build_analyzer, ImpactResult, SourceGraph};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::path::Component;

use crate::{
    error::Result,
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};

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
}

#[derive(Deserialize)]
struct GraphRequest {
    edges: Option<Vec<Edge>>,
    files: Option<Vec<FileDeps>>,
    auto: Option<bool>,
    root: Option<String>,
    include_git_changes: Option<bool>,
}

#[derive(Deserialize, Serialize, Clone)]
struct FileDeps {
    file: String,
    deps: Vec<String>,
}

pub struct ArchitectureTool;
pub struct ArchitectureGraphTool;

impl ArchitectureTool {
    pub fn new() -> Self {
        Self
    }

    pub fn set_include_git_changes(&mut self, _include: bool) {
        // Placeholder: CLI sets include_git_changes via request args; kept for compatibility.
    }
}

impl Default for ArchitectureTool {
    fn default() -> Self {
        Self::new()
    }
}

impl ArchitectureGraphTool {
    pub fn new() -> Self {
        Self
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
                        "description": "If true, try to parse project to infer edges/files automatically (Rust only, heuristic)."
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
                        "description": "When auto is true, whether to auto-fetch git status as changed_files (default: true)."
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
        let req: ImpactRequest = serde_json::from_value(arguments.unwrap_or_default())
            .map_err(|e| crate::error::McpError::InvalidParams(e.to_string()))?;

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
        if req.auto.unwrap_or(false) {
            let root = req.root.as_deref().unwrap_or(".");
            auto_files = discover_rust_deps(root);
            for f in &auto_files {
                for dep in &f.deps {
                    graph.add_edge(&f.file, dep);
                }
            }
        }

        let analyzer = build_analyzer(&graph);

        let mut impacts = Vec::new();
        let mut summary_lines = Vec::new();

        let mut targets: Vec<String> = req.changed_files.clone().unwrap_or_default();
        let include_git = req.include_git_changes.unwrap_or(true);
        if targets.is_empty() && req.auto.unwrap_or(false) && include_git {
            targets = discover_git_changes(req.root.as_deref().unwrap_or("."));
        }
        targets.push(req.target.clone());

        for tgt in targets {
            let impact: ImpactResult = analyzer
                .impact(&tgt)
                .unwrap_or(ImpactResult {
                    target: tgt.clone(),
                    downstream: Vec::new(),
                    upstream: Vec::new(),
                });
            summary_lines.push(format!(
                "Target: {}\nUpstream: {}\nDownstream: {}",
                impact.target,
                impact.upstream.join(", "),
                impact.downstream.join(", ")
            ));
            impacts.push(impact);
        }

        let summary = summary_lines.join("\n---\n");

        let payload = json!({
            "target": req.target,
            "impacts": impacts,
            "auto_files": auto_files,
            "summary": summary
        });

        Ok(CallToolResult::success(vec![ToolContent::text(
            serde_json::to_string_pretty(&payload).unwrap_or(summary),
        )]))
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
            "root".into(),
            json!({"type":"string","description":"Project root for auto discovery (default: .)"}),
        );
        props.insert(
            "include_git_changes".into(),
            json!({"type":"boolean","description":"When auto is true, include git status files (default true)."}),
        );

        let input_schema = InputSchema::new("object").with_properties(props);
        ToolInfo::new(
            "architecture_graph",
            "Returns dependency graph nodes/edges from provided or auto-discovered deps (heuristic).",
            input_schema,
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        let req: GraphRequest = serde_json::from_value(arguments.unwrap_or_default())
            .map_err(|e| crate::error::McpError::InvalidParams(e.to_string()))?;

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
        if req.auto.unwrap_or(false) {
            let root = req.root.as_deref().unwrap_or(".");
            auto_files = discover_rust_deps(root);
            for f in &auto_files {
                for dep in &f.deps {
                    graph.add_edge(&f.file, dep);
                }
            }
            if req.include_git_changes.unwrap_or(true) {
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
            "auto_files": auto_files
        });

        Ok(CallToolResult::success(vec![ToolContent::text(
            serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string()),
        )]))
    }
}

fn discover_rust_deps(root: &str) -> Vec<FileDeps> {
    let root_path = PathBuf::from(root);
    let mut files = Vec::new();
    collect_source_files(&root_path, &mut files, &root_path);

    let mut file_dep_map = Vec::new();
    let mut path_lookup = HashSet::new();
    for f in &files {
        path_lookup.insert(f.clone());
    }

    for file in files {
        if let Ok(content) = fs::read_to_string(root_path.join(&file)) {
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
    }
    file_dep_map
}

fn collect_source_files(root: &Path, out: &mut Vec<String>, base: &Path) {
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_name().map(|n| n == "target" || n == ".git").unwrap_or(false) {
                continue;
            }
            if path.is_dir() {
                collect_source_files(&path, out, base);
            } else if path.extension().map(|e| {
                e == "rs" || e == "ts" || e == "tsx" || e == "js" || e == "jsx" || e == "py" || e == "java"
            }).unwrap_or(false)
                && let Ok(rel) = path.strip_prefix(base) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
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
            let rest = trimmed.trim_start_matches("mod ").trim_end_matches(';').trim();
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
        if last.chars().next().map(|c| c.is_uppercase()).unwrap_or(false) && parts.len() > 1 {
            parts.pop();
        } else {
            break;
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("::"))
    }
}

fn resolve_to_file(mod_path: &str, root: &Path, known: &HashSet<String>) -> Option<String> {
    let mut parts: Vec<&str> = mod_path.split("::").collect();
    while !parts.is_empty() {
        let candidate = root
            .join("src")
            .join(parts.join("/"))
            .with_extension("rs");
        if candidate.exists()
            && let Ok(rel) = candidate.strip_prefix(root) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                if known.contains(&rel_str) {
                    return Some(rel_str);
                }
            }
        parts.pop();
    }
    None
}

fn parse_js_ts_dependencies(content: &str, file: &str, root: &Path, known: &HashSet<String>) -> Vec<String> {
    let mut deps = HashSet::new();
    let parent = Path::new(file).parent().unwrap_or_else(|| Path::new(""));
    for line in content.lines() {
        let trimmed = line.trim();
        if !(trimmed.starts_with("import") || trimmed.contains("require(")) {
            continue;
        }
        if let Some(path) = extract_string_literal(trimmed)
            && (path.starts_with("./") || path.starts_with("../"))
            && let Some(resolved) = resolve_relative_js(&path, parent, root, known) {
                deps.insert(resolved);
            }
    }
    deps.into_iter().collect()
}

fn parse_python_dependencies(content: &str, file: &str, root: &Path, known: &HashSet<String>) -> Vec<String> {
    let mut deps = HashSet::new();
    let parent = Path::new(file).parent().unwrap_or_else(|| Path::new(""));
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("import ") {
            let module = trimmed.trim_start_matches("import ").split_whitespace().next().unwrap_or("");
            if let Some(resolved) = resolve_py_module(module, None, parent, root, known) {
                deps.insert(resolved);
            }
        } else if trimmed.starts_with("from ") {
            if let Some((module, import_part)) = trimmed.trim_start_matches("from ").split_once(" import ") {
                let name = import_part.split(',').next().unwrap_or("").split_whitespace().next();
                if let Some(resolved) = resolve_py_module(module, name, parent, root, known) {
                    deps.insert(resolved);
                }
            } else {
                let rest = trimmed.trim_start_matches("from ").split_whitespace().next().unwrap_or("");
                if let Some(resolved) = resolve_py_module(rest, None, parent, root, known) {
                    deps.insert(resolved);
                }
            }
        }
    }
    deps.into_iter().collect()
}

fn resolve_py_module(module: &str, import_name: Option<&str>, parent: &Path, root: &Path, known: &HashSet<String>) -> Option<String> {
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
    for mut base in bases {
        if let Some(name) = import_name {
            let name = name.trim();
            if !name.is_empty() {
                p_push_component(&mut base, name);
            }
        }
        candidates.push(base.with_extension("py"));
        if base.extension().is_none() {
            candidates.push(base.join("__init__.py"));
        }
    }

    for cand in candidates {
        let abs = root.join(&cand);
        if abs.exists() {
            if let Ok(rel) = abs.strip_prefix(root) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                if known.contains(&rel_str) {
                    return Some(rel_str);
                }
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
        if trimmed.starts_with("import ") {
            let rest = trimmed.trim_start_matches("import ");
            let module = rest
                .split([' ', ';'])
                .next()
                .unwrap_or("")
                .trim();
            if module.ends_with(".*") {
                let prefix = format!("src/{}", module.trim_end_matches(".*").replace('.', "/"));
                for k in known {
                    if k.starts_with(&prefix) {
                        deps.insert(k.clone());
                    }
                }
                continue;
            }
            if let Some(resolved) = resolve_java_import(module, root, known) {
                deps.insert(resolved);
            }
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
            && let Ok(relpath) = cand.strip_prefix(root) {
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

fn resolve_relative_js(import_path: &str, parent: &Path, root: &Path, known: &HashSet<String>) -> Option<String> {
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
            && let Ok(rel) = abs.strip_prefix(root) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                if known.contains(&rel_str) {
                    return Some(rel_str);
                }
            }
    }
    None
}

fn discover_git_changes(root: &str) -> Vec<String> {
    let root_path = PathBuf::from(root);
    let output = Command::new("git")
        .current_dir(root)
        .arg("status")
        .arg("--porcelain")
        .arg("-uall")
        .output();
    match output {
        Ok(out) if out.status.success() => {
            String::from_utf8_lossy(&out.stdout)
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
                    if candidate.is_file() {
                        if let Ok(rel) = candidate.strip_prefix(&root_path) {
                            return Some(rel.to_string_lossy().replace('\\', "/"));
                        }
                    }
                    None
                })
                .collect()
        }
        _ => Vec::new(),
    }
}
