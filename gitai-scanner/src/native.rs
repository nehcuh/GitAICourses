use gitai_core::{Location, Severity, Vulnerability};
use std::path::Path;
use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

#[derive(Default)]
pub struct NativeScanner {
    // rules?
}

impl NativeScanner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn scan_file(&self, path: &Path, content: &str) -> Vec<Vulnerability> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        match ext {
            "rs" => self.scan_rust(path, content),
            "py" => self.scan_python(path, content),
            _ => Vec::new(),
        }
    }

    fn scan_rust(&self, path: &Path, content: &str) -> Vec<Vulnerability> {
        let mut findings = Vec::new();
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_rust::LANGUAGE.into())
            .expect("Error loading Rust grammar");

        let tree = parser.parse(content, None).unwrap();

        // Rule 1: Check for unsafe blocks
        let query_str = "(unsafe_block) @unsafe";
        let query =
            Query::new(&tree_sitter_rust::LANGUAGE.into(), query_str).expect("Invalid query");
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(&query, tree.root_node(), content.as_bytes());

        while let Some(m) = matches.next() {
            for capture in m.captures {
                let node = capture.node;
                let start_line = node.start_position().row as u32 + 1;

                findings.push(Vulnerability {
                    id: "RUST-001".to_string(),
                    severity: Severity::Medium,
                    title: "Unsafe block detected".to_string(),
                    description: "Avoid unsafe blocks unless absolutely necessary.".to_string(),
                    remediation: "Wrap in safe abstraction or verify safety invariants."
                        .to_string(),
                    location: Location {
                        file: path.to_string_lossy().to_string(),
                        line: start_line,
                    },
                });
            }
        }

        findings
    }

    fn scan_python(&self, path: &Path, content: &str) -> Vec<Vulnerability> {
        let mut findings = Vec::new();
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_python::LANGUAGE.into())
            .expect("Error loading Python grammar");

        let tree = parser.parse(content, None).unwrap();

        // Rule 1: Check for eval()
        let query_str = r#"
            (call
                function: (identifier) @func
                (#eq? @func "eval"))
        "#;

        let query =
            Query::new(&tree_sitter_python::LANGUAGE.into(), query_str).expect("Invalid query");
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(&query, tree.root_node(), content.as_bytes());

        while let Some(m) = matches.next() {
            for capture in m.captures {
                let node = capture.node;
                let start_line = node.start_position().row as u32 + 1;

                findings.push(Vulnerability {
                    id: "PY-001".to_string(),
                    severity: Severity::High,
                    title: "Usage of eval() detected".to_string(),
                    description: "eval() allows arbitrary code execution.".to_string(),
                    remediation:
                        "Use ast.literal_eval if parsing literals, or avoid dynamic execution."
                            .to_string(),
                    location: Location {
                        file: path.to_string_lossy().to_string(),
                        line: start_line,
                    },
                });
            }
        }
        findings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_scan_rust_unsafe() {
        let code = r#"
            fn main() {
                unsafe {
                    // dangerous
                }
            }
        "#;
        let scanner = NativeScanner::new();
        let findings = scanner.scan_file(&PathBuf::from("main.rs"), code);
        assert!(!findings.is_empty());
        assert_eq!(findings[0].id, "RUST-001");
        assert_eq!(findings[0].location.line, 3);
    }

    #[test]
    fn test_scan_python_eval() {
        let code = r#"
            def run(cmd):
                eval(cmd)
        "#;
        let scanner = NativeScanner::new();
        let findings = scanner.scan_file(&PathBuf::from("script.py"), code);
        assert!(!findings.is_empty());
        assert_eq!(findings[0].id, "PY-001");
    }
}
