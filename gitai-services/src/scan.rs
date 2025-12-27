use gitai_core::ScanEnvelopeV1;
use gitai_scanner::{PipelineConfig, PipelineError, RemoteScanMode, ScanInputs, scan_pipeline};
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum ScanServiceError {
    #[error("invalid params: {0}")]
    InvalidParams(String),
    #[error("scan pipeline error: {0}")]
    Pipeline(String),
}

pub async fn scan_snippet(
    code: String,
    path: String,
    ignore_root: Option<PathBuf>,
) -> Result<ScanEnvelopeV1, ScanServiceError> {
    if code.trim().is_empty() {
        return Err(ScanServiceError::InvalidParams("code must be non-empty".to_string()));
    }
    let path = path.trim().to_string();
    if path.is_empty() {
        return Err(ScanServiceError::InvalidParams("path must be non-empty".to_string()));
    }

    let inputs = ScanInputs::Snippet { code, path };
    scan_inputs(inputs, ignore_root).await
}

pub async fn scan_inputs(
    inputs: ScanInputs,
    ignore_root: Option<PathBuf>,
) -> Result<ScanEnvelopeV1, ScanServiceError> {
    let config = PipelineConfig {
        remote_mode: RemoteScanMode::Auto,
        remote_client: None, // Pipeline may try env client
        ignore_root,
    };

    let result = scan_pipeline(inputs, config)
        .await
        .map_err(|e| ScanServiceError::Pipeline(format_pipeline_error(&e)))?;
    Ok(result.envelope)
}

fn format_pipeline_error(e: &PipelineError) -> String {
    e.to_string()
}
