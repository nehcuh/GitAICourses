use serde::Deserialize;
use std::{
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::{Builder, NamedTempFile};
use tokio::process::Command;

mod gitai_ignore;
mod path_utils;
pub mod remote_sast;

pub mod mock;
pub mod native;
pub mod pipeline;
pub mod setup;
pub use gitai_core::{FilteredFindings, Location, Severity, SuppressedFinding, Vulnerability};
pub use gitai_ignore::{GITAIIGNORE_FILENAME, GitAiIgnore, GitAiIgnoreError, GitAiIgnoreLoad};
pub use pipeline::{
    PipelineConfig, PipelineError, PipelineResult, RemoteScanMode, ScanInputs, scan_pipeline,
};
pub use remote_sast::{
    SastClient, SastError, SastScanInput, SastScanRequest, SastScanResponse,
    remote_sast_fallback_finding,
};

// Re-export MockScanner for backward compatibility
pub use mock::MockScanner;

/// Opengrep CLI 扫描器（兼容 Semgrep JSON 输出）。
pub struct OpengrepScanner {
    bin: PathBuf,
    rules: SemgrepRules,
    extra_args: Vec<String>,
}

#[derive(Debug, Clone)]
enum SemgrepRules {
    /// A semgrep-compatible `--config` target (file or directory).
    Single(PathBuf),
    /// A checkout of https://github.com/semgrep/semgrep-rules (repo root).
    RepoRoot(SemgrepRulesRepo),
}

#[derive(Debug, Clone)]
struct SemgrepRulesRepo {
    generic: Option<PathBuf>,
    go: Option<PathBuf>,
    java: Option<PathBuf>,
    javascript: Option<PathBuf>,
    python: Option<PathBuf>,
    rust: Option<PathBuf>,
    typescript: Option<PathBuf>,
}

impl SemgrepRulesRepo {
    fn from_root(root: PathBuf) -> Self {
        let dir = |root: &Path, name: &str| {
            let p = root.join(name);
            if p.is_dir() { Some(p) } else { None }
        };
        Self {
            generic: dir(&root, "generic"),
            go: dir(&root, "go"),
            java: dir(&root, "java"),
            javascript: dir(&root, "javascript"),
            python: dir(&root, "python"),
            rust: dir(&root, "rust"),
            typescript: dir(&root, "typescript"),
        }
    }

    fn configs_for_target_path<'a>(&'a self, target_path: &str) -> Vec<&'a Path> {
        let mut configs = Vec::new();
        if let Some(p) = self.generic.as_deref() {
            configs.push(p);
        }

        let ext = Path::new(target_path)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        let lang = ext.as_deref();

        let specific = match lang {
            Some("rs") => self.rust.as_deref(),
            Some("py") => self.python.as_deref(),
            Some("js") | Some("jsx") => self.javascript.as_deref(),
            Some("ts") | Some("tsx") => self.typescript.as_deref(),
            Some("java") => self.java.as_deref(),
            Some("go") => self.go.as_deref(),
            _ => None,
        };
        if let Some(p) = specific {
            configs.push(p);
        }

        configs
    }

    fn is_usable(&self) -> bool {
        self.generic.is_some()
            || self.go.is_some()
            || self.java.is_some()
            || self.javascript.is_some()
            || self.python.is_some()
            || self.rust.is_some()
            || self.typescript.is_some()
    }
}

#[derive(Debug, Clone, thiserror::Error)]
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

/// A standardized finding that indicates opengrep/semgrep is unavailable and the scan
/// fell back to non-opengrep engines (e.g. native/mock).
pub fn opengrep_fallback_finding(err: ScannerError, path: &str) -> Vulnerability {
    Vulnerability {
        id: "SCAN_FALLBACK".to_string(),
        severity: Severity::Low,
        title: "Opengrep unavailable, used mock rules".to_string(),
        description: format!("{err}"),
        remediation: "Set OPENGREP_BIN to a Semgrep-compatible opengrep/semgrep binary (supports `--config` + `--json`) and set SEMGREP_RULES_PATH to semgrep-rules. If you use `~`/`$HOME` in env values (e.g. OPENGREP_BIN=\"~/.local/bin/opengrep\"), ensure it expands to an absolute path (some launchers/configs pass it literally). Note: `cargo install opengrep` installs a different grep-like tool and is not compatible."
            .to_string(),
        location: Location { file: path.to_string(), line: 1 },
    }
}

