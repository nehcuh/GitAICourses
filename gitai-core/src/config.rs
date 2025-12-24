/// Default ignored directories for discovery.
pub const DEFAULT_IGNORED_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "dist",
    "build",
    "vendor",
    ".venv",
    "__pycache__",
    ".idea",
    ".vscode",
];

/// Default scannable file extensions.
pub const DEFAULT_SCANNABLE_EXTS: &[&str] = &[
    "rs", "py", "js", "ts", "jsx", "tsx", "go", "java", "c", "cpp", "h", "hpp", "sh", "sql",
    "toml", "yaml", "yml", "json", "md", "txt",
];

pub fn is_ignored_dir(name: &str) -> bool {
    DEFAULT_IGNORED_DIRS.contains(&name)
}

pub fn is_scannable_ext(ext: &str) -> bool {
    DEFAULT_SCANNABLE_EXTS.contains(&ext)
}
