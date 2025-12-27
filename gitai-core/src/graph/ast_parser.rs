use crate::graph::parser::{
    LanguageParser, resolve_py_module, resolve_relative_js, resolve_to_file,
};
use crate::graph::queries::{NoIoQuerySource, QuerySource};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

pub struct AstParser {
    query_source: Arc<dyn QuerySource>,
}

impl AstParser {
    pub fn new() -> Self {
        Self::with_query_source(Arc::new(NoIoQuerySource))
    }

    pub fn with_query_source(query_source: Arc<dyn QuerySource>) -> Self {
        Self { query_source }
    }
}

impl Default for AstParser {
    fn default() -> Self {
        Self::new()
    }
}

impl LanguageParser for AstParser {
    fn extensions(&self) -> &[&str] {
        // Enable AST parsing for all supported languages.
        &["rs", "c", "h", "cpp", "hpp", "go", "py", "java", "js", "jsx", "ts", "tsx"]
    }

    fn parse_imports(
        &self,
        root: &Path,
        file_path: &Path,
        content: &str,
        known_files: &HashSet<String>,
    ) -> Vec<String> {
        let ext = file_path.extension().and_then(|e| e.to_str()).unwrap_or("");
        match ext {
            "rs" => parse_rust(content, root, known_files, &*self.query_source),
            "py" => parse_python(content, root, file_path, known_files, &*self.query_source),
            "c" | "h" => parse_c(content, root, known_files, &*self.query_source),
            "cpp" | "hpp" => parse_cpp(content, root, known_files, &*self.query_source),
            "go" => parse_go(content, root, known_files, &*self.query_source),
            "java" => parse_java(content, root, known_files, &*self.query_source),
            "ts" | "tsx" | "js" | "jsx" => {
                parse_typescript(content, root, file_path, known_files, &*self.query_source)
            }
            _ => Vec::new(),
        }
    }
}

fn load_query(
    query_source: &dyn QuerySource,
    root: &Path,
    lang: &str,
    default_query: &str,
) -> String {
    query_source
        .read_query(root, lang, "imports.scm")
        .unwrap_or_else(|| default_query.to_string())
}

fn parse_rust(
    content: &str,
    root: &Path,
    known_files: &HashSet<String>,
    query_source: &dyn QuerySource,
) -> Vec<String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .expect("Error loading Rust grammar");

    let tree = parser.parse(content, None).unwrap();
    let default_query = r#"
        (use_declaration
            argument: (scoped_identifier) @import)
        (use_declaration
            argument: (identifier) @import)
    "#;
    let query_str = load_query(query_source, root, "rust", default_query);

    let query =
        Query::new(&tree_sitter_rust::LANGUAGE.into(), &query_str).expect("Invalid Rust query");
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&query, tree.root_node(), content.as_bytes());

    let mut imports = Vec::new();
    while let Some(m) = matches.next() {
        for capture in m.captures {
            let text = capture.node.utf8_text(content.as_bytes()).unwrap();
            // clean up "crate::" if present? resolve_to_file handles paths.
            // resolve_to_file checks for `known_files`.
            // text might be "crate::foo::bar" or "std::collections".
            // remove "crate::" prefix if resolve_to_file expects mod path?
            // checking parser.rs: resolve_to_file splits by "::". It doesn't strip "crate::" automatically?
            // actually parser.rs implementation of `extract_path` produces "crate::..." or just "..."
            // `resolve_to_file` takes `mod_path`.

            // basic cleanup: remove "crate::" prefix if present, as resolve_to_file likely assumes root relative?
            // checking parser.rs again: `parse_rust_dependencies` calls `extract_path` then `resolve_to_file`.
            // `extract_path` trims "use crate::" BEFORE calling extract_path in one branch.
            // In another branch it handles `mod foo`.
            // `resolve_to_file` builds path `root/src/...`.

            let mod_path = text.trim_start_matches("crate::");
            if let Some(resolved) = resolve_to_file(mod_path, root, known_files) {
                imports.push(resolved);
            } else {
                imports.push(mod_path.to_string());
            }
        }
    }

    // tree-sitter queries above capture `use` imports; module declarations (`mod foo;`) are also a
    // file-level dependency edge for our import graph.
    for line in content.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed
            .strip_prefix("mod ")
            .or_else(|| trimmed.strip_prefix("pub mod "))
        else {
            continue;
        };
        if !trimmed.ends_with(';') {
            continue;
        }
        let name = rest.trim().trim_end_matches(';').trim();
        let name = name.split_whitespace().next().unwrap_or("");
        if name.is_empty() {
            continue;
        }
        if let Some(resolved) = resolve_to_file(name, root, known_files) {
            imports.push(resolved);
        } else {
            imports.push(name.to_string());
        }
    }
    imports
}