const DEFAULT_OPENGREP_TIMEOUT_MS: u64 = 20_000;
const OPENGREP_TIMEOUT_ENV: &str = "GITAI_OPENGREP_TIMEOUT_MS";
const RESPECT_SEMGREP_LOG_FILE_ENV: &str = "GITAI_RESPECT_SEMGREP_LOG_FILE";
const OPENGREP_DISABLE_UTF8_LOCALE_ENV: &str = "GITAI_OPENGREP_DISABLE_UTF8_LOCALE";

fn contains_utf8_locale(value: &str) -> bool {
    let v = value.trim().to_ascii_lowercase();
    v.contains("utf-8") || v.contains("utf8")
}

fn effective_locale() -> Option<String> {
    let non_empty = |key: &str| {
        std::env::var(key)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    non_empty("LC_ALL")
        .or_else(|| non_empty("LC_CTYPE"))
        .or_else(|| non_empty("LANG"))
}

pub(crate) fn ensure_utf8_locale(cmd: &mut Command) {
    // Allow users to opt out if needed.
    if std::env::var_os(OPENGREP_DISABLE_UTF8_LOCALE_ENV).is_some() {
        return;
    }

    // If effective locale already implies UTF-8, do nothing.
    if effective_locale()
        .as_deref()
        .is_some_and(contains_utf8_locale)
    {
        return;
    }

    // Some environments (e.g. MCP launchers) run with LANG/LC_ALL unset or `C`, which makes
    // opengrep/semgrep attempt to read semgrep-rules with ASCII encoding and crash.
    cmd.env("LC_ALL", "C.UTF-8").env("LANG", "C.UTF-8");
}

fn opengrep_timeout() -> Duration {
    let ms = std::env::var(OPENGREP_TIMEOUT_ENV)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&ms| ms > 0)
        .unwrap_or(DEFAULT_OPENGREP_TIMEOUT_MS);
    Duration::from_millis(ms)
}

impl OpengrepScanner {
    pub fn new(bin: impl AsRef<Path>, rules: impl AsRef<Path>) -> ScanResult<Self> {
        let rules_path = rules.as_ref().to_path_buf();
        if !rules_path.exists() {
            return Err(ScannerError::RulesMissing(rules_path.display().to_string()));
        }

        let bin_input = bin.as_ref();
        let bin_path = resolve_bin_path(bin_input)
            .ok_or_else(|| ScannerError::BinaryMissing(bin_input.display().to_string()))?;

        let rules = resolve_semgrep_rules(rules_path)?;

        Ok(Self { bin: bin_path, rules, extra_args: Vec::new() })
    }

    pub fn from_env() -> ScanResult<Self> {
        let bin = std::env::var("OPENGREP_BIN")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "opengrep".to_string());
        let bin = path_utils::expand_user_path(&bin);

        let rules_env = std::env::var("SEMGREP_RULES_PATH")
            .ok()
            .map(|v| path_utils::expand_user_path(&v));
        let rules_path = rules_env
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

    pub async fn scan_snippet(&self, code: &str, path: &str) -> ScanResult<Vec<Vulnerability>> {
        self.scan_snippet_with_timeout(code, path, opengrep_timeout())
            .await
    }

