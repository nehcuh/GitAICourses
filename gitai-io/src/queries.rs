use gitai_core::graph::queries::{QuerySource, candidate_query_dirs};
use std::path::Path;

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
