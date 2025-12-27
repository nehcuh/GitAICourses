use crate::queries::FsQuerySource;
use gitai_core::graph::discovery::{
    AutoDiscoveryGuardrails, DirCount, DiscoverySummary, LangCount,
};
use gitai_core::graph::rust_semantic::{
    CallSite, ParsedRustFile, RustSymbolDiscoveryResult, RustSymbolGraph, SymbolDef,
    build_rust_symbol_graph, compile_rust_queries, extract_defs_and_calls,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};

const DEFAULT_MAX_SYMBOLS: usize = 20_000;
const DEFAULT_MAX_EDGES: usize = 100_000;
const CACHE_VERSION: u32 = 1;
const CACHE_FILE_NAME: &str = "rust_symbol_graph_v1.json";
const TOP_DIR_LIMIT: usize = 8;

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
    let query_source = FsQuerySource::new();
    let (symbols_query, calls_query, fp) =
        match compile_rust_queries(root, &mut warnings, &query_source) {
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

    let parsed_files = cache
        .files
        .iter()
        .map(|(file, entry)| ParsedRustFile {
            file: file.clone(),
            defs: entry.defs.clone(),
            calls: entry.calls.clone(),
        })
        .collect::<Vec<_>>();

    let (graph, build_warnings) = build_rust_symbol_graph(&parsed_files, DEFAULT_MAX_EDGES);
    warnings.extend(build_warnings);

    RustSymbolDiscoveryResult { graph, summary, warnings }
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
        .map(|name| gitai_core::config::is_ignored_dir(name) || name.starts_with('.'))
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
            ignored_dirs: gitai_core::config::DEFAULT_IGNORED_DIRS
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

fn first_dir_component(path: &str) -> Option<String> {
    let first = path.split('/').next().unwrap_or("");
    if first.is_empty() { Some("(root)".to_string()) } else { Some(first.to_string()) }
}
