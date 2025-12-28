use gitai_core::graph::queries::{QUERIES_DIR_ENV, QuerySource};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Default)]
pub struct FsQuerySource;

impl FsQuerySource {
    pub fn new() -> Self {
        Self
    }
}

impl QuerySource for FsQuerySource {
    fn read_query(&self, root: &Path, lang: &str, file: &str) -> Option<String> {
        for dir in candidate_query_dirs(root) {
            let path = dir.join(lang).join(file);
            if let Ok(content) = std::fs::read_to_string(&path)
                && !content.trim().is_empty()
            {
                return Some(content);
            }
        }
        None
    }
}

pub fn read_query(root: &Path, lang: &str, file: &str) -> Option<String> {
    FsQuerySource.read_query(root, lang, file)
}

pub fn candidate_query_dirs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();

    out.push(root.join(".gitai").join("queries"));

    if let Ok(v) = std::env::var(QUERIES_DIR_ENV) {
        let v = v.trim();
        if !v.is_empty() {
            out.push(PathBuf::from(v));
        }
    }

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
