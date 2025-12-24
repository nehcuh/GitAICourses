use clap::{Parser, Subcommand};
use gitai_devtools::server::{SastServerConfig, serve};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(name = "gitai-devtools", version, about = "Mock DevOps/SAST services for GitAI")]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Serve a mock remote SAST API compatible with GitAI remote fallback.
    ServeSast {
        /// Listening address (e.g. 127.0.0.1:9090).
        #[arg(long, default_value = "127.0.0.1:9090")]
        addr: String,

        /// Optional auth token; if set, require Authorization: Bearer <token> (or x-sast-token).
        #[arg(long)]
        token: Option<String>,
    },

    /// Serve a mock DevOps Story API (compatible with RequirementProvider).
    ServeStory {
        /// Listening address (e.g. 127.0.0.1:9091).
        #[arg(long, default_value = "127.0.0.1:9091")]
        addr: String,

        /// Optional auth token; if set, require Authorization: Bearer <token> (or x-story-token).
        #[arg(long)]
        token: Option<String>,
    },
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_target(false)
        .init();

    let cli = Cli::parse();
    match cli.cmd {
        Command::ServeSast { addr, token } => {
            let addr = addr.parse()?;
            serve(addr, SastServerConfig { token }).await?;
        }
        Command::ServeStory { addr, token } => {
            let addr = addr.parse()?;
            tracing::info!(%addr, "Starting Mock DevOps Story server");
            serve(addr, SastServerConfig { token }).await?;
        }
    }

    Ok(())
}
