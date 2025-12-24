use crate::graph::SourceEdge;
use crate::graph::discovery::{AutoDiscoveryGuardrails, DirCount, DiscoverySummary, LangCount};
use crate::graph::queries::read_query;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};
use tree_sitter::{Node, Parser, Query, QueryCursor, StreamingIterator};

const DEFAULT_MAX_SYMBOLS: usize = 20_000;
const DEFAULT_MAX_EDGES: usize = 100_000;
const CACHE_VERSION: u32 = 1;
const CACHE_FILE_NAME: &str = "rust_symbol_graph_v1.json";

const DEFAULT_RUST_SYMBOLS_QUERY: &str = r#"
; Function/method definitions
(function_item
  name: (identifier) @symbol.name) @symbol.def
"#;

const DEFAULT_RUST_CALLS_QUERY: &str = r#"
; Direct function call: foo()
(call_expression
  function: (identifier) @call.name) @call.expr

; Qualified call: foo::bar()
(call_expression
  function: (scoped_identifier) @call.name) @call.expr

; Method call: foo.bar()
(call_expression
  function: (field_expression
    field: (field_identifier) @call.name)) @call.expr
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RustSymbolKind {
    Function,
    Method,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSpan {
    pub start_line: u32,
    pub end_line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RustSymbolNode {
    pub id: String,
    pub name: String,
    pub kind: RustSymbolKind,
    pub file: String,
    pub span: FileSpan,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RustSymbolGraph {
    pub nodes: Vec<RustSymbolNode>,
    pub edges: Vec<SourceEdge>,
}

#[derive(Clone)]
pub struct RustSymbolDiscoveryResult {
    pub graph: RustSymbolGraph,
    pub summary: DiscoverySummary,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RustSymbolCache {
    version: u32,
    queries_fingerprint: u64,
    files: HashMap<String, CachedFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedFile {
    size: u64,
    modified_ns: Option<u64>,
    defs: Vec<SymbolDef>,
    calls: Vec<CallSite>,
}

fn cache_path(root: &Path) -> PathBuf {
    root.join(".cache").join("gitai").join(CACHE_FILE_NAME)
}

fn cache_enabled() -> bool {
    !is_truthy_env("GITAI_DISABLE_SYMBOL_CACHE")
}

fn is_truthy_env(name: &str) -> bool {
    let Ok(v) = std::env::var(name) else {
        return false;
    };
    let v = v.trim();
    if v.is_empty() {
        return false;
    }
    !matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off")
}

fn file_modified_ns(meta: &fs::Metadata) -> Option<u64> {
    let t = meta.modified().ok()?;
    let d = t.duration_since(UNIX_EPOCH).ok()?;
    Some(
        d.as_secs()
            .saturating_mul(1_000_000_000)
            .saturating_add(u64::from(d.subsec_nanos())),
    )
}

fn fnv1a64_update(mut hash: u64, bytes: &[u8]) -> u64 {
    const FNV_PRIME: u64 = 0x100000001b3;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

fn queries_fingerprint(symbols_src: &str, calls_src: &str) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf29ce484222325;
    let hash = fnv1a64_update(FNV_OFFSET, symbols_src.as_bytes());
    let hash = fnv1a64_update(hash, &[0]);
    fnv1a64_update(hash, calls_src.as_bytes())
}

fn load_cache(root: &Path, fingerprint: u64) -> Option<RustSymbolCache> {
    let path = cache_path(root);
    let content = fs::read_to_string(path).ok()?;
    let cache: RustSymbolCache = serde_json::from_str(&content).ok()?;
    if cache.version != CACHE_VERSION || cache.queries_fingerprint != fingerprint {
        return None;
    }
    Some(cache)
}

fn store_cache(root: &Path, cache: &RustSymbolCache) {
    let path = cache_path(root);
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let payload = match serde_json::to_string(cache) {
        Ok(v) => v,
        Err(_) => return,
    };
    let tmp = parent.join(format!("{CACHE_FILE_NAME}.tmp.{}", std::process::id()));
    if fs::write(&tmp, payload).is_err() {
        return;
    }
    let _ = fs::remove_file(&path);
    let _ = fs::rename(tmp, path);
}

pub fn discover_rust_symbol_graph(
    root: &Path,
    limit: usize,
    guardrails: AutoDiscoveryGuardrails,
) -> RustSymbolDiscoveryResult {
    let mut stats = RustDiscoveryStats::new(limit, guardrails);
    let mut files = Vec::new();
    collect_rust_files(root, root, &mut files, &mut stats);

    if stats.truncated {
        return RustSymbolDiscoveryResult {
            graph: RustSymbolGraph { nodes: Vec::new(), edges: Vec::new() },
            summary: stats.into_summary(),
            warnings: Vec::new(),
        };
    }

    let mut warnings = Vec::new();
    let (symbols_query, calls_query, fp) = match compile_rust_queries(root, &mut warnings) {
        Ok(q) => q,
        Err(err) => {
            warnings.push(format!("compile rust queries failed: {err}"));
            return RustSymbolDiscoveryResult {
                graph: RustSymbolGraph { nodes: Vec::new(), edges: Vec::new() },
                summary: stats.into_summary(),
                warnings,
            };
        }
    };

    let file_set: HashSet<String> = files.iter().cloned().collect();
    let mut old_cache_files = if cache_enabled() {
        load_cache(root, fp).map(|c| c.files).unwrap_or_default()
    } else {
        HashMap::new()
    };
    old_cache_files.retain(|path, _| file_set.contains(path));

    let mut cache_files: HashMap<String, CachedFile> = HashMap::new();
    let mut symbol_count: usize = 0;
    let mut call_count: usize = 0;

    for rel in &files {
        if stats.should_abort() {
            break;
        }
        let abs = root.join(rel);
        let meta = match fs::metadata(&abs) {
            Ok(meta) => meta,
            Err(err) => {
                warnings.push(format!("skip {rel}: stat failed: {err}"));
                continue;
            }
        };
        let size = meta.len();
        let modified_ns = file_modified_ns(&meta);

        if size > stats.guardrails.max_file_bytes {
            stats.skipped_large_files += 1;
            old_cache_files.remove(rel);
            continue;
        }

        if let Some(entry) = old_cache_files.remove(rel)
            && entry.size == size
            && entry.modified_ns == modified_ns
        {
            symbol_count = symbol_count.saturating_add(entry.defs.len());
            call_count = call_count.saturating_add(entry.calls.len());
            cache_files.insert(rel.clone(), entry);
        } else {
            if stats.total_bytes.saturating_add(size) > stats.guardrails.max_total_bytes {
                stats.mark_truncated("max_total_bytes");
                break;
            }

            let content = match fs::read_to_string(&abs) {
                Ok(c) => c,
                Err(err) => {
                    warnings.push(format!("skip {rel}: read failed: {err}"));
                    continue;
                }
            };
            stats.total_bytes = stats.total_bytes.saturating_add(size);
            stats.parsed_files += 1;

            match extract_defs_and_calls(rel, &content, &symbols_query, &calls_query) {
                Ok((file_defs, file_calls)) => {
                    symbol_count = symbol_count.saturating_add(file_defs.len());
                    call_count = call_count.saturating_add(file_calls.len());

                    cache_files.insert(
                        rel.clone(),
                        CachedFile { size, modified_ns, defs: file_defs, calls: file_calls },
                    );
                }
                Err(err) => warnings.push(format!("skip {rel}: parse failed: {err}")),
            }
        }

        if symbol_count > DEFAULT_MAX_SYMBOLS {
            stats.mark_truncated("max_symbols");
            break;
        }
        if call_count > DEFAULT_MAX_EDGES {
            stats.mark_truncated("max_edges");
            break;
        }
    }

    for (rel, entry) in old_cache_files {
        if entry.size <= stats.guardrails.max_file_bytes {
            cache_files.entry(rel).or_insert(entry);
        }
    }

    let cache =
        RustSymbolCache { version: CACHE_VERSION, queries_fingerprint: fp, files: cache_files };
    if cache_enabled() {
        store_cache(root, &cache);
    }

    let summary = stats.into_summary();
    if summary.truncated {
        return RustSymbolDiscoveryResult {
            graph: RustSymbolGraph { nodes: Vec::new(), edges: Vec::new() },
            summary,
            warnings,
        };
    }

    let mut nodes = cache
        .files
        .values()
        .flat_map(|f| f.defs.iter())
        .map(|d| RustSymbolNode {
            id: d.id.clone(),
            name: d.name.clone(),
            kind: d.kind,
            file: d.file.clone(),
            span: d.span,
            container: d.container.clone(),
        })
        .collect::<Vec<_>>();
    nodes.sort_by(|a, b| {
        (a.file.as_str(), a.span.start_line, a.name.as_str()).cmp(&(
            b.file.as_str(),
            b.span.start_line,
            b.name.as_str(),
        ))
    });

    let by_name = build_name_index(cache.files.values().flat_map(|f| f.defs.iter()));
    let by_file_and_name = build_file_name_index(cache.files.values().flat_map(|f| f.defs.iter()));

    let mut edge_set = HashSet::<(String, String)>::new();
    let mut edges = Vec::new();
    'calls: for call in cache.files.values().flat_map(|f| f.calls.iter()) {
        let Some(targets) = resolve_call_targets(call, &by_file_and_name, &by_name) else {
            continue;
        };
        for to in targets {
            let key = (call.caller_id.clone(), to.clone());
            if edge_set.insert(key.clone()) {
                edges.push(SourceEdge { from: key.0, to: key.1 });
            }
        }
        if edges.len() > DEFAULT_MAX_EDGES {
            warnings.push(format!(
                "edge limit reached ({limit}), truncating edges output",
                limit = DEFAULT_MAX_EDGES
            ));
            edges.truncate(DEFAULT_MAX_EDGES);
            break 'calls;
        }
    }

    RustSymbolDiscoveryResult { graph: RustSymbolGraph { nodes, edges }, summary, warnings }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SymbolDef {
    id: String,
    name: String,
    kind: RustSymbolKind,
    file: String,
    span: FileSpan,
    container: Option<String>,
    start_byte: usize,
    end_byte: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CallSite {
    caller_id: String,
    caller_file: String,
    callee_name: String,
}

fn build_name_index<'a>(defs: impl Iterator<Item = &'a SymbolDef>) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for d in defs {
        out.entry(d.name.clone()).or_default().push(d.id.clone());
    }
    out
}

fn build_file_name_index<'a>(
    defs: impl Iterator<Item = &'a SymbolDef>,
) -> HashMap<(String, String), Vec<String>> {
    let mut out: HashMap<(String, String), Vec<String>> = HashMap::new();
    for d in defs {
        out.entry((d.file.clone(), d.name.clone()))
            .or_default()
            .push(d.id.clone());
    }
    out
}

fn resolve_call_targets(
    call: &CallSite,
    by_file_and_name: &HashMap<(String, String), Vec<String>>,
    by_name: &HashMap<String, Vec<String>>,
) -> Option<Vec<String>> {
    if let Some(v) = by_file_and_name.get(&(call.caller_file.clone(), call.callee_name.clone()))
        && !v.is_empty()
    {
        return Some(v.clone());
    }
    let v = by_name.get(&call.callee_name)?;
    if v.len() == 1 { Some(v.clone()) } else { None }
}

fn extract_defs_and_calls(
    rel_file: &str,
    content: &str,
    symbols_query: &Query,
    calls_query: &Query,
) -> Result<(Vec<SymbolDef>, Vec<CallSite>), String> {
    let lang = tree_sitter_rust::LANGUAGE;

    let mut parser = Parser::new();
    parser
        .set_language(&lang.into())
        .map_err(|e| format!("set_language failed: {e:?}"))?;

    let Some(tree) = parser.parse(content, None) else {
        return Err("parse returned None".to_string());
    };

    let mut defs = extract_symbol_defs(rel_file, &tree, content, symbols_query);
    defs.sort_by(|a, b| {
        (a.file.clone(), a.span.start_line, a.name.clone()).cmp(&(
            b.file.clone(),
            b.span.start_line,
            b.name.clone(),
        ))
    });

    let calls = extract_call_sites(rel_file, &tree, content, calls_query, &defs);

    Ok((defs, calls))
}

fn compile_rust_queries(
    root: &Path,
    warnings: &mut Vec<String>,
) -> Result<(Query, Query, u64), String> {
    let lang = tree_sitter_rust::LANGUAGE;

    let symbols_src_candidate = read_query(root, "rust", "symbols.scm")
        .unwrap_or_else(|| DEFAULT_RUST_SYMBOLS_QUERY.to_string());
    let (symbols_query, symbols_src_used) = match Query::new(&lang.into(), &symbols_src_candidate) {
        Ok(q) => (q, symbols_src_candidate),
        Err(err) => {
            warnings.push(format!("invalid rust symbols query; using built-in default: {err}"));
            let default_src = DEFAULT_RUST_SYMBOLS_QUERY.to_string();
            let q = Query::new(&lang.into(), &default_src)
                .map_err(|e| format!("default symbols query invalid: {e}"))?;
            (q, default_src)
        }
    };

    let calls_src_candidate = read_query(root, "rust", "calls.scm")
        .unwrap_or_else(|| DEFAULT_RUST_CALLS_QUERY.to_string());
    let (calls_query, calls_src_used) = match Query::new(&lang.into(), &calls_src_candidate) {
        Ok(q) => (q, calls_src_candidate),
        Err(err) => {
            warnings.push(format!("invalid rust calls query; using built-in default: {err}"));
            let default_src = DEFAULT_RUST_CALLS_QUERY.to_string();
            let q = Query::new(&lang.into(), &default_src)
                .map_err(|e| format!("default calls query invalid: {e}"))?;
            (q, default_src)
        }
    };

    Ok((symbols_query, calls_query, queries_fingerprint(&symbols_src_used, &calls_src_used)))
}

fn extract_symbol_defs(
    rel_file: &str,
    tree: &tree_sitter::Tree,
    content: &str,
    q: &Query,
) -> Vec<SymbolDef> {
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(q, tree.root_node(), content.as_bytes());
    let mut out = Vec::new();

    let idx_def = capture_index(q, "symbol.def");
    let idx_name = capture_index(q, "symbol.name");

    while let Some(m) = matches.next() {
        let def_node = idx_def.and_then(|idx| capture_node(m.captures, idx));
        let name_node = idx_name.and_then(|idx| capture_node(m.captures, idx));
        let (Some(def_node), Some(name_node)) = (def_node, name_node) else {
            continue;
        };
        let name = match name_node.utf8_text(content.as_bytes()) {
            Ok(s) => s.trim().to_string(),
            Err(_) => continue,
        };
        if name.is_empty() {
            continue;
        }

        let (kind, container) = rust_symbol_context(def_node, content);

        let start_line = def_node.start_position().row as u32 + 1;
        let end_line = def_node.end_position().row as u32 + 1;
        let id = rust_symbol_id(rel_file, &name, kind, start_line);

        out.push(SymbolDef {
            id,
            name,
            kind,
            file: rel_file.to_string(),
            span: FileSpan { start_line, end_line },
            container,
            start_byte: def_node.start_byte(),
            end_byte: def_node.end_byte(),
        });
    }

    out
}

fn extract_call_sites(
    rel_file: &str,
    tree: &tree_sitter::Tree,
    content: &str,
    q: &Query,
    defs: &[SymbolDef],
) -> Vec<CallSite> {
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(q, tree.root_node(), content.as_bytes());
    let mut out = Vec::new();

    let idx_expr = capture_index(q, "call.expr");
    let idx_name = capture_index(q, "call.name");

    while let Some(m) = matches.next() {
        let expr = idx_expr.and_then(|idx| capture_node(m.captures, idx));
        let name_node = idx_name.and_then(|idx| capture_node(m.captures, idx));
        let (Some(expr), Some(name_node)) = (expr, name_node) else {
            continue;
        };

        let raw = match name_node.utf8_text(content.as_bytes()) {
            Ok(s) => s.trim(),
            Err(_) => continue,
        };
        if raw.is_empty() {
            continue;
        }
        let callee_name = normalize_callee_name(raw);
        if callee_name.is_empty() {
            continue;
        }

        let call_byte = expr.start_byte();
        let Some(caller) = find_enclosing_symbol(defs, call_byte) else {
            continue;
        };

        out.push(CallSite {
            caller_id: caller.id.clone(),
            caller_file: rel_file.to_string(),
            callee_name,
        });
    }

    out
}

fn normalize_callee_name(raw: &str) -> String {
    if let Some(last) = raw.rsplit("::").next() {
        last.trim().to_string()
    } else {
        raw.trim().to_string()
    }
}

fn find_enclosing_symbol(defs: &[SymbolDef], byte: usize) -> Option<&SymbolDef> {
    let mut best: Option<&SymbolDef> = None;
    let mut best_len: usize = usize::MAX;

    for d in defs {
        if byte < d.start_byte || byte >= d.end_byte {
            continue;
        }
        let len = d.end_byte.saturating_sub(d.start_byte);
        if len < best_len {
            best = Some(d);
            best_len = len;
        }
    }

    best
}

fn rust_symbol_context(def_node: Node<'_>, content: &str) -> (RustSymbolKind, Option<String>) {
    let mut cur = def_node;
    while let Some(parent) = cur.parent() {
        match parent.kind() {
            "impl_item" => {
                if let Some(ty) = parent.child_by_field_name("type")
                    && let Ok(text) = ty.utf8_text(content.as_bytes())
                {
                    let text = text.trim();
                    if !text.is_empty() {
                        return (RustSymbolKind::Method, Some(format!("impl {text}")));
                    }
                }
                return (RustSymbolKind::Method, Some("impl".to_string()));
            }
            "trait_item" => {
                if let Some(name) = parent.child_by_field_name("name")
                    && let Ok(text) = name.utf8_text(content.as_bytes())
                {
                    let text = text.trim();
                    if !text.is_empty() {
                        return (RustSymbolKind::Method, Some(format!("trait {text}")));
                    }
                }
                return (RustSymbolKind::Method, Some("trait".to_string()));
            }
            _ => {}
        }
        cur = parent;
    }
    (RustSymbolKind::Function, None)
}

fn rust_symbol_id(file: &str, name: &str, kind: RustSymbolKind, start_line: u32) -> String {
    let kind = match kind {
        RustSymbolKind::Function => "fn",
        RustSymbolKind::Method => "method",
    };
    format!("rust::{file}::{kind}::{name}::{start_line}")
}

fn capture_index(q: &Query, name: &str) -> Option<u32> {
    q.capture_names()
        .iter()
        .position(|n| *n == name)
        .and_then(|idx| u32::try_from(idx).ok())
}

fn capture_node<'a>(captures: &'a [tree_sitter::QueryCapture<'a>], idx: u32) -> Option<Node<'a>> {
    captures.iter().find(|c| c.index == idx).map(|c| c.node)
}

fn collect_rust_files(
    root: &Path,
    base: &Path,
    out: &mut Vec<String>,
    stats: &mut RustDiscoveryStats,
) {
    if stats.should_abort() {
        return;
    }
    let entries = match fs::read_dir(root) {
        Ok(e) => e,
        Err(_) => return,
    };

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
            collect_rust_files(&path, base, out, stats);
            if stats.truncated {
                return;
            }
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let rel = match path.strip_prefix(base) {
            Ok(rel) => rel,
            Err(_) => continue,
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        stats.record_file(&rel_str);
        if stats.truncated {
            return;
        }
        out.push(rel_str);
    }
}

fn should_ignore_dir(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|name| crate::config::is_ignored_dir(name) || name.starts_with('.'))
        .unwrap_or(false)
}

struct RustDiscoveryStats {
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

impl RustDiscoveryStats {
    fn new(limit: usize, guardrails: AutoDiscoveryGuardrails) -> Self {
        Self {
            total_files: 0,
            limit,
            truncated: false,
            truncated_reason: None,
            ignored_dirs: crate::config::DEFAULT_IGNORED_DIRS
                .iter()
                .map(|s| s.to_string())
                .collect(),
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
        *self.language_counts.entry("Rust".to_string()).or_default() += 1;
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
        top_directories.truncate(8);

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

fn first_dir_component(path: &str) -> Option<String> {
    let first = path.split('/').next().unwrap_or("");
    if first.is_empty() { Some("(root)".to_string()) } else { Some(first.to_string()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_symbol_graph_and_impacts_basic_calls() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join(".gitai/queries/rust")).unwrap();
        std::fs::write(
            root.join(".gitai/queries/rust/symbols.scm"),
            format!("{DEFAULT_RUST_SYMBOLS_QUERY}\n"),
        )
        .unwrap();
        std::fs::write(
            root.join(".gitai/queries/rust/calls.scm"),
            format!("{DEFAULT_RUST_CALLS_QUERY}\n"),
        )
        .unwrap();

        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(
            root.join("src/lib.rs"),
            r#"
pub fn a() { b(); }
pub fn b() {}
"#,
        )
        .unwrap();

        let res = discover_rust_symbol_graph(root, 100, AutoDiscoveryGuardrails::default());
        assert!(!res.summary.truncated);
        assert!(res.warnings.is_empty(), "warnings: {:?}", res.warnings);
        assert!(res.graph.nodes.iter().any(|n| n.name == "a"));
        assert!(res.graph.nodes.iter().any(|n| n.name == "b"));

        let mut edge_pairs = res
            .graph
            .edges
            .iter()
            .map(|e| (e.from.clone(), e.to.clone()))
            .collect::<Vec<_>>();
        edge_pairs.sort();

        let id_a = res
            .graph
            .nodes
            .iter()
            .find(|n| n.name == "a")
            .unwrap()
            .id
            .clone();
        let id_b = res
            .graph
            .nodes
            .iter()
            .find(|n| n.name == "b")
            .unwrap()
            .id
            .clone();
        assert!(edge_pairs.contains(&(id_a, id_b)));
    }

    #[test]
    fn prefers_project_query_pack() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join(".gitai/queries/rust")).unwrap();
        std::fs::write(
            root.join(".gitai/queries/rust/symbols.scm"),
            r#"
; Only index function `a`
(function_item
  name: (identifier) @symbol.name
  (#eq? @symbol.name "a")) @symbol.def
"#,
        )
        .unwrap();
        std::fs::write(
            root.join(".gitai/queries/rust/calls.scm"),
            format!("{DEFAULT_RUST_CALLS_QUERY}\n"),
        )
        .unwrap();

        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(
            root.join("src/lib.rs"),
            r#"
pub fn a() { b(); }
pub fn b() {}
"#,
        )
        .unwrap();

        let res = discover_rust_symbol_graph(root, 100, AutoDiscoveryGuardrails::default());
        assert!(!res.summary.truncated);
        assert!(res.warnings.is_empty(), "warnings: {:?}", res.warnings);
        assert!(res.graph.nodes.iter().any(|n| n.name == "a"));
        assert!(!res.graph.nodes.iter().any(|n| n.name == "b"));
    }

    #[test]
    fn incremental_cache_reuses_unchanged_and_reparses_changed_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src")).unwrap();

        let file = root.join("src/lib.rs");
        std::fs::write(&file, "pub fn a() { b(); }\npub fn b() {}\n").unwrap();

        let res1 = discover_rust_symbol_graph(root, 100, AutoDiscoveryGuardrails::default());
        assert!(!res1.summary.truncated);
        assert_eq!(res1.summary.parsed_files, 1);
        assert!(cache_path(root).exists());

        let res2 = discover_rust_symbol_graph(root, 100, AutoDiscoveryGuardrails::default());
        assert!(!res2.summary.truncated);
        assert_eq!(res2.summary.parsed_files, 0);

        std::fs::write(&file, "pub fn a() { c(); }\npub fn b() {}\npub fn c() {}\n").unwrap();
        let res3 = discover_rust_symbol_graph(root, 100, AutoDiscoveryGuardrails::default());
        assert!(!res3.summary.truncated);
        assert_eq!(res3.summary.parsed_files, 1);

        let id_a = res3
            .graph
            .nodes
            .iter()
            .find(|n| n.name == "a")
            .unwrap()
            .id
            .clone();
        let id_b = res3
            .graph
            .nodes
            .iter()
            .find(|n| n.name == "b")
            .unwrap()
            .id
            .clone();
        let id_c = res3
            .graph
            .nodes
            .iter()
            .find(|n| n.name == "c")
            .unwrap()
            .id
            .clone();

        assert!(
            res3.graph
                .edges
                .iter()
                .any(|e| e.from == id_a && e.to == id_c)
        );
        assert!(
            !res3
                .graph
                .edges
                .iter()
                .any(|e| e.from == id_a && e.to == id_b)
        );
    }
}