    pub async fn scan_snippet_with_timeout(
        &self,
        code: &str,
        path: &str,
        timeout: Duration,
    ) -> ScanResult<Vec<Vulnerability>> {
        let file = self.write_temp_file(code, path)?;

        let mut cmd = Command::new(&self.bin);
        let configs = self.rules.configs_for_target_path(path);
        if configs.is_empty() {
            return Err(ScannerError::RulesMissing(format!(
                "no semgrep config found for target: {path}"
            )));
        }
        for config in configs {
            cmd.arg("--config").arg(config);
        }
        cmd.arg("--json")
            .arg("--quiet")
            .arg("--no-autofix")
            .arg(file.path());

        for arg in &self.extra_args {
            cmd.arg(arg);
        }

        ensure_utf8_locale(&mut cmd);
        let log_file = self.attach_writable_log_file(&mut cmd)?;
        let timeout_ms = timeout.as_millis() as u64;

        // Ensure kill on drop for timeout safety
        cmd.kill_on_drop(true);

        let output = gitai_io::process::output_with_timeout(&mut cmd, timeout)
            .await
            .map_err(|e| {
                use gitai_core::GitAiError;
                match e {
                    GitAiError::Timeout(_) => ScannerError::Timeout(timeout_ms),
                    _ => ScannerError::CommandFailed(e.to_string()),
                }
            })?;

        let stdout_str = String::from_utf8_lossy(&output.stdout);
        let json_start = stdout_str.find('{');

        if json_start.is_none() {
            if !output.status.success() {
                let err = non_empty_utf8(&output.stderr)
                    .or_else(|| non_empty_utf8(&output.stdout))
                    .or_else(|| semgrep_log_tail(log_file.as_ref()))
                    .unwrap_or_else(|| format!("exit status: {:?}", output.status));
                return Err(ScannerError::NonZero(err));
            }
            return Err(ScannerError::Parse("No JSON output from opengrep".to_string()));
        }

        let json_part = &stdout_str[json_start.unwrap()..];
        let parsed: SemgrepOutput = match serde_json::from_str(json_part) {
            Ok(p) => p,
            Err(e) => {
                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    return Err(ScannerError::NonZero(format!(
                        "Opengrep failed: {}. Parse error: {}. Stdout: {}",
                        stderr.trim(),
                        e,
                        String::from_utf8_lossy(&output.stdout).trim()
                    )));
                }
                return Err(ScannerError::Parse(format!(
                    "{} (Content: {:?})",
                    e,
                    String::from_utf8_lossy(json_part.as_bytes())
                )));
            }
        };

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);

            // Log full command for debugging
            tracing::warn!(
                "opengrep failed: cmd={:?} args={:?} status={} stderr={:?} stdout={:?}",
                self.bin,
                cmd.as_std().get_args(),
                output.status,
                stderr,
                stdout
            );

            let err = parsed
                .summarize_errors()
                .or_else(|| non_empty_utf8(&output.stderr))
                .or_else(|| non_empty_utf8(&output.stdout))
                .or_else(|| semgrep_log_tail(log_file.as_ref()))
                .unwrap_or_else(|| {
                    format!("opengrep returned non-zero status: {:?}", output.status)
                });
            return Err(ScannerError::NonZero(err));
        }

        Ok(parsed
            .results
            .into_iter()
            .map(|r| r.into_vulnerability(path))
            .collect())
    }

    fn write_temp_file(&self, code: &str, path: &str) -> ScanResult<NamedTempFile> {
        let suffix = Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .filter(|ext| !ext.trim().is_empty())
            .map(|ext| format!(".{ext}"));
        let mut builder = Builder::new();
        if let Some(suffix) = suffix.as_deref() {
            builder.suffix(suffix);
        }
        let file = builder
            .tempfile()
            .map_err(|e| ScannerError::Io(e.to_string()))?;
        std::fs::write(file.path(), code).map_err(|e| ScannerError::Io(e.to_string()))?;
        Ok(file)
    }

    fn attach_writable_log_file(&self, cmd: &mut Command) -> ScanResult<Option<NamedTempFile>> {
        if std::env::var_os(RESPECT_SEMGREP_LOG_FILE_ENV).is_some()
            && std::env::var_os("SEMGREP_LOG_FILE").is_some()
        {
            return Ok(None);
        }
        let file = NamedTempFile::new().map_err(|e| ScannerError::Io(e.to_string()))?;
        cmd.env("SEMGREP_LOG_FILE", file.path());
        Ok(Some(file))
    }
}

