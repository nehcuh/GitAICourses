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
            "js" | "jsx" | "ts" | "tsx" => self.scan_js_ts(path, content),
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

        // Rule 2: Detect spawning shells via Command::new("sh"/"bash")
        let query_str = r#"
            (call_expression
                function: (scoped_identifier) @func
                arguments: (arguments (string_literal) @arg)
                (#match? @func "Command::new$"))
        "#;
        let query =
            Query::new(&tree_sitter_rust::LANGUAGE.into(), query_str).expect("Invalid query");
        let capture_names = query.capture_names();
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(&query, tree.root_node(), content.as_bytes());
        while let Some(m) = matches.next() {
            for capture in m.captures {
                let name = capture_names
                    .get(capture.index as usize)
                    .map(|s| s.as_ref())
                    .unwrap_or("");
                if name != "arg" {
                    continue;
                }
                let node = capture.node;
                let start_line = node.start_position().row as u32 + 1;
                let text = node.utf8_text(content.as_bytes()).unwrap_or_default();
                let Some(arg) = extract_string_value(text) else {
                    continue;
                };
                let arg = arg.to_ascii_lowercase();
                if arg != "sh" && arg != "bash" {
                    continue;
                }

                findings.push(Vulnerability {
                    id: "RUST-002".to_string(),
                    severity: Severity::High,
                    title: "Shell execution detected".to_string(),
                    description: "Spawning a shell via Command::new may allow command injection."
                        .to_string(),
                    remediation:
                        "Avoid shelling out or strictly validate inputs and use argv forms."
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

        // Rule 2: Check for exec()
        let query_str = r#"
            (call
                function: (identifier) @func
                (#eq? @func "exec"))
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
                    id: "PY-002".to_string(),
                    severity: Severity::High,
                    title: "Usage of exec() detected".to_string(),
                    description: "exec() allows arbitrary code execution.".to_string(),
                    remediation: "Avoid dynamic execution; validate inputs or use safe APIs."
                        .to_string(),
                    location: Location {
                        file: path.to_string_lossy().to_string(),
                        line: start_line,
                    },
                });
            }
        }

        // Rule 3: subprocess shell=True (heuristic)
        for (idx, line) in content.lines().enumerate() {
            let line_no = (idx + 1) as u32;
            let lower = line.to_ascii_lowercase();
            let has_shell = lower.contains("shell=true") || lower.contains("shell = true");
            if lower.contains("subprocess") && has_shell {
                findings.push(Vulnerability {
                    id: "PY-003".to_string(),
                    severity: Severity::High,
                    title: "subprocess shell=True detected".to_string(),
                    description:
                        "shell=True enables shell parsing and can lead to command injection."
                            .to_string(),
                    remediation: "Avoid shell=True; pass argv array and validate all user inputs."
                        .to_string(),
                    location: Location { file: path.to_string_lossy().to_string(), line: line_no },
                });
            }
        }
        findings
    }

    fn scan_js_ts(&self, path: &Path, content: &str) -> Vec<Vulnerability> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let lang = match ext {
            "ts" | "js" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            "tsx" | "jsx" => tree_sitter_typescript::LANGUAGE_TSX.into(),
            _ => return Vec::new(),
        };

        let mut parser = Parser::new();
        parser
            .set_language(&lang)
            .expect("Error loading JS/TS grammar");
        let tree = parser.parse(content, None).unwrap();

        // Rule: eval()
        let query_str = r#"
            (call_expression
                function: (identifier) @func
                (#eq? @func "eval"))
        "#;
        let query = Query::new(&lang, query_str).expect("Invalid query");
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(&query, tree.root_node(), content.as_bytes());

        let mut findings = Vec::new();
        while let Some(m) = matches.next() {
            for capture in m.captures {
                let node = capture.node;
                let start_line = node.start_position().row as u32 + 1;
                findings.push(Vulnerability {
                    id: "JS-001".to_string(),
                    severity: Severity::High,
                    title: "Usage of eval() detected".to_string(),
                    description: "eval() allows arbitrary code execution.".to_string(),
                    remediation: "Avoid eval(); use safe parsers or explicit dispatch.".to_string(),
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

fn extract_string_value(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }

    if let Some(start) = text.find('"')
        && let Some(end) = text.rfind('"')
        && end > start
    {
        return Some(text[start + 1..end].to_string());
    }

    if let Some(start) = text.find('\'')
        && let Some(end) = text.rfind('\'')
        && end > start
    {
        return Some(text[start + 1..end].to_string());
    }

    None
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

    #[test]
    fn test_scan_rust_shell_command() {
        let code = r#"
fn main() {
    std::process::Command::new("sh");
}
"#;
        let scanner = NativeScanner::new();
        let findings = scanner.scan_file(&PathBuf::from("main.rs"), code);
        assert!(findings.iter().any(|f| f.id == "RUST-002"));
        let f = findings.iter().find(|f| f.id == "RUST-002").unwrap();
        assert_eq!(f.location.line, 3);
    }

    #[test]
    fn test_scan_python_exec() {
        let code = r#"
def run(cmd):
    exec(cmd)
"#;
        let scanner = NativeScanner::new();
        let findings = scanner.scan_file(&PathBuf::from("script.py"), code);
        assert!(findings.iter().any(|f| f.id == "PY-002"));
        let f = findings.iter().find(|f| f.id == "PY-002").unwrap();
        assert_eq!(f.location.line, 3);
    }

    #[test]
    fn test_scan_python_subprocess_shell_true() {
        let code = r#"
import subprocess
subprocess.run("ls", shell=True)
"#;
        let scanner = NativeScanner::new();
        let findings = scanner.scan_file(&PathBuf::from("script.py"), code);
        assert!(findings.iter().any(|f| f.id == "PY-003"));
        let f = findings.iter().find(|f| f.id == "PY-003").unwrap();
        assert_eq!(f.location.line, 3);
    }

    #[test]
    fn test_scan_js_eval() {
        let code = r#"
function f(x) {
  eval(x);
}
"#;
        let scanner = NativeScanner::new();
        let findings = scanner.scan_file(&PathBuf::from("main.js"), code);
        assert!(findings.iter().any(|f| f.id == "JS-001"));
        let f = findings.iter().find(|f| f.id == "JS-001").unwrap();
        assert_eq!(f.location.line, 3);
    }
}
