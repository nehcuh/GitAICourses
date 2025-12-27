use clap::Parser;
use serde::Deserialize;
use tracing::{info, warn};
use tracing_subscriber::{EnvFilter, fmt};

use gitai_web::{AppState, ArchStore, GuardStore, ScanStore, llm::LlmClient, serve};

#[derive(Deserialize, Debug)]
struct LlmConfig {
    api_key: Option<String>,
    base_url: Option<String>,
    model: Option<String>,
    temperature: Option<f64>,
}

impl LlmConfig {
    fn load() -> Option<Self> {
        let home = dirs::home_dir()?;
        let path = home.join(".config").join("gitai").join("llm.toml");
        if path.exists() {
            let content = std::fs::read_to_string(&path).ok()?;
            match toml::from_str(&content) {
                Ok(c) => return Some(c),
                Err(e) => warn!("Failed to parse llm.toml: {}", e),
            }
        }
        None
    }
}

#[derive(Parser, Debug)]
#[command(name = "gitai-web", about = "GitAI web server", version, author)]
struct Cli {
    /// 全局日志级别 (trace, debug, info, warn, error)
    #[arg(long, default_value = "info")]
    log_level: String,

    /// 监听地址
    #[arg(long, default_value = "127.0.0.1:8080")]
    addr: String,
}

#[tokio::main]
async fn main() {
    match run().await {
        Ok(()) => {}
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    init_tracing(&cli.log_level)?;

    let addr: std::net::SocketAddr = cli.addr.parse()?;
    let state = AppState {
        name: "GitAI-Web".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        store: ScanStore::with_persistence(
            std::env::var("SCAN_STORE_PATH")
                .ok()
                .map(std::path::PathBuf::from),
        ),
        ingest_token: std::env::var("SCAN_INGEST_TOKEN").ok(),
        guard_store: GuardStore::with_persistence(
            std::env::var("GUARD_STORE_PATH")
                .ok()
                .map(std::path::PathBuf::from),
        ),
        guard_token: std::env::var("GUARD_INGEST_TOKEN").ok(),
        arch_store: Some(ArchStore::new(
            std::env::var("ARCH_STORE_PATH")
                .ok()
                .map(std::path::PathBuf::from),
        )),
        arch_token: std::env::var("ARCH_TOKEN").ok(),
        scan_limit: std::env::var("SCAN_CONCURRENCY_LIMIT")
            .ok()
            .and_then(|v| v.parse().ok()),
        arch_limit: std::env::var("ARCH_CONCURRENCY_LIMIT")
            .ok()
            .and_then(|v| v.parse().ok()),
        scan_rate_limit: std::env::var("SCAN_RATE_LIMIT_PER_SEC")
            .ok()
            .and_then(|v| v.parse().ok()),
        arch_rate_limit: std::env::var("ARCH_RATE_LIMIT_PER_SEC")
            .ok()
            .and_then(|v| v.parse().ok()),
        scan_timeout_ms: std::env::var("SCAN_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.parse().ok()),
        arch_timeout_ms: std::env::var("ARCH_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.parse().ok()),
        llm_client: {
            let file_cfg = LlmConfig::load();
            let api_key = std::env::var("GITAI_LLM_KEY")
                .ok()
                .or_else(|| file_cfg.as_ref().and_then(|c| c.api_key.clone()));

            if let Some(key) = api_key {
                let base = std::env::var("GITAI_LLM_BASE")
                    .ok()
                    .or_else(|| file_cfg.as_ref().and_then(|c| c.base_url.clone()));
                let model = std::env::var("GITAI_LLM_MODEL")
                    .ok()
                    .or_else(|| file_cfg.as_ref().and_then(|c| c.model.clone()));
                let temp = std::env::var("GITAI_LLM_TEMPERATURE")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .or_else(|| file_cfg.as_ref().and_then(|c| c.temperature));

                Some(LlmClient::new(key, base, model, temp))
            } else {
                None
            }
        },
    };

    info!(%addr, "starting gitai-web");
    serve(addr, state).await?;
    Ok(())
}

fn init_tracing(level: &str) -> Result<(), Box<dyn std::error::Error>> {
    let env_filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new(level))
        .unwrap_or_else(|_| EnvFilter::new("info"))
        .add_directive("gitai_web=info".parse().unwrap())
        .add_directive("gitai_core=info".parse().unwrap())
        .add_directive("gitai_scanner=info".parse().unwrap())
        .add_directive("gitai_services=info".parse().unwrap());

    fmt()
        .with_env_filter(env_filter)
        .with_writer(std::io::stderr)
        .init();
    Ok(())
}
