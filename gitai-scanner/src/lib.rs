use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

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
                    location: Location { file: file.clone(), line: line_no },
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
                    location: Location { file: file.clone(), line: line_no },
                });
            }

            if lower.contains("api_key") || lower.contains("apikey") || lower.contains("token") {
                findings.push(Vulnerability {
                    id: "G-003".to_string(),
                    severity: Severity::Medium,
                    title: "API key or token in code".to_string(),
                    description: "Detected api_key/apikey/token keyword in source.".to_string(),
                    remediation: "Store tokens in secrets manager; avoid hardcoding.".to_string(),
                    location: Location { file: file.clone(), line: line_no },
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
                    location: Location { file: file.clone(), line: line_no },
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

            if lower.contains("select * from") {
                findings.push(Vulnerability {
                    id: "G-006".to_string(),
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
                    id: "G-007".to_string(),
                    severity: Severity::High,
                    title: "Shell execution detected".to_string(),
                    description: "Spawning a shell via Command::new may allow command injection."
                        .to_string(),
                    remediation:
                        "Avoid shelling out or strictly validate inputs and use argv forms."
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

/// Opengrep CLI 扫描器（兼容 Semgrep JSON 输出）。
pub struct OpengrepScanner {
    bin: PathBuf,
    rules: PathBuf,
    extra_args: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ScannerError {
    #[error("opengrep binary not found: {0}")]
    BinaryMissing(String),
    #[error("rules path missing or invalid: {0}")]
    RulesMissing(String),
    #[error("opengrep invocation failed: {0}")]
    CommandFailed(String),
    #[error("command timed out after {0}ms")]
    Timeout(u64),
    #[error("opengrep returned non-zero status: {0}")]
    NonZero(String),
    #[error("parse error: {0}")]
    Parse(String),
    #[error("io error: {0}")]
    Io(String),
}

pub type ScanResult<T> = Result<T, ScannerError>;

const DEFAULT_OPENGREP_TIMEOUT_MS: u64 = 20_000;
const OPENGREP_TIMEOUT_ENV: &str = "GITAI_OPENGREP_TIMEOUT_MS";
const COMMAND_POLL_INTERVAL_MS: u64 = 10;

fn opengrep_timeout() -> Duration {
    let ms = std::env::var(OPENGREP_TIMEOUT_ENV)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&ms| ms > 0)
        .unwrap_or(DEFAULT_OPENGREP_TIMEOUT_MS);
    Duration::from_millis(ms)
}

fn output_with_timeout(
    cmd: &mut Command,
    timeout: Duration,
) -> std::io::Result<std::process::Output> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = cmd.spawn()?;
    let deadline = Instant::now() + timeout;

    loop {
        if let Some(_status) = child.try_wait()? {
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "command timed out"));
        }
        std::thread::sleep(Duration::from_millis(COMMAND_POLL_INTERVAL_MS));
    }

    child.wait_with_output()
}

impl OpengrepScanner {
    pub fn new(bin: impl AsRef<Path>, rules: impl AsRef<Path>) -> ScanResult<Self> {
        let bin_path = bin.as_ref().to_path_buf();
        if !bin_path.exists() {
            return Err(ScannerError::BinaryMissing(bin_path.display().to_string()));
        }

        let rules_path = rules.as_ref().to_path_buf();
        if !rules_path.exists() {
            return Err(ScannerError::RulesMissing(rules_path.display().to_string()));
        }

        Ok(Self { bin: bin_path, rules: rules_path, extra_args: Vec::new() })
    }

    pub fn from_env() -> ScanResult<Self> {
        let bin = std::env::var("OPENGREP_BIN").unwrap_or_else(|_| "opengrep".to_string());
        let rules_env = std::env::var("SEMGREP_RULES_PATH").ok();
        let rules_path = rules_env
            .map(PathBuf::from)
            .or_else(default_rules_path)
            .ok_or_else(|| {
                ScannerError::RulesMissing(
                    "SEMGREP_RULES_PATH not set and default path not found. Clone semgrep-rules locally."
                        .into(),
                )
            })?;

        if !rules_path.exists() {
            return Err(ScannerError::RulesMissing(format!(
                "rules path missing: {} (clone https://github.com/semgrep/semgrep-rules)",
                rules_path.display()
            )));
        }

        Self::new(bin, rules_path)
    }

    pub fn scan_snippet(&self, code: &str, path: &str) -> ScanResult<Vec<Vulnerability>> {
        self.scan_snippet_with_timeout(code, path, opengrep_timeout())
    }

    pub fn scan_snippet_with_timeout(
        &self,
        code: &str,
        path: &str,
        timeout: Duration,
    ) -> ScanResult<Vec<Vulnerability>> {
        let file = self.write_temp_file(code, path)?;

        let mut cmd = Command::new(&self.bin);
        cmd.arg("--config")
            .arg(&self.rules)
            .arg("--json")
            .arg("--quiet")
            .arg("--no-autofix")
            .arg(file.path());

        for arg in &self.extra_args {
            cmd.arg(arg);
        }

        let timeout_ms = timeout.as_millis() as u64;
        let output = output_with_timeout(&mut cmd, timeout).map_err(|e| {
            if e.kind() == std::io::ErrorKind::TimedOut {
                ScannerError::Timeout(timeout_ms)
            } else {
                ScannerError::CommandFailed(e.to_string())
            }
        })?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).to_string();
            return Err(ScannerError::NonZero(err));
        }

        let parsed: SemgrepOutput = serde_json::from_slice(&output.stdout)
            .map_err(|e| ScannerError::Parse(e.to_string()))?;

        Ok(parsed
            .results
            .into_iter()
            .map(|r| r.into_vulnerability(path))
            .collect())
    }

    fn write_temp_file(&self, code: &str, _path: &str) -> ScanResult<NamedTempFile> {
        let file = NamedTempFile::new().map_err(|e| ScannerError::Io(e.to_string()))?;
        std::fs::write(file.path(), code).map_err(|e| ScannerError::Io(e.to_string()))?;
        Ok(file)
    }
}

fn default_rules_path() -> Option<PathBuf> {
    std::env::var("HOME")
        .ok()
        .map(PathBuf::from)
        .map(|home| home.join(".cache/semgrep-rules"))
}

#[derive(Debug, Deserialize)]
struct SemgrepOutput {
    #[serde(default)]
    results: Vec<SemgrepFinding>,
}

#[derive(Debug, Deserialize)]
struct SemgrepFinding {
    check_id: String,
    path: String,
    #[serde(default)]
    extra: Option<SemgrepExtra>,
    start: SemgrepPosition,
}

#[derive(Debug, Deserialize, Default)]
struct SemgrepExtra {
    #[serde(default)]
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SemgrepPosition {
    line: u32,
}

impl SemgrepFinding {
    fn into_vulnerability(self, default_path: &str) -> Vulnerability {
        let severity = Severity::Medium;
        let title = self
            .extra
            .as_ref()
            .and_then(|e| e.message.clone())
            .unwrap_or_else(|| self.check_id.clone());

        Vulnerability {
            id: self.check_id.clone(),
            severity,
            title,
            description: self.check_id.clone(),
            remediation: "Review semgrep rule remediation guidance.".to_string(),
            location: Location {
                file: if self.path.is_empty() { default_path.to_string() } else { self.path },
                line: self.start.line,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::process::Command;
    use std::time::Duration;

    #[test]
    fn returns_sample_findings() {
        let code = "let password = \"123\"; // TODO: fix";
        let findings = MockScanner::scan_snippet(code, Some("main.rs"));
        assert_eq!(findings.len(), 2);
        assert!(
            findings
                .iter()
                .any(|f| f.id == "G-001" && f.location.line == 1)
        );
        assert!(
            findings
                .iter()
                .any(|f| f.id == "G-002" && f.location.line == 1)
        );
    }

    #[test]
    fn detects_api_key_and_aws() {
        let code = r#"
        let api_key = "abcd";
        let access = "AKIA1234567890TEST";
        "#;
        let findings = MockScanner::scan_snippet(code, Some("main.rs"));
        assert!(
            findings
                .iter()
                .any(|f| f.id == "G-003" && f.location.line == 2)
        );
        assert!(
            findings
                .iter()
                .any(|f| f.id == "G-005" && f.location.line == 3)
        );
    }

    #[test]
    fn opengrep_scanner_uses_cli_output() {
        // Fake opengrep binary emitting semgrep-like JSON
        let dir = tempfile::tempdir().unwrap();
        let bin_path = dir.path().join("opengrep_fake.sh");
        let mut file = fs::File::create(&bin_path).unwrap();
        writeln!(
            file,
            r#"#!/bin/sh
cat <<'JSON'
{{
  "results": [
    {{
      "check_id": "semgrep-rule",
      "path": "test.rs",
      "start": {{ "line": 2 }},
      "extra": {{ "message": "hardcoded secret" }}
    }}
  ]
}}
JSON
"#
        )
        .unwrap();
        drop(file);
        Command::new("chmod")
            .arg("+x")
            .arg(&bin_path)
            .status()
            .unwrap();

        let rules = dir.path().join("rules");
        fs::create_dir_all(&rules).unwrap();

        let scanner = OpengrepScanner::new(&bin_path, &rules).expect("scanner from env");
        let findings = scanner.scan_snippet("let x = 1;", "test.rs").unwrap();

        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].id, "semgrep-rule");
        assert_eq!(findings[0].location.line, 2);
    }

    #[test]
    fn opengrep_scanner_times_out() {
        let dir = tempfile::tempdir().unwrap();
        let bin_path = dir.path().join("opengrep_sleep.sh");
        let mut file = fs::File::create(&bin_path).unwrap();
        writeln!(
            file,
            r#"#!/bin/sh
exec sleep 5
"#
        )
        .unwrap();
        drop(file);
        Command::new("chmod")
            .arg("+x")
            .arg(&bin_path)
            .status()
            .unwrap();

        let rules = dir.path().join("rules");
        fs::create_dir_all(&rules).unwrap();

        let scanner = OpengrepScanner::new(&bin_path, &rules).expect("scanner from env");
        let err = scanner
            .scan_snippet_with_timeout("let x = 1;", "test.rs", Duration::from_millis(30))
            .unwrap_err();
        assert!(matches!(err, ScannerError::Timeout(_)));
    }
}
