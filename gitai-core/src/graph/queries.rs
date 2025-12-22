use std::path::{Path, PathBuf};

pub const QUERIES_DIR_ENV: &str = "GITAI_QUERIES_DIR";

pub fn read_query(root: &Path, lang: &str, file: &str) -> Option<String> {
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

fn candidate_query_dirs(root: &Path) -> Vec<PathBuf> {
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
    if let Some(mut dir) = dirs::cache_dir() {
        dir.push("gitai");
        dir.push("queries");
        out.push(dir);
    }

    out
}
