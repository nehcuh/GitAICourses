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
        let file = path.unwrap_or("snippet.rs").to_string();
        let mut findings = Vec::new();

        for (idx, line) in code.lines().enumerate() {
            let line_no = (idx + 1) as u32;
            let lower = line.to_ascii_lowercase();

            if lower.contains("todo") || lower.contains("fixme") {
                findings.push(Vulnerability {
                    id: "G-001".to_string(),
                    severity: Severity::Low,
                    title: "Found TODO/FIXME".to_string(),
                    description: "TODO/FIXME indicates unfinished work.".to_string(),
                    remediation: "Track the task or resolve before release.".to_string(),
                    location: Location {
                        file: file.clone(),
                        line: line_no,
                    },
                });
            }

            if lower.contains("password") || lower.contains("passwd") {
                findings.push(Vulnerability {
                    id: "G-002".to_string(),
                    severity: Severity::High,
                    title: "Possible secret in code".to_string(),
                    description: "Detected keyword 'password', potential hardcoded secret."
                        .to_string(),
                    remediation: "Move secrets to env vars or secret manager; rotate credentials."
                        .to_string(),
                    location: Location {
                        file: file.clone(),
                        line: line_no,
                    },
                });
            }

            if lower.contains("api_key") || lower.contains("apikey") || lower.contains("token") {
                findings.push(Vulnerability {
                    id: "G-003".to_string(),
                    severity: Severity::Medium,
                    title: "API key or token in code".to_string(),
                    description: "Detected api_key/apikey/token keyword in source.".to_string(),
                    remediation: "Store tokens in secrets manager; avoid hardcoding.".to_string(),
                    location: Location {
                        file: file.clone(),
                        line: line_no,
                    },
                });
            }

            if lower.contains("secret") {
                findings.push(Vulnerability {
                    id: "G-004".to_string(),
                    severity: Severity::High,
                    title: "Secret-like identifier".to_string(),
                    description: "Found 'secret' keyword; ensure not hardcoded credentials."
                        .to_string(),
                    remediation: "Move secrets to secure storage and rotate them.".to_string(),
                    location: Location {
                        file: file.clone(),
                        line: line_no,
                    },
                });
            }

            if contains_aws_access_key(line) {
                findings.push(Vulnerability {
                    id: "G-005".to_string(),
                    severity: Severity::Critical,
                    title: "Possible AWS access key".to_string(),
                    description: "Found string resembling AWS access key (AKIA...).".to_string(),
                    remediation: "Revoke and rotate the key; use IAM roles or secret manager."
                        .to_string(),
                    location: Location { file: file.clone(), line: line_no },
                });
            }
        }

        findings
    }
}

fn contains_aws_access_key(line: &str) -> bool {
    // Heuristic: token starting with AKIA and 16+ alnum chars
    line.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| token.starts_with("AKIA") && token.len() >= 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_sample_findings() {
        let code = "let password = \"123\"; // TODO: fix";
        let findings = MockScanner::scan_snippet(code, Some("main.rs"));
        assert_eq!(findings.len(), 2);
        assert!(findings.iter().any(|f| f.id == "G-001" && f.location.line == 1));
        assert!(findings.iter().any(|f| f.id == "G-002" && f.location.line == 1));
    }

    #[test]
    fn detects_api_key_and_aws() {
        let code = r#"
        let api_key = "abcd";
        let access = "AKIA1234567890TEST";
        "#;
        let findings = MockScanner::scan_snippet(code, Some("main.rs"));
        assert!(findings.iter().any(|f| f.id == "G-003" && f.location.line == 2));
        assert!(findings.iter().any(|f| f.id == "G-005" && f.location.line == 3));
    }
}
