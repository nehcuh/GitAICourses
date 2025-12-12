use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub file: String,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vulnerability {
    pub id: String,
    pub severity: Severity,
    pub title: String,
    pub description: String,
    pub remediation: String,
    pub location: Location,
}

/// 模拟扫描器：返回固定的示例漏洞，便于开发与课程演示。
pub struct MockScanner;

impl MockScanner {
    pub fn scan_snippet(code: &str, path: Option<&str>) -> Vec<Vulnerability> {
        let mut findings = Vec::new();

        if code.contains("TODO") {
            findings.push(Vulnerability {
                id: "G-001".to_string(),
                severity: Severity::Low,
                title: "Found TODO comment".to_string(),
                description: "TODO comments indicate unfinished work; track or remove.".to_string(),
                remediation: "Resolve the TODO or convert it to a tracked task.".to_string(),
                location: Location {
                    file: path.unwrap_or("snippet.rs").to_string(),
                    line: 1,
                },
            });
        }

        if code.contains("password") {
            findings.push(Vulnerability {
                id: "G-002".to_string(),
                severity: Severity::High,
                title: "Possible secret in code".to_string(),
                description: "Detected keyword 'password', potential hardcoded secret.".to_string(),
                remediation: "Move secrets to env vars or secret manager and rotate credentials."
                    .to_string(),
                location: Location {
                    file: path.unwrap_or("snippet.rs").to_string(),
                    line: 1,
                },
            });
        }

        findings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_sample_findings() {
        let code = "let password = \"123\"; // TODO: fix";
        let findings = MockScanner::scan_snippet(code, Some("main.rs"));
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].id, "G-001");
        assert_eq!(findings[1].id, "G-002");
    }
}