fn parse_python(
    content: &str,
    root: &Path,
    file_path: &Path,
    known_files: &HashSet<String>,
    query_source: &dyn QuerySource,
) -> Vec<String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .expect("Error loading Python grammar");

    let tree = parser.parse(content, None).unwrap();
    let default_query = r#"
        (import_statement
            name: (dotted_name) @import)
        (import_from_statement
            module_name: (dotted_name) @from_module)
    "#;
    let query_str = load_query(query_source, root, "python", default_query);

    let query =
        Query::new(&tree_sitter_python::LANGUAGE.into(), &query_str).expect("Invalid Python query");
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&query, tree.root_node(), content.as_bytes());

    let mut imports = HashSet::new();
    let parent = file_path.parent().unwrap_or(Path::new(""));

    while let Some(m) = matches.next() {
        for capture in m.captures {
            let text = capture.node.utf8_text(content.as_bytes()).unwrap();
            // simple resolution for imported modules
            if let Some(resolved) = resolve_py_module(text, None, parent, root, known_files) {
                imports.insert(resolved);
            } else {
                imports.insert(text.to_string());
            }
        }
    }

    // Tree-sitter query does not capture `from . import x` (missing module_name), so add a
    // lightweight fallback parser for relative-from statements to keep auto-discovery reliable.
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("from ") {
            let rest = trimmed.trim_start_matches("from ").trim();
            if let Some((module, import_part)) = rest.split_once(" import ") {
                let module = module.trim();
                for name in import_part
                    .split(',')
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                {
                    let name = name.split_whitespace().next().unwrap_or("");
                    if let Some(resolved) =
                        resolve_py_module(module, Some(name), parent, root, known_files)
                    {
                        imports.insert(resolved);
                    }
                }
            }
        } else if trimmed.starts_with("import ") {
            let module = trimmed
                .trim_start_matches("import ")
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim();
            if let Some(resolved) = resolve_py_module(module, None, parent, root, known_files) {
                imports.insert(resolved);
            }
        }
    }

    imports.into_iter().collect()
}

fn parse_c(
    content: &str,
    root: &Path,
    _known_files: &HashSet<String>,
    query_source: &dyn QuerySource,
) -> Vec<String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_c::LANGUAGE.into())
        .expect("Error loading C grammar");

    let tree = parser.parse(content, None).unwrap();
    let default_query = r#"
        (preproc_include
            path: (_) @import)
    "#;
    let query_str = load_query(query_source, root, "c", default_query);

    let query = Query::new(&tree_sitter_c::LANGUAGE.into(), &query_str).expect("Invalid C query");
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&query, tree.root_node(), content.as_bytes());

    let mut imports = Vec::new();
    while let Some(m) = matches.next() {
        for capture in m.captures {
            let text = capture.node.utf8_text(content.as_bytes()).unwrap();
            // text is like "stdio.h" or <stdio.h>
            let clean = text.trim_matches(|c| c == '"' || c == '<' || c == '>');
            imports.push(clean.to_string());
        }
    }
    imports
}

fn parse_cpp(
    content: &str,
    root: &Path,
    _known_files: &HashSet<String>,
    query_source: &dyn QuerySource,
) -> Vec<String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_cpp::LANGUAGE.into())
        .expect("Error loading C++ grammar");

    let tree = parser.parse(content, None).unwrap();
    // C++ superset of C for includes usually works with similar query
    let default_query = r#"
        (preproc_include
            path: (_) @import)
    "#;
    let query_str = load_query(query_source, root, "cpp", default_query);

    let query =
        Query::new(&tree_sitter_cpp::LANGUAGE.into(), &query_str).expect("Invalid C++ query");
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&query, tree.root_node(), content.as_bytes());

    let mut imports = Vec::new();
    while let Some(m) = matches.next() {
        for capture in m.captures {
            let text = capture.node.utf8_text(content.as_bytes()).unwrap();
            let clean = text.trim_matches(|c| c == '"' || c == '<' || c == '>');
            imports.push(clean.to_string());
        }
    }
    imports
}

