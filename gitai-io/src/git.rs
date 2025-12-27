use std::time::Duration;

use gitai_core::{GitAiError, Result};
use tokio::process::Command;

const DEFAULT_GIT_STATUS_TIMEOUT_MS: u64 = 3_000;
const GIT_STATUS_TIMEOUT_ENV: &str = "GITAI_GIT_STATUS_TIMEOUT_MS";

pub async fn discover_git_changes(root: &str) -> Result<Vec<String>> {
    let mut cmd = Command::new("git");
    cmd.current_dir(root)
        .args(["-c", "core.quotepath=false"])
        .arg("status")
        .arg("--porcelain=v1")
        .arg("-uall");

    crate::process::configure_kill_on_drop(&mut cmd);

    let output = crate::process::output_with_timeout(&mut cmd, git_status_timeout()).await?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(GitAiError::Git(format!("git status failed: {}", err.trim())));
    }

    let out = String::from_utf8(output.stdout)?;
    Ok(gitai_core::graph::discovery::parse_git_status_porcelain(&out))
}

fn git_status_timeout() -> Duration {
    let ms = std::env::var(GIT_STATUS_TIMEOUT_ENV)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&ms| ms > 0)
        .unwrap_or(DEFAULT_GIT_STATUS_TIMEOUT_MS);
    Duration::from_millis(ms)
}
