use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::fs;
use serde::{Deserialize, Serialize};

use crate::graph::parser::LanguageParser;

const TOP_DIR_LIMIT: usize = 8;
const DEFAULT_MAX_FILE_BYTES: u64 = 512 * 1024;
const DEFAULT_MAX_TOTAL_BYTES: u64 = 16 * 1024 * 1024;
const DEFAULT_MAX_PARSE_MS: u64 = 5_000;
const IGNORED_DIRS: &[&str] = &[
    ".git", "target", ".venv", "venv", ".direnv", "node_modules", "dist", "build", ".mypy_cache",
    ".pytest_cache", "__pycache__",
];

const DEFAULT_GIT_STATUS_TIMEOUT_MS: u64 = 3_000;
const GIT_STATUS_TIMEOUT_ENV: &str = "GITAI_GIT_STATUS_TIMEOUT_MS";
const COMMAND_POLL_INTERVAL_MS: u64 = 10;

pub fn discover_git_changes(root: &str) -> Vec<String> {
    let root_path = PathBuf::from(root);
    let mut cmd = std::process::Command::new("git");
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

fn git_status_timeout() -> Duration {
    let ms = std::env::var(GIT_STATUS_TIMEOUT_ENV)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&ms| ms > 0)
        .unwrap_or(DEFAULT_GIT_STATUS_TIMEOUT_MS);
    Duration::from_millis(ms)
}

fn output_with_timeout(
    cmd: &mut std::process::Command,
    timeout: Duration,
) -> std::io::Result<std::process::Output> {
    use std::process::Stdio;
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

#[derive(Serialize, Clone, Default)]
pub struct DiscoverySummary {
    pub total_files: usize,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated_reason: Option<String>,
    pub limit: usize,
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
    pub max_parse_ms: u64,
    pub parsed_files: usize,
    pub skipped_large_files: usize,
    pub total_bytes: u64,
    pub elapsed_ms: u64,
    pub ignored_dirs: Vec<String>,
    pub languages: Vec<LangCount>,
    pub top_directories: Vec<DirCount>,
}

#[derive(Serialize, Clone, Default)]
pub struct DirCount {
    pub name: String,
    pub count: usize,
}

#[derive(Serialize, Clone, Default)]
pub struct LangCount {
    pub language: String,
    pub count: usize,
}

#[derive(Clone)]
pub struct DiscoveryResult {
    pub files: Vec<FileDeps>,
    pub summary: DiscoverySummary,
}

impl DiscoveryResult {
    pub fn empty_with_summary(summary: DiscoverySummary) -> Self {
        Self { files: Vec::new(), summary }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct FileDeps {
    pub file: String,
    pub deps: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct AutoDiscoveryGuardrails {
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
    pub max_parse: Duration,
}

impl Default for AutoDiscoveryGuardrails {
    fn default() -> Self {
        Self {
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            max_total_bytes: DEFAULT_MAX_TOTAL_BYTES,
            max_parse: Duration::from_millis(DEFAULT_MAX_PARSE_MS),
        }
    }
}

pub struct DiscoveryEngine {
    parsers: HashMap<String, Arc<dyn LanguageParser>>,
    limit: usize,
    guardrails: AutoDiscoveryGuardrails,
}

impl DiscoveryEngine {
    pub fn new(limit: usize, guardrails: AutoDiscoveryGuardrails) -> Self {
        Self {
            parsers: HashMap::new(),
            limit,
            guardrails,
        }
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

        let mut known_files = std::collections::HashSet::new();
        for f in &files {
            known_files.insert(f.replace('\\', "/"));
        }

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

            let ext = Path::new(&file).extension().and_then(|e| e.to_str()).unwrap_or("");
            if let Some(parser) = self.parsers.get(ext) {
                let deps = parser.parse_imports(&root_path, Path::new(&file), &content, &known_files);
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
            } else if file_type.is_file() {
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    if parsers.contains_key(ext) {
                        if let Ok(rel) = path.strip_prefix(base) {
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
        }
    }
}

fn should_ignore_dir(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|name| IGNORED_DIRS.contains(&name) || name.starts_with('.'))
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
