use std::path::Path;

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
