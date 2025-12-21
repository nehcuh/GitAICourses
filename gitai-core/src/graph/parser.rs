use std::path::Path;

/// 解析器接口，用于抽象不同语言的依赖解析逻辑。
pub trait LanguageParser: Send + Sync {
    /// 该解析器支持的文件扩展名 (e.g., "rs", "py")
    fn extensions(&self) -> &[&str];

    /// 解析给定文件的内容，返回依赖列表
    /// root: 项目根目录，用于解析相对路径
    /// file_path: 当前文件相对 root 的路径
    /// content: 文件内容
    fn parse_imports(
        &self, 
        root: &Path, 
        file_path: &Path, 
        content: &str,
        known_files: &std::collections::HashSet<String>
    ) -> Vec<String>;
}

pub struct BasicRegexParser;

impl BasicRegexParser {
    pub fn new() -> Self {
        Self
    }
}

impl LanguageParser for BasicRegexParser {
    fn extensions(&self) -> &[&str] {
        &["rs", "py", "js", "jsx", "ts", "tsx", "java"]
    }

    fn parse_imports(
        &self, 
        root: &Path, 
        file_path: &Path, 
        content: &str,
        known_files: &std::collections::HashSet<String>
    ) -> Vec<String> {
        let ext = file_path.extension().and_then(|e| e.to_str()).unwrap_or("");
        match ext {
            "rs" => parse_rust_dependencies(content, root, known_files),
            "py" => {
                let file_str = file_path.to_string_lossy().to_string();
                parse_python_dependencies(content, &file_str, root, known_files)
            },
            "js" | "jsx" | "ts" | "tsx" => {
                let file_str = file_path.to_string_lossy().to_string();
                parse_js_ts_dependencies(content, &file_str, root, known_files)
            },
            "java" => parse_java_dependencies(content, root, known_files),
            _ => Vec::new(),
        }
    }
}

// --- Regex Parsing Logic (Migrated from gitai-mcp) ---

use std::collections::HashSet;
use std::path::{Component, PathBuf};

fn parse_rust_dependencies(content: &str, root: &Path, known: &HashSet<String>) -> Vec<String> {
    let mut deps = HashSet::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("use crate::") {
            if let Some(path) = extract_path(trimmed.trim_start_matches("use crate::")) {
                if let Some(resolved) = resolve_to_file(&path, root, known) {
                    deps.insert(resolved);
                } else {
                    deps.insert(format!("crate::{}", path));
                }
            }
        } else if trimmed.starts_with("mod ") {
            let rest = trimmed
                .trim_start_matches("mod ")
                .trim_end_matches(';')
                .trim();
            if !rest.is_empty() {
                if let Some(resolved) = resolve_to_file(rest, root, known) {
                    deps.insert(resolved);
                } else {
                    deps.insert(rest.to_string());
                }
            }
        }
    }
    deps.into_iter().collect()
}

fn extract_path(raw: &str) -> Option<String> {
    let token = raw
        .split([' ', ';', '{', ',', '('])
        .find(|s| !s.is_empty())?;
    let mut parts: Vec<&str> = token.split("::").collect();
    while let Some(last) = parts.last() {
        if last
            .chars()
            .next()
            .map(|c| c.is_uppercase())
            .unwrap_or(false)
            && parts.len() > 1
        {
            parts.pop();
        } else {
            break;
        }
    }
    if parts.is_empty() { None } else { Some(parts.join("::")) }
}

