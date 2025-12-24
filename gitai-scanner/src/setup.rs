use crate::{ScannerError, path_utils};
use std::path::PathBuf;
use tempfile::NamedTempFile;
use tokio::process::Command;

const RESPECT_SEMGREP_LOG_FILE_ENV: &str = "GITAI_RESPECT_SEMGREP_LOG_FILE";

/// Checks if opengrep is available and ensures rules are present.
/// Returns Ok(bin_path) if successful.
pub async fn ensure_opengrep_available() -> Result<PathBuf, ScannerError> {
    // 1. Check if opengrep is in PATH
    let bin_name = std::env::var("OPENGREP_BIN")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "opengrep".to_string());
    let bin_input = path_utils::expand_user_path(&bin_name);
    let bin_path = crate::resolve_bin_path(&bin_input)
        .ok_or_else(|| ScannerError::BinaryMissing(bin_name.clone()))?;

    let mut version_cmd = Command::new(&bin_path);
    version_cmd.arg("--version");
    let _log_file = attach_writable_log_file(&mut version_cmd)?;
    let version_output = version_cmd.output().await.map_err(|e| {
        ScannerError::BinaryMissing(format!("Failed to execute {}: {}", bin_path.display(), e))
    })?;

    if !version_output.status.success() {
        return Err(ScannerError::BinaryMissing(format!(
            "{} --version failed. Please install opengrep (e.g. `pip install opengrep` or download binary).",
            bin_path.display()
        )));
    }

    // 2. Check for rules
    // Default location: ~/.cache/gitai/semgrep-rules or environment
    let rules_path = resolve_rules_path().await?;

    // If not exists, try to clone
    if !rules_path.exists() {
        println!("Downloading semgrep-rules to {}...", rules_path.display());
        if let Some(parent) = rules_path.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(|e| {
                ScannerError::Io(format!("Failed to create rules directory: {}", e))
            })?;
        }

        // Use git to clone
        let status = Command::new("git")
            .arg("clone")
            .arg("https://github.com/semgrep/semgrep-rules") // Official or mirror? Official for now.
            .arg(&rules_path)
            .status()
            .await
            .map_err(|e| ScannerError::Io(format!("Failed to run git clone: {}", e)))?;

        if !status.success() {
            return Err(ScannerError::RulesMissing(format!(
                "Failed to clone semgrep-rules to {}. Please run `git clone https://github.com/semgrep/semgrep-rules {}` manually.",
                rules_path.display(),
                rules_path.display()
            )));
        }
    }

    // Verify rules path again
    if !rules_path.exists() {
        return Err(ScannerError::RulesMissing(format!(
            "Rules path still missing at {}",
            rules_path.display()
        )));
    }

    // Return the binary path (resolved or just name)
    // We can just return the name "opengrep" if it's in path, or absolute path if resolved.
    // For now returning PathBuf::from(bin_name) relies on PATH.
    Ok(bin_path)
}

async fn resolve_rules_path() -> Result<PathBuf, ScannerError> {
    if let Ok(p) = std::env::var("SEMGREP_RULES_PATH") {
        return Ok(path_utils::expand_user_path(&p));
    }

    let home = dirs::home_dir()
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .ok_or_else(|| ScannerError::Io("Could not determine home directory".to_string()))?;

    let preferred = home.join(".cache").join("gitai").join("semgrep-rules");
    if preferred.exists() {
        return Ok(preferred);
    }

    let legacy = home.join(".cache").join("semgrep-rules");
    if legacy.exists() {
        return Ok(legacy);
    }

    if let Some(cache_dir) = dirs::cache_dir() {
        let candidate = cache_dir.join("gitai").join("semgrep-rules");
        if candidate.exists() {
            return Ok(candidate);
        }

        let candidate = cache_dir.join("semgrep-rules");
        if candidate.exists() {
            return Ok(candidate);
        }
    }

    Ok(preferred)
}

fn attach_writable_log_file(cmd: &mut Command) -> Result<Option<NamedTempFile>, ScannerError> {
    if std::env::var_os(RESPECT_SEMGREP_LOG_FILE_ENV).is_some()
        && std::env::var_os("SEMGREP_LOG_FILE").is_some()
    {
        return Ok(None);
    }
    let file = NamedTempFile::new().map_err(|e| ScannerError::Io(e.to_string()))?;
    cmd.env("SEMGREP_LOG_FILE", file.path());
    Ok(Some(file))
}