fn default_rules_path() -> Option<PathBuf> {
    // Keep default consistent with scripts/setup_env.py (uses ~/.cache/gitai/semgrep-rules).
    let home = dirs::home_dir().or_else(|| std::env::var_os("HOME").map(PathBuf::from))?;
    let preferred = home.join(".cache").join("gitai").join("semgrep-rules");
    if preferred.exists() {
        return Some(preferred);
    }

    let legacy = home.join(".cache").join("semgrep-rules");
    if legacy.exists() {
        return Some(legacy);
    }

    // Fall back to platform cache dir if present (e.g. macOS ~/Library/Caches).
    if let Some(cache) = dirs::cache_dir() {
        let candidate = cache.join("gitai").join("semgrep-rules");
        if candidate.exists() {
            return Some(candidate);
        }
        let candidate = cache.join("semgrep-rules");
        if candidate.exists() {
            return Some(candidate);
        }
    }

    Some(preferred)
}

fn resolve_bin_path(bin: &Path) -> Option<PathBuf> {
    if bin.exists() {
        return Some(bin.to_path_buf());
    }
    if bin.components().count() != 1 {
        return None;
    }
    let bin_name = bin.file_name()?;
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin_name);
        if candidate.exists() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let pathext = std::env::var_os("PATHEXT");
            if let Some(pathext) = pathext {
                for ext in std::env::split_paths(&pathext) {
                    let ext = ext.to_string_lossy();
                    if ext.is_empty() {
                        continue;
                    }
                    let candidate = dir.join(format!("{}{}", bin_name.to_string_lossy(), ext));
                    if candidate.exists() {
                        return Some(candidate);
                    }
                }
            }
        }
    }
    None
}

fn resolve_semgrep_rules(rules_path: PathBuf) -> ScanResult<SemgrepRules> {
    if rules_path.is_file() {
        return Ok(SemgrepRules::Single(rules_path));
    }
    if !rules_path.is_dir() {
        return Err(ScannerError::RulesMissing(format!(
            "rules path is not a file/dir: {}",
            rules_path.display()
        )));
    }

    if is_semgrep_rules_repo_root(&rules_path) {
        let repo = SemgrepRulesRepo::from_root(rules_path);
        if !repo.is_usable() {
            return Err(ScannerError::RulesMissing(
                "semgrep-rules repo root found, but no supported rule directories (generic/python/javascript/typescript/go/java/rust) exist"
                    .to_string(),
            ));
        }
        return Ok(SemgrepRules::RepoRoot(repo));
    }

    Ok(SemgrepRules::Single(rules_path))
}

fn is_semgrep_rules_repo_root(path: &Path) -> bool {
    // Check for explicit marker files
    if path.join(".pre-commit-config.yaml").is_file()
        || path.join("metadata-schema.yaml.schm").is_file()
        || path.join(".semgrepignore").is_file()
    {
        return true;
    }

    // Fallback: Check for presence of key language rule directories
    let key_dirs = ["generic", "python", "javascript", "typescript", "go", "java", "rust"];
    let existing_dirs = key_dirs.iter().filter(|d| path.join(d).is_dir()).count();

    // If at least 3 key directories exist, assume it's a valid rules repo
    existing_dirs >= 3
}

impl SemgrepRules {
    fn configs_for_target_path<'a>(&'a self, target_path: &str) -> Vec<&'a Path> {
        match self {
            Self::Single(p) => vec![p.as_path()],
            Self::RepoRoot(repo) => repo.configs_for_target_path(target_path),
        }
    }
}