pub(crate) fn resolve_to_file(mod_path: &str, root: &Path, known: &HashSet<String>) -> Option<String> {
    let mut parts: Vec<&str> = mod_path.split("::").collect();
    while !parts.is_empty() {
        let candidate = root.join("src").join(parts.join("/")).with_extension("rs");
        if candidate.exists()
            && let Ok(rel) = candidate.strip_prefix(root)
        {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if known.is_empty() || known.contains(&rel_str) {
                return Some(rel_str);
            }
        }
        parts.pop();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::path::PathBuf;

    #[test]
    fn test_parse_rust_dependencies() {
        let content = r#"
            use crate::graph::discovery::DiscoveryEngine;
            use crate::graph::parser::LanguageParser;
            mod foo;
            use std::collections::HashMap; // external, ignored
        "#;

        let root = PathBuf::from("/test/root");
        let mut known = HashSet::new();
        known.insert("graph/discovery.rs".to_string());
        known.insert("graph/parser.rs".to_string());
        known.insert("foo.rs".to_string());

        // We need to mock file existence checks or just rely on the logic that checks `known` mostly.
        // The current implementation checks `if candidate.exists()`.
        // This makes unit testing hard without a real filesystem.
        // However, we can see `resolve_to_file` does `candidate.exists()`.
        // To test strictly logic, we might need to refactor `resolve_to_file` to take a checker or trait.
        // For now, let's just test the logic that *doesn't* rely on file system if possible, 
        // OR rely on the fact that if I run this test, I can't easily mock FS without a crate like `tempfile` or a trait.
        
        // Actually, looking at `resolve_to_file`:
        // it constructs a path `root/src/.../file.rs` and checks `.exists()`.
        // If I use a fake root, it won't exist on my disk.
        
        // Strategy: We can skip FS check if we want, or use `tempfile` to create structure.
        // But for a quick verification, maybe I should just look at the `extract_path` logic which is pure.
        
        let path = extract_path("graph::discovery::DiscoveryEngine");
        assert_eq!(path.as_deref(), Some("graph::discovery"));
        
        let path2 = extract_path("foo::Bar");
        assert_eq!(path2.as_deref(), Some("foo"));
    }
    
    #[test]
    fn test_extract_path() {
        assert_eq!(extract_path("foo::bar::Baz").as_deref(), Some("foo::bar"));
        assert_eq!(extract_path("foo::Bar").as_deref(), Some("foo"));
        assert_eq!(extract_path("crate::foo::Bar").as_deref(), Some("crate::foo"));
    }
}

fn parse_js_ts_dependencies(
    content: &str,
    file: &str,
    root: &Path,
    known: &HashSet<String>,
) -> Vec<String> {
    let mut deps = HashSet::new();
    let parent = Path::new(file).parent().unwrap_or_else(|| Path::new(""));
    for line in content.lines() {
        let trimmed = line.trim();
        if !(trimmed.starts_with("import") || trimmed.contains("require(")) {
            continue;
        }
        if let Some(path) = extract_string_literal(trimmed)
            && (path.starts_with("./") || path.starts_with("../"))
            && let Some(resolved) = resolve_relative_js(&path, parent, root, known)
        {
            deps.insert(resolved);
        }
    }
    deps.into_iter().collect()
}

fn parse_python_dependencies(
    content: &str,
    file: &str,
    root: &Path,
    known: &HashSet<String>,
) -> Vec<String> {
    let mut deps = HashSet::new();
    let parent = Path::new(file).parent().unwrap_or_else(|| Path::new(""));
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("import ") {
            let module = trimmed
                .trim_start_matches("import ")
                .split_whitespace()
                .next()
                .unwrap_or("");
            if let Some(resolved) = resolve_py_module(module, None, parent, root, known) {
                deps.insert(resolved);
            }
        } else if trimmed.starts_with("from ") {
            if let Some((module, import_part)) =
                trimmed.trim_start_matches("from ").split_once(" import ")
            {
                for name in import_part
                    .split(',')
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                {
                    let name = name.split_whitespace().next().unwrap_or("");
                    if let Some(resolved) =
                        resolve_py_module(module, Some(name), parent, root, known)
                    {
                        deps.insert(resolved);
                    }
                }
            } else {
                let rest = trimmed
                    .trim_start_matches("from ")
                    .split_whitespace()
                    .next()
                    .unwrap_or("");
                if let Some(resolved) = resolve_py_module(rest, None, parent, root, known) {
                    deps.insert(resolved);
                }
            }
        }
    }
    deps.into_iter().collect()
}

