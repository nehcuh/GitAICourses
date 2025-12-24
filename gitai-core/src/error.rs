use thiserror::Error;

#[derive(Debug, Error)]
pub enum GitAiError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Git error: {0}")]
    Git(String),

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Process timed out after {0}ms")]
    Timeout(u64),

    #[error("Process error: {0}")]
    Process(String),

    #[error("UTF-8 conversion error: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),
}

pub type Result<T> = std::result::Result<T, GitAiError>;
