use gitai_core::graph::ast_parser::AstParser;
use gitai_core::graph::discovery::{AutoDiscoveryGuardrails, DiscoverySummary};
use gitai_core::graph::symbol_graph::SymbolGraphV1;
use gitai_core::{ImpactResult, SourceGraph, build_analyzer};
use gitai_io::discovery::DiscoveryEngine;
use gitai_io::queries::FsQuerySource;
use gitai_io::rust_semantic::discover_rust_symbol_graph;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

const DEFAULT_AUTO_DISCOVERY_LIMIT: usize = 400;
const TOP_DIR_LIMIT: usize = 8;
const MAX_LIST_ITEMS: usize = 12;
const MAX_SUMMARY_TARGETS: usize = 20;
const DEFAULT_AUTO_MAX_FILE_BYTES: u64 = 512 * 1024;
const DEFAULT_AUTO_MAX_TOTAL_BYTES: u64 = 16 * 1024 * 1024;
const DEFAULT_AUTO_MAX_PARSE_MS: u64 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Granularity {
    File,
    Symbol,
}

impl Granularity {
    fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Symbol => "symbol",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ArchitectureError {
    #[error("invalid params: {0}")]
    InvalidParams(String),
    #[error("internal error: {0}")]
    Internal(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchitectureSummaryOutput {
    pub summary: String,
    pub payload: Value,
}

#[derive(Debug, Clone)]
struct SummaryContext {
    target: String,
    granularity: String,
    root: Option<String>,
    auto: bool,
    changed_files: Vec<String>,
    include_git_changes: bool,
}

pub async fn run_architecture_summary(
    root: &Path,
    target: &str,
    changed_files: &[String],
    include_git_changes: bool,
    granularity: Granularity,
) -> Result<ArchitectureSummaryOutput, ArchitectureError> {
    let target = target.trim().to_string();
    if target.is_empty() {
        return Err(ArchitectureError::InvalidParams("target must be non-empty".to_string()));
    }

    let root_str = root.to_string_lossy().to_string();
    if !root.is_dir() {
        return Err(ArchitectureError::InvalidParams(format!(
            "root must be an existing directory: {root_str}"
        )));
    }

    let mut git_changes_opt = None;
    if changed_files.is_empty() && include_git_changes {
        git_changes_opt = gitai_io::git::discover_git_changes(&root_str).await.ok();
    }

    let ctx = SummaryContext {
        target: target.clone(),
        granularity: granularity.as_str().to_string(),
        root: Some(root_str.clone()),
        auto: true,
        changed_files: changed_files.to_vec(),
        include_git_changes,
    };

    let root_owned = root_str.clone();
    let target_owned = target.clone();

    tokio::task::spawn_blocking(move || {
        let guardrails = AutoDiscoveryGuardrails {
            max_file_bytes: DEFAULT_AUTO_MAX_FILE_BYTES.min(DEFAULT_AUTO_MAX_TOTAL_BYTES),
            max_total_bytes: DEFAULT_AUTO_MAX_TOTAL_BYTES,
            max_parse: Duration::from_millis(DEFAULT_AUTO_MAX_PARSE_MS),
        };

        let mut graph = SourceGraph::new();
        let (auto_files, auto_summary, auto_warnings, symbol_graph) = match granularity {
            Granularity::Symbol => {
                let discovered = discover_rust_symbol_graph(
                    Path::new(&root_owned),
                    DEFAULT_AUTO_DISCOVERY_LIMIT,
                    guardrails,
                );
                let symbol_graph = Some(SymbolGraphV1::from_rust_nodes(discovered.graph.nodes));
                for e in discovered.graph.edges {
                    graph.add_edge(e.from, e.to);
                }
                (Vec::new(), Some(discovered.summary), discovered.warnings, symbol_graph)
            }
            Granularity::File => {
                let mut engine = DiscoveryEngine::new(DEFAULT_AUTO_DISCOVERY_LIMIT, guardrails);
                engine.register_parser(std::sync::Arc::new(AstParser::with_query_source(
                    std::sync::Arc::new(FsQuerySource::new()),
                )));
                let discovery = engine.discover(&root_owned);
                for f in &discovery.files {
                    for dep in &f.deps {
                        graph.add_edge(&f.file, dep);
                    }
                }
                (discovery.files, Some(discovery.summary), Vec::new(), None)
            }
        };

        let analyzer = build_analyzer(&graph);

        let mut targets: Vec<String> = ctx.changed_files.clone();
        let mut used_git_changes = false;
        if targets.is_empty() && ctx.include_git_changes {
            targets = git_changes_opt.unwrap_or_default();
            used_git_changes = !targets.is_empty();
        }
        targets.push(target_owned.clone());

        let mut seen = HashSet::new();
        let mut impacts_file = Vec::new();
        let mut impacts_symbol: Option<Vec<SymbolImpact>> = None;

        if granularity == Granularity::Symbol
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

        let summary_base = if let Some(sym) = impacts_symbol.as_ref() {
            format_symbol_architecture_summary(
                &ctx,
                used_git_changes,
                sym,
                auto_summary.as_ref(),
                &auto_warnings,
            )
        } else {
            format_architecture_summary(
                &ctx,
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
            "target": ctx.target,
            "granularity": ctx.granularity,
            "impacts": impacts_value,
            "auto_files": auto_files,
            "auto_summary": auto_summary,
            "symbol_graph": symbol_graph,
            "auto_warnings": auto_warnings,
            "summary": summary_base,
        });

        Ok::<_, ArchitectureError>(ArchitectureSummaryOutput {
            summary: format!("{summary_base}\n\n原始 JSON 已作为第二段输出。"),
            payload,
        })
    })
    .await
    .map_err(|e| ArchitectureError::Internal(e.to_string()))?
}

fn format_architecture_summary(
    ctx: &SummaryContext,
    used_git_changes: bool,
    impacts: &[ImpactResult],
    auto_summary: Option<&DiscoverySummary>,
) -> String {
    let mut lines = Vec::new();
    lines.push("架构影响分析（architecture_summary）".to_string());
    lines.push(format!("目标: {}", ctx.target));
    lines.push(format!("粒度: {}", ctx.granularity));
    if let Some(root) = ctx.root.as_deref() {
        lines.push(format!("root: {root}"));
    }
    lines.push(format!("自动发现: {}", if ctx.auto { "开启" } else { "关闭" }));

    if used_git_changes {
        lines.push("变更来源: git status".to_string());
    } else if !ctx.changed_files.is_empty() {
        lines.push(format!("变更来源: 参数 changed_files（{} 个）", ctx.changed_files.len()));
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
    ctx: &SummaryContext,
    used_git_changes: bool,
    impacts: &[SymbolImpact],
    auto_summary: Option<&DiscoverySummary>,
    auto_warnings: &[String],
) -> String {
    let mut lines = Vec::new();
    lines.push("架构影响分析（architecture_summary）".to_string());
    lines.push(format!("目标: {}", ctx.target));
    lines.push("粒度: symbol (Rust)".to_string());
    if let Some(root) = ctx.root.as_deref() {
        lines.push(format!("root: {root}"));
    }
    lines.push(format!("自动发现: {}", if ctx.auto { "开启" } else { "关闭" }));

    if used_git_changes {
        lines.push("变更来源: git status".to_string());
    } else if !ctx.changed_files.is_empty() {
        lines.push(format!("变更来源: 参数 changed_files（{} 个）", ctx.changed_files.len()));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_edges_produce_stable_impacts_shape() {
        let mut graph = SourceGraph::new();
        graph.add_edge("a", "b");
        graph.add_edge("b", "c");
        let analyzer = build_analyzer(&graph);

        let impact = analyzer.impact("b").unwrap();
        assert_eq!(impact.target, "b");
        assert!(impact.upstream.contains(&"a".to_string()));
        assert!(impact.downstream.contains(&"c".to_string()));
    }

    #[tokio::test]
    async fn auto_mode_runs_on_tiny_fixture_dir() {
        let root = Path::new("target/gitai_services_arch_fixture");
        let _ = std::fs::remove_dir_all(root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname=\"arch_fixture\"\nversion=\"0.1.0\"\nedition=\"2024\"\n",
        )
        .unwrap();
        std::fs::write(root.join("src/lib.rs"), "pub fn foo() {}\n").unwrap();

        let changed = vec!["src/lib.rs".to_string()];
        let out = run_architecture_summary(root, "src/lib.rs", &changed, false, Granularity::File)
            .await
            .unwrap();

        assert_eq!(out.payload.get("granularity").and_then(Value::as_str), Some("file"));
        assert!(out.payload.get("auto_summary").is_some());
    }
}