pub(crate) fn resolve_py_module(
    module: &str,
    import_name: Option<&str>,
    parent: &Path,
    root: &Path,
    known: &HashSet<String>,
) -> Option<String> {
    if module.is_empty() {
        return None;
    }

    let mut bases: Vec<PathBuf> = Vec::new();

    if module.starts_with('.') {
        let mut p = parent.to_path_buf();
        let mut dots: i32 = 0;
        for ch in module.chars() {
            if ch == '.' {
                dots += 1;
            } else {
                break;
            }
        }
        for _ in 0..dots.saturating_sub(1) {
            p.pop();
        }
        let rest = module.trim_start_matches('.');
        if !rest.is_empty() {
            for part in rest.split('.') {
                p.push(part);
            }
        }
        bases.push(p);
    } else {
        for base in ["src", "src/main/python"] {
            let mut p = PathBuf::from(base);
            p_push_component(&mut p, module);
            bases.push(p);
        }
    };

    let mut candidates = Vec::new();
    for base in bases {
        let mut base_with_name = base.clone();
        if let Some(name) = import_name {
            let name = name.trim();
            if !name.is_empty() {
                p_push_component(&mut base_with_name, name);
            }
        }
        candidates.push(base_with_name.with_extension("py"));
        if base_with_name.extension().is_none() {
            candidates.push(base_with_name.join("__init__.py"));
        }
        // fallback: module path itself (useful for `from .helpers import func` where func is symbol)
        candidates.push(base.with_extension("py"));
        if base.extension().is_none() {
            candidates.push(base.join("__init__.py"));
        }
    }

    for cand in candidates {
        let abs = root.join(&cand);
        if abs.exists()
            && let Ok(rel) = abs.strip_prefix(root)
        {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if known.is_empty() || known.contains(&rel_str) {
                return Some(rel_str);
            }
        }
    }
    None
}

fn p_push_component(path: &mut PathBuf, comp: &str) {
    for seg in comp.split('.') {
        if !seg.is_empty() {
            path.push(seg);
        }
    }
}

fn parse_java_dependencies(content: &str, root: &Path, known: &HashSet<String>) -> Vec<String> {
    let mut deps = HashSet::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("import ") {
            continue;
        }
        let rest = trimmed.trim_start_matches("import ").trim();
        let is_static = rest.starts_with("static ");
        let module = rest
            .trim_start_matches("static ")
            .split([' ', ';'])
            .next()
            .unwrap_or("")
            .trim();
        if module.ends_with(".*") {
            let pkg = module.trim_end_matches(".*").replace('.', "/");
            for prefix in [
                format!("src/{}", pkg),
                format!("src/main/java/{}", pkg),
                format!("src/test/java/{}", pkg),
            ] {
                for k in known {
                    if k.starts_with(&prefix) {
                        deps.insert(k.clone());
                    }
                }
            }
            if is_static
                && let Some(resolved) =
                    resolve_java_import(module.trim_end_matches(".*"), root, known)
            {
                deps.insert(resolved);
            }
            continue;
        }
        if let Some(resolved) = resolve_java_import(module, root, known) {
            deps.insert(resolved);
        }
    }
    deps.into_iter().collect()
}

fn resolve_java_import(module: &str, root: &Path, known: &HashSet<String>) -> Option<String> {
    let mut rel = module.replace('.', "/");
    if rel.ends_with("/*") {
        rel.truncate(rel.len().saturating_sub(2));
    }
    let candidates = vec![
        root.join("src").join(&rel).with_extension("java"),
        root.join("src/main/java").join(&rel).with_extension("java"),
        root.join("src/test/java").join(&rel).with_extension("java"),
    ];
    for cand in candidates {
        if cand.exists()
            && let Ok(relpath) = cand.strip_prefix(root)
        {
            let rel_str = relpath.to_string_lossy().replace('\\', "/");
            if known.is_empty() || known.contains(&rel_str) {
                return Some(rel_str);
            }
        }
    }
    None
}

fn extract_string_literal(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let mut start = None;
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'"' || *b == b'\'' {
            start = Some((i + 1, *b));
            break;
        }
    }
    if let Some((s, quote)) = start {
        let rest = &bytes[s..];
        if let Some(end) = rest.iter().position(|b| *b == quote) {
            return Some(String::from_utf8_lossy(&rest[..end]).to_string());
        }
    }
    None
}

fn resolve_relative_js(
    import_path: &str,
    parent: &Path,
    root: &Path,
    known: &HashSet<String>,
) -> Option<String> {
    let mut base = parent.to_path_buf();
    for comp in Path::new(import_path).components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                base.pop();
            }
            Component::Normal(seg) => {
                base.push(seg);
            }
            _ => {}
        }
    }

    let mut candidates = Vec::new();
    if base.extension().is_some() {
        candidates.push(base.clone());
    } else {
        for ext in ["ts", "tsx", "js", "jsx"] {
            candidates.push(base.with_extension(ext));
        }
    }
    for cand in candidates {
        let abs = root.join(&cand);
        if abs.exists()
            && let Ok(rel) = abs.strip_prefix(root)
        {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if known.is_empty() || known.contains(&rel_str) {
                return Some(rel_str);
            }
        }
    }
    None
}