fn non_empty_utf8(bytes: &[u8]) -> Option<String> {
    let s = String::from_utf8_lossy(bytes).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

fn semgrep_log_tail(log_file: Option<&NamedTempFile>) -> Option<String> {
    let path = if let Some(file) = log_file {
        Some(file.path().to_path_buf())
    } else {
        std::env::var_os("SEMGREP_LOG_FILE").map(PathBuf::from)
    }?;

    let tail = read_file_tail(&path, 8 * 1024)?;
    if tail.is_empty() { None } else { Some(format!("semgrep log (tail):\n{tail}")) }
}

fn read_file_tail(path: &Path, max_bytes: usize) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(max_bytes as u64);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).trim().to_string())
}

#[derive(Debug, Deserialize)]
struct SemgrepOutput {
    #[serde(default)]
    results: Vec<SemgrepFinding>,
    #[serde(default)]
    errors: Vec<SemgrepCliError>,
}

#[derive(Debug, Deserialize)]
struct SemgrepCliError {
    #[serde(default)]
    message: Option<String>,
    #[serde(default, rename = "short_msg")]
    short_msg: Option<String>,
    #[serde(default, rename = "long_msg")]
    long_msg: Option<String>,
    #[serde(default, rename = "type")]
    type_name: Option<String>,
}

impl SemgrepOutput {
    fn summarize_errors(&self) -> Option<String> {
        let err = self.errors.first()?;
        let msg = err
            .message
            .as_deref()
            .or(err.short_msg.as_deref())
            .or(err.long_msg.as_deref())?;
        let msg = msg.trim();
        if msg.is_empty() {
            return None;
        }
        if let Some(t) = err
            .type_name
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            return Some(format!("{t}: {msg}"));
        }
        Some(msg.to_string())
    }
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
                file: if default_path.trim().is_empty() {
                    self.path
                } else {
                    default_path.to_string()
                },
                line: self.start.line,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::fs;
    use std::io::Write;
    use std::process::Command;
    use std::time::Duration;

    static ENV_LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();

    fn lock_env() -> std::sync::MutexGuard<'static, ()> {
        ENV_LOCK
            .get_or_init(|| std::sync::Mutex::new(()))
            .lock()
            .unwrap()
    }

    struct EnvRestore {
        lc_all: Option<OsString>,
        lc_ctype: Option<OsString>,
        lang: Option<OsString>,
        disable_utf8: Option<OsString>,
    }

    impl EnvRestore {
        fn capture() -> Self {
            Self {
                lc_all: std::env::var_os("LC_ALL"),
                lc_ctype: std::env::var_os("LC_CTYPE"),
                lang: std::env::var_os("LANG"),
                disable_utf8: std::env::var_os(OPENGREP_DISABLE_UTF8_LOCALE_ENV),
            }
        }
    }

    impl Drop for EnvRestore {
        fn drop(&mut self) {
            restore_env("LC_ALL", self.lc_all.take());
            restore_env("LC_CTYPE", self.lc_ctype.take());
            restore_env("LANG", self.lang.take());
            restore_env(OPENGREP_DISABLE_UTF8_LOCALE_ENV, self.disable_utf8.take());
        }
    }

    fn restore_env(key: &str, value: Option<OsString>) {
        unsafe {
            match value {
                Some(v) => std::env::set_var(key, v),
                None => std::env::remove_var(key),
            }
        }
    }

    #[test]
    fn expand_user_path_supports_tilde_and_home_env() {
        let Some(home) = dirs::home_dir() else {
            return;
        };
        assert_eq!(crate::path_utils::expand_user_path("~/bin"), home.join("bin"));
        assert_eq!(crate::path_utils::expand_user_path("$HOME/bin"), home.join("bin"));
        assert_eq!(crate::path_utils::expand_user_path("${HOME}/bin"), home.join("bin"));
    }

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

    #[tokio::test]
    async fn opengrep_scanner_uses_cli_output() {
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
        let findings = scanner.scan_snippet("let x = 1;", "test.rs").await.unwrap();

        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].id, "semgrep-rule");
        assert_eq!(findings[0].location.line, 2);
    }

    #[tokio::test]
    async fn opengrep_scanner_times_out() {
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
            .await
            .unwrap_err();
        assert!(matches!(err, ScannerError::Timeout(_)));
    }

    #[tokio::test]
    async fn opengrep_scanner_supports_semgrep_rules_repo_root_and_sets_log_file() {
        let dir = tempfile::tempdir().unwrap();
        let rules_root = dir.path().join("semgrep-rules");
        fs::create_dir_all(rules_root.join("generic")).unwrap();
        fs::create_dir_all(rules_root.join("rust")).unwrap();
        fs::write(rules_root.join(".pre-commit-config.yaml"), "").unwrap();

        let bin_path = dir.path().join("opengrep_check.sh");
        let mut file = fs::File::create(&bin_path).unwrap();
        writeln!(
            file,
            r#"#!/bin/sh
if [ -z "$SEMGREP_LOG_FILE" ]; then
  echo "SEMGREP_LOG_FILE missing" >&2
  exit 2
fi

args="$*"
case "$args" in
  *"--config {generic}"*) ;;
  *) echo "missing generic config" >&2; exit 2 ;;