fn parse_go(
    content: &str,
    root: &Path,
    _known_files: &HashSet<String>,
    query_source: &dyn QuerySource,
) -> Vec<String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_go::LANGUAGE.into())
        .expect("Error loading Go grammar");

    let tree = parser.parse(content, None).unwrap();
    let default_query = r#"
        (import_spec
            path: (string_literal) @import)
    "#;
    let query_str = load_query(query_source, root, "go", default_query);

    let query = Query::new(&tree_sitter_go::LANGUAGE.into(), &query_str).expect("Invalid Go query");
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&query, tree.root_node(), content.as_bytes());

    let mut imports = Vec::new();
    while let Some(m) = matches.next() {
        for capture in m.captures {
            let text = capture.node.utf8_text(content.as_bytes()).unwrap();
            // text is "fmt"
            let clean = text.trim_matches('"');
            imports.push(clean.to_string());
        }
    }
    imports
}

fn parse_java(
    content: &str,
    root: &Path,
    known_files: &HashSet<String>,
    query_source: &dyn QuerySource,
) -> Vec<String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_java::LANGUAGE.into())
        .expect("Error loading Java grammar");

    let tree = parser.parse(content, None).unwrap();
    let default_query = r#"
        (import_declaration) @import
    "#;
    let query_str = load_query(query_source, root, "java", default_query);

    let query =
        Query::new(&tree_sitter_java::LANGUAGE.into(), &query_str).expect("Invalid Java query");
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&query, tree.root_node(), content.as_bytes());

    let mut imports = Vec::new();
    while let Some(m) = matches.next() {
        for capture in m.captures {
            let raw = capture
                .node
                .utf8_text(content.as_bytes())
                .unwrap_or_default();
            let raw = raw.trim();
            if raw.is_empty() {
                continue;
            }

            // Examples:
            // - import com.demo.*;
            // - import static com.demo.Util.*;
            let raw = raw.trim_start_matches("import").trim();
            let raw = raw.trim_end_matches(';').trim();
            let is_static = raw.starts_with("static ");
            let module = raw.trim_start_matches("static ").trim();
            if module.is_empty() {
                continue;
            }

            // Wildcard imports: include all known files under the package/class prefix.
            if module.ends_with(".*") {
                let base = module.trim_end_matches(".*");
                let pkg = base.replace('.', "/");
                for prefix in
                    ["src/".to_string(), "src/main/java/".to_string(), "src/test/java/".to_string()]
                {
                    let prefix = format!("{prefix}{pkg}");
                    for k in known_files {
                        if k.starts_with(&prefix) {
                            imports.push(k.clone());
                        }
                    }
                }

                // For static wildcard imports, also resolve the base symbol itself if it maps to a file.
                if is_static && let Some(resolved) = resolve_java_import(base, root, known_files) {
                    imports.push(resolved);
                }
                continue;
            }

            // Non-wildcard import: resolve to file if possible.
            if let Some(resolved) = resolve_java_import(module, root, known_files) {
                imports.push(resolved);
            } else {
                imports.push(module.to_string());
            }
        }
    }
    imports
}

fn resolve_java_import(module: &str, root: &Path, known: &HashSet<String>) -> Option<String> {
    if known.is_empty() {
        return None;
    }
    let rel = module.replace('.', "/");
    let candidates = [
        root.join("src").join(&rel).with_extension("java"),
        root.join("src/main/java").join(&rel).with_extension("java"),
        root.join("src/test/java").join(&rel).with_extension("java"),
    ];

    for cand in candidates {
        let relpath = cand.strip_prefix(root).unwrap_or(&cand);
        let rel_str = relpath.to_string_lossy().replace('\\', "/");
        if known.contains(&rel_str) {
            return Some(rel_str);
        }
    }
    None
}

