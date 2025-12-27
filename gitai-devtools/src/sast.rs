pub use gitai_scanner::remote_sast::{
    SastClient, SastError, SastScanInput, SastScanRequest, SastScanResponse,
    remote_sast_fallback_finding,
};

use gitai_core::{Location, Severity, Vulnerability};

pub fn mock_scan(req: &SastScanRequest) -> SastScanResponse {
    let mut findings = Vec::new();
    for item in &req.items {
        findings.extend(scan_code(&item.code, &item.path));
    }
    SastScanResponse { engine: "devtools-mock-sast".to_string(), findings, warnings: Vec::new() }
}

fn scan_code(code: &str, path: &str) -> Vec<Vulnerability> {
    let mut findings = Vec::new();
    let file = if path.trim().is_empty() { "snippet".to_string() } else { path.to_string() };

    for (idx, line) in code.lines().enumerate() {
        let line_no = (idx + 1) as u32;
        let lower = line.to_ascii_lowercase();

        if lower.contains("todo") || lower.contains("fixme") {
            findings.push(Vulnerability {
                id: "REMOTE-001".to_string(),
                severity: Severity::Low,
                title: "Found TODO/FIXME".to_string(),
                description: "TODO/FIXME indicates unfinished work.".to_string(),
                remediation: "Track the task or resolve before release.".to_string(),
                location: Location { file: file.clone(), line: line_no },
            });
        }

        if lower.contains("password") || lower.contains("passwd") {
            findings.push(Vulnerability {
                id: "REMOTE-002".to_string(),
                severity: Severity::High,
                title: "Possible secret in code".to_string(),
                description: "Detected keyword 'password', potential hardcoded secret.".to_string(),
                remediation: "Move secrets to env vars or secret manager; rotate credentials."
                    .to_string(),
                location: Location { file: file.clone(), line: line_no },
            });
        }

        if lower.contains("api_key") || lower.contains("apikey") || lower.contains("token") {
            findings.push(Vulnerability {
                id: "REMOTE-003".to_string(),
                severity: Severity::Medium,
                title: "API key or token in code".to_string(),
                description: "Detected api_key/apikey/token keyword in source.".to_string(),
                remediation: "Store tokens in secrets manager; avoid hardcoding.".to_string(),
                location: Location { file: file.clone(), line: line_no },
            });
        }

        if lower.contains("secret") {
            findings.push(Vulnerability {
                id: "REMOTE-004".to_string(),
                severity: Severity::High,
                title: "Secret-like identifier".to_string(),
                description: "Found 'secret' keyword; ensure not hardcoded credentials."
                    .to_string(),
                remediation: "Move secrets to secure storage and rotate them.".to_string(),
                location: Location { file: file.clone(), line: line_no },
            });
        }

        if contains_aws_access_key(line) {
            findings.push(Vulnerability {
                id: "REMOTE-005".to_string(),
                severity: Severity::Critical,
                title: "Possible AWS access key".to_string(),
                description: "Found string resembling AWS access key (AKIA...).".to_string(),
                remediation: "Revoke and rotate the key; use IAM roles or secret manager."
                    .to_string(),
                location: Location { file: file.clone(), line: line_no },
            });
        }

        if lower.contains("select * from") {
            findings.push(Vulnerability {
                id: "REMOTE-006".to_string(),
                severity: Severity::Medium,
                title: "Raw SQL string detected".to_string(),
                description:
                    "Found a raw SQL query; string concatenation can enable SQL injection."
                        .to_string(),
                remediation: "Use parameterized queries or query builders to avoid injection."
                    .to_string(),
                location: Location { file: file.clone(), line: line_no },
            });
        }

        if lower.contains("command::new(\"sh\"") || lower.contains("command::new(\"bash\"") {
            findings.push(Vulnerability {
                id: "REMOTE-007".to_string(),
                severity: Severity::High,
                title: "Shell execution detected".to_string(),
                description: "Spawning a shell via Command::new may allow command injection."
                    .to_string(),
                remediation: "Avoid shelling out or strictly validate inputs and use argv forms."
                    .to_string(),
                location: Location { file: file.clone(), line: line_no },
            });
        }
    }

    findings
}

fn contains_aws_access_key(line: &str) -> bool {
    for token in line.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.starts_with("AKIA")
            && token.len() >= 20
            && token.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return true;
        }
    }
    false
}