esac
case "$args" in
  *"--config {rust}"*) ;;
  *) echo "missing rust config" >&2; exit 2 ;;
esac

last=""
for a in "$@"; do last="$a"; done
case "$last" in
  *.rs) ;;
  *) echo "expected .rs temp file, got: $last" >&2; exit 2 ;;
esac

cat <<'JSON'
{{
  "results": [
    {{ "check_id": "semgrep-rule", "path": "test.rs", "start": {{ "line": 1 }} }}
  ]
}}
JSON
"#,
            generic = rules_root.join("generic").display(),
            rust = rules_root.join("rust").display()
        )
        .unwrap();
        drop(file);

        Command::new("chmod")
            .arg("+x")
            .arg(&bin_path)
            .status()
            .unwrap();

        let scanner = OpengrepScanner::new(&bin_path, &rules_root).expect("scanner from env");
        let findings = scanner.scan_snippet("let x = 1;", "main.rs").await.unwrap();
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].id, "semgrep-rule");
    }

    #[tokio::test]
    async fn opengrep_scanner_nonzero_without_json_reports_stdout() {
        let dir = tempfile::tempdir().unwrap();
        let bin_path = dir.path().join("opengrep_bad.sh");
        let mut file = fs::File::create(&bin_path).unwrap();
        writeln!(
            file,
            r#"#!/bin/sh
echo "bad opengrep output"
exit 2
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
            .scan_snippet_with_timeout("let x = 1;", "test.rs", Duration::from_millis(100))
            .await
            .unwrap_err();

        match err {
            ScannerError::NonZero(msg) => assert!(msg.contains("bad opengrep output")),
            other => panic!("expected ScannerError::NonZero, got: {other}"),
        }
    }

    #[tokio::test]
    #[allow(clippy::await_holding_lock)]
    async fn opengrep_scanner_sets_utf8_locale_when_process_locale_is_ascii() {
        let _lock = lock_env();
        let _restore = EnvRestore::capture();

        unsafe {
            std::env::set_var("LC_ALL", "C");
            std::env::remove_var("LC_CTYPE");
            std::env::remove_var("LANG");
            std::env::remove_var(OPENGREP_DISABLE_UTF8_LOCALE_ENV);
        }

        let dir = tempfile::tempdir().unwrap();

        let bin_path = dir.path().join("opengrep_locale_check.sh");
        let mut file = fs::File::create(&bin_path).unwrap();
        writeln!(
            file,
            r#"#!/bin/sh
case "${{LC_ALL}} ${{LANG}} ${{LC_CTYPE}}" in
  *utf-8*|*UTF-8*|*utf8*|*UTF8*) ;;
  *) echo "locale not utf8: LC_ALL=${{LC_ALL}} LANG=${{LANG}} LC_CTYPE=${{LC_CTYPE}}" >&2; exit 2 ;;
esac
cat <<'JSON'
{{ "results": [], "errors": [] }}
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
        let findings = scanner.scan_snippet("let x = 1;", "test.rs").await.unwrap();
        assert!(findings.is_empty());
    }
}
