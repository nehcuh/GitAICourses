use std::time::Duration;
use tokio::process::Command;
use tokio::time::timeout as tokio_timeout;

use crate::error::{GitAiError, Result};

/// A timeout implementation for tokio::process::Command.
pub async fn output_with_timeout(
    cmd: &mut Command,
    duration: Duration,
) -> Result<std::process::Output> {
    use std::process::Stdio;

    // Ensure piped stdio so we can capture output
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let child = cmd.spawn().map_err(GitAiError::Io)?;

    match tokio_timeout(duration, child.wait_with_output()).await {
        Ok(io_result) => io_result.map_err(GitAiError::Io),
        Err(_) => {
            // Timeout elapsed
            Err(GitAiError::Timeout(duration.as_millis() as u64))
        }
    }
}

/// Helper to configure a command to kill on drop (for timeouts)
pub fn configure_kill_on_drop(cmd: &mut Command) {
    cmd.kill_on_drop(true);
}