fn parse_typescript(
    content: &str,
    root: &Path,
    file_path: &Path,
    known_files: &HashSet<String>,
    query_source: &dyn QuerySource,
) -> Vec<String> {
    let is_tsx = file_path.extension().and_then(|e| e.to_str()) == Some("tsx");
    let lang = if is_tsx {
        tree_sitter_typescript::LANGUAGE_TSX.into()
    } else {
        tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
    };
    let mut parser = Parser::new();
    parser
        .set_language(&lang)
        .expect("Error loading TS grammar");

    let tree = parser.parse(content, None).unwrap();
    // import x from "mod"; import "mod";
    let default_query = r#"
        (import_statement
            source: (string) @import)
    "#;
    let query_str = load_query(query_source, root, "typescript", default_query);

    let query = Query::new(&lang, &query_str).expect("Invalid TS query");
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&query, tree.root_node(), content.as_bytes());

    let mut imports = Vec::new();
    let parent = file_path.parent().unwrap_or_else(|| Path::new(""));

    while let Some(m) = matches.next() {
        for capture in m.captures {
            let text = capture.node.utf8_text(content.as_bytes()).unwrap();
            let clean = text.trim_matches(|c| c == '"' || c == '\'');

            // Try to resolve relative paths
            if clean.starts_with('.') {
                if let Some(resolved) = resolve_relative_js(clean, parent, root, known_files) {
                    imports.push(resolved);
                } else {
                    imports.push(clean.to_string());
                }
            } else {
                imports.push(clean.to_string());
            }
        }
    }
    imports
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::path::PathBuf;

    #[test]
    fn test_ast_parser_rust() {
        let tmp_dir = tempfile::tempdir().unwrap();
        let root = tmp_dir.path().to_path_buf();
        std::fs::create_dir_all(root.join(".gitai/queries/rust")).unwrap();
        std::fs::write(
            root.join(".gitai/queries/rust/imports.scm"),
            r#"
(use_declaration
    argument: (scoped_identifier) @import)
(use_declaration
    argument: (identifier) @import)
"#,
        )
        .unwrap();

        // Setup structure: src/graph/discovery.rs
        let src_graph = root.join("src/graph");
        std::fs::create_dir_all(&src_graph).unwrap();
        std::fs::write(src_graph.join("discovery.rs"), "").unwrap();

        let content = r#"
            use crate::graph::discovery::DiscoveryEngine;
            use std::collections::HashMap;
        "#;

        let mut known = HashSet::new();
        known.insert("src/graph/discovery.rs".to_string());

        let parser = AstParser::new();
        let imports = parser.parse_imports(&root, &PathBuf::from("src/main.rs"), content, &known);

        assert!(imports.contains(&"src/graph/discovery.rs".to_string()));
    }

    #[test]
    fn test_ast_parser_python() {
        let tmp_dir = tempfile::tempdir().unwrap();
        let root = tmp_dir.path().to_path_buf();
        std::fs::create_dir_all(root.join(".gitai/queries/python")).unwrap();
        std::fs::write(
            root.join(".gitai/queries/python/imports.scm"),
            r#"
(import_statement
    name: (dotted_name) @import)
(import_from_statement
    module_name: (dotted_name) @from_module)
"#,
        )
        .unwrap();

        // Setup structure: src/utils.py
        let src = root.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("utils.py"), "").unwrap();

        let content = r#"
            import os
            from utils import helper
            import networkx as nx
        "#;

        let mut known = HashSet::new();
        known.insert("src/utils.py".to_string());

        let parser = AstParser::new();
        // file_path: src/main.py
        let imports = parser.parse_imports(&root, &PathBuf::from("src/main.py"), content, &known);

        assert!(imports.contains(&"src/utils.py".to_string()));
    }

    #[test]
    fn test_ast_parser_typescript_resolves_relative_imports() {
        let tmp_dir = tempfile::tempdir().unwrap();
        let root = tmp_dir.path().to_path_buf();
        std::fs::create_dir_all(root.join(".gitai/queries/typescript")).unwrap();
        std::fs::write(
            root.join(".gitai/queries/typescript/imports.scm"),
            r#"
(import_statement
    source: (string) @import)
"#,
        )
        .unwrap();

        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/util.ts"), "export const util = 1;").unwrap();

        let content = r#"import util from "./util";"#;

        let mut known = HashSet::new();
        known.insert("src/util.ts".to_string());

        let parser = AstParser::new();
        let imports = parser.parse_imports(&root, &PathBuf::from("src/index.ts"), content, &known);

        assert!(imports.contains(&"src/util.ts".to_string()));
    }
}
