use gitai_core::graph::discovery::{
    AutoDiscoveryGuardrails, DirCount, DiscoveryResult, DiscoverySummary, FileDeps, LangCount,
};
use gitai_core::graph::parser::LanguageParser;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

const TOP_DIR_LIMIT: usize = 8;

pub struct DiscoveryEngine {
    parsers: HashMap<String, Arc<dyn LanguageParser>>,
    limit: usize,
    guardrails: AutoDiscoveryGuardrails,
}

impl DiscoveryEngine {
    pub fn new(limit: usize, guardrails: AutoDiscoveryGuardrails) -> Self {
        Self { parsers: HashMap::new(), limit, guardrails }
    }

    pub fn register_parser(&mut self, parser: Arc<dyn LanguageParser>) {
        for ext in parser.extensions() {
            self.parsers.insert(ext.to_string(), parser.clone());
        }
    }

    pub fn discover(&self, root: &str) -> DiscoveryResult {
        let root_path = PathBuf::from(root);
        let mut files = Vec::new();
        let mut stats = DiscoveryStats::new(self.limit, self.guardrails);

        collect_source_files(&root_path, &mut files, &root_path, &mut stats, &self.parsers);

        if stats.truncated {
            return DiscoveryResult::empty_with_summary(stats.into_summary());
        }

        let known_files: HashSet<String> = files.iter().map(|f| f.replace('\\', "/")).collect();
        let mut file_dep_map = Vec::new();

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

            let ext = Path::new(&file)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("");
            if let Some(parser) = self.parsers.get(ext) {
                let deps =
                    parser.parse_imports(&root_path, Path::new(&file), &content, &known_files);
                file_dep_map.push(FileDeps { file: file.clone(), deps });
            }
        }

        let summary = stats.into_summary();
        if summary.truncated {
            return DiscoveryResult::empty_with_summary(summary);
        }

        DiscoveryResult { files: file_dep_map, summary }
    }
}

fn collect_source_files(
    root: &Path,
    out: &mut Vec<String>,
    base: &Path,
    stats: &mut DiscoveryStats,
    parsers: &HashMap<String, Arc<dyn LanguageParser>>,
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
                collect_source_files(&path, out, base, stats, parsers);
                if stats.truncated {
                    return;
                }
            } else if file_type.is_file()
                && let Some(ext) = path.extension().and_then(|e| e.to_str())
                && parsers.contains_key(ext)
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

fn should_ignore_dir(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|name| gitai_core::config::is_ignored_dir(name) || name.starts_with('.'))
        .unwrap_or(false)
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

fn language_from_ext(path: &str) -> Option<&'static str> {
    Path::new(path)
        .extension()
        .and_then(|ext| match ext.to_str()? {
            "rs" => Some("Rust"),
            "ts" | "tsx" => Some("TypeScript"),
            "js" | "jsx" => Some("JavaScript"),
            "py" => Some("Python"),
            "java" => Some("Java"),
            "go" => Some("Go"),
            _ => None,
        })
}

fn first_dir_component(path: &str) -> Option<String> {
    let first = path.split('/').next().unwrap_or("");
    if first.is_empty() { Some("(root)".to_string()) } else { Some(first.to_string()) }
}
