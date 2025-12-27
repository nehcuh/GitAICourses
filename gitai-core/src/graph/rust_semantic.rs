use crate::graph::SourceEdge;
use crate::graph::discovery::DiscoverySummary;
use crate::graph::queries::QuerySource;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use tree_sitter::{Node, Parser, Query, QueryCursor, StreamingIterator};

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
pub struct SymbolDef {
    pub id: String,
    pub name: String,
    pub kind: RustSymbolKind,
    pub file: String,
    pub span: FileSpan,
    pub container: Option<String>,
    pub start_byte: usize,
    pub end_byte: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallSite {
    pub caller_id: String,
    pub caller_file: String,
    pub callee_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedRustFile {
    pub file: String,
    pub defs: Vec<SymbolDef>,
    pub calls: Vec<CallSite>,
}

fn fnv1a64_update(mut hash: u64, bytes: &[u8]) -> u64 {
    const FNV_PRIME: u64 = 0x100000001b3;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

pub fn queries_fingerprint(symbols_src: &str, calls_src: &str) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf29ce484222325;
    let hash = fnv1a64_update(FNV_OFFSET, symbols_src.as_bytes());
    let hash = fnv1a64_update(hash, &[0]);
    fnv1a64_update(hash, calls_src.as_bytes())
}

pub fn compile_rust_queries(
    root: &Path,
    warnings: &mut Vec<String>,
    query_source: &dyn QuerySource,
) -> Result<(Query, Query, u64), String> {
    let lang = tree_sitter_rust::LANGUAGE;

    let symbols_src_candidate = query_source
        .read_query(root, "rust", "symbols.scm")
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

    let calls_src_candidate = query_source
        .read_query(root, "rust", "calls.scm")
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

pub fn extract_defs_and_calls(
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

pub fn build_rust_symbol_graph(
    files: &[ParsedRustFile],
    max_edges: usize,
) -> (RustSymbolGraph, Vec<String>) {
    let mut warnings = Vec::new();

    let mut nodes = files
        .iter()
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

    let by_name = build_name_index(files.iter().flat_map(|f| f.defs.iter()));
    let by_file_and_name = build_file_name_index(files.iter().flat_map(|f| f.defs.iter()));

    let mut edge_set = HashSet::<(String, String)>::new();
    let mut edges = Vec::new();
    'calls: for call in files.iter().flat_map(|f| f.calls.iter()) {
        let Some(targets) = resolve_call_targets(call, &by_file_and_name, &by_name) else {
            continue;
        };
        for to in targets {
            let key = (call.caller_id.clone(), to.clone());
            if edge_set.insert(key.clone()) {
                edges.push(SourceEdge { from: key.0, to: key.1 });
            }
        }
        if edges.len() > max_edges {
            warnings.push(format!(
                "edge limit reached ({limit}), truncating edges output",
                limit = max_edges
            ));
            edges.truncate(max_edges);
            break 'calls;
        }
    }

    (RustSymbolGraph { nodes, edges }, warnings)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::discovery::DiscoverySummary;
    use crate::graph::queries::NoIoQuerySource;

    fn empty_summary() -> DiscoverySummary {
        DiscoverySummary { total_files: 0, ..DiscoverySummary::default() }
    }

    #[test]
    fn builds_symbol_graph_and_impacts_basic_calls_in_memory() {
        let mut warnings = Vec::new();
        let (symbols_query, calls_query, _fp) =
            compile_rust_queries(Path::new("."), &mut warnings, &NoIoQuerySource).unwrap();
        assert!(warnings.is_empty());

        let (defs, calls) = extract_defs_and_calls(
            "src/lib.rs",
            "pub fn a() { b(); }\npub fn b() {}\n",
            &symbols_query,
            &calls_query,
        )
        .unwrap();

        let files = vec![ParsedRustFile { file: "src/lib.rs".to_string(), defs, calls }];
        let (graph, warnings) = build_rust_symbol_graph(&files, 100_000);
        assert!(warnings.is_empty(), "warnings: {warnings:?}");
        assert!(graph.nodes.iter().any(|n| n.name == "a"));
        assert!(graph.nodes.iter().any(|n| n.name == "b"));

        let id_a = graph
            .nodes
            .iter()
            .find(|n| n.name == "a")
            .unwrap()
            .id
            .clone();
        let id_b = graph
            .nodes
            .iter()
            .find(|n| n.name == "b")
            .unwrap()
            .id
            .clone();
        assert!(graph.edges.iter().any(|e| e.from == id_a && e.to == id_b));

        let _result =
            RustSymbolDiscoveryResult { graph, summary: empty_summary(), warnings: Vec::new() };
    }

    #[test]
    fn prefers_query_source_over_default() {
        #[derive(Clone, Copy)]
        struct TestQuerySource;

        impl QuerySource for TestQuerySource {
            fn read_query(&self, _root: &Path, lang: &str, file: &str) -> Option<String> {
                if lang == "rust" && file == "symbols.scm" {
                    return Some(
                        r#"
; Only index function `a`
(function_item
  name: (identifier) @symbol.name
  (#eq? @symbol.name "a")) @symbol.def
"#
                        .to_string(),
                    );
                }
                None
            }
        }

        let mut warnings = Vec::new();
        let (symbols_query, calls_query, _fp) =
            compile_rust_queries(Path::new("."), &mut warnings, &TestQuerySource).unwrap();
        assert!(warnings.is_empty());

        let (defs, calls) = extract_defs_and_calls(
            "src/lib.rs",
            "pub fn a() { b(); }\npub fn b() {}\n",
            &symbols_query,
            &calls_query,
        )
        .unwrap();

        let names: Vec<String> = defs.iter().map(|d| d.name.clone()).collect();
        assert_eq!(names, vec!["a".to_string()]);

        let files = vec![ParsedRustFile { file: "src/lib.rs".to_string(), defs, calls }];
        let (graph, _warnings) = build_rust_symbol_graph(&files, 100_000);
        assert!(graph.nodes.iter().any(|n| n.name == "a"));
        assert!(!graph.nodes.iter().any(|n| n.name == "b"));
    }
}
