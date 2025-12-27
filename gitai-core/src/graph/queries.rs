use std::path::{Path, PathBuf};

pub const QUERIES_DIR_ENV: &str = "GITAI_QUERIES_DIR";

pub trait QuerySource: Send + Sync {
    fn read_query(&self, root: &Path, lang: &str, file: &str) -> Option<String>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NoIoQuerySource;

impl QuerySource for NoIoQuerySource {
    fn read_query(&self, _root: &Path, _lang: &str, _file: &str) -> Option<String> {
        None
    }
}

pub fn candidate_query_dirs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();

    // 1) Project-scoped query pack: <root>/.gitai/queries/<lang>/*.scm
    out.push(root.join(".gitai").join("queries"));

    // 2) Explicit override dir: $GITAI_QUERIES_DIR/<lang>/*.scm
    if let Ok(v) = std::env::var(QUERIES_DIR_ENV) {
        let v = v.trim();
        if !v.is_empty() {
            out.push(PathBuf::from(v));
        }
    }

    // 3) User cache: ~/.cache/gitai/queries/<lang>/*.scm (platform dependent)
    if let Some(mut dir) = default_cache_dir() {
        dir.push("gitai");
        dir.push("queries");
        out.push(dir);
    }

    out
}

fn default_cache_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    }

    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library").join("Caches"))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(v) = std::env::var("XDG_CACHE_HOME") {
            let v = v.trim();
            if !v.is_empty() {
                return Some(PathBuf::from(v));
            }
        }

        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache"))
    }
}
