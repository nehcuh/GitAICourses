use std::sync::Arc;

use clap::{Parser, Subcommand};
use gitai_mcp::{
    ArchitectureGraphTool, ArchitectureTool, EchoTool, JsonlValidateTool, McpServer, MockScanTool,
    ServerConfig, SuggestFixTool, ToolRegistry, handshake::ServerCapabilities,
};
use gitai_web::{AppState, ArchStore, ScanStore, serve as web_serve};
use tracing::{error, info};
use tracing_subscriber::{EnvFilter, fmt};

#[derive(Parser, Debug)]
#[command(name = "gitai-cli", about = "GitAI MCP/Web entrypoint", version, author)]
struct Cli {
    /// 全局日志级别 (trace, debug, info, warn, error)
    #[arg(long, default_value = "info", global = true)]
    log_level: String,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// 启动 MCP 服务器 (stdio)
    Mcp {
        /// 协议版本
        #[arg(long, default_value = "2024-11-05")]
        protocol_version: String,
        /// 服务器名称
        #[arg(long, default_value = "GitAI-MCP-Server")]
        name: String,
        /// 服务器版本
        #[arg(long, default_value = env!("CARGO_PKG_VERSION"))]
        version: String,
        /// 仅处理一条消息后退出（便于测试）
        #[arg(long)]
        once: bool,
        /// 自动架构分析时是否采集 git 变更（映射 include_git_changes）
        #[arg(long, default_value_t = true)]
        include_git_changes: bool,
    },
    /// 启动 Web 服务 (预留)
    Web {
        /// 监听地址
        #[arg(long, default_value = "127.0.0.1:8080")]
        addr: String,
    },
}

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        eprintln!("{err}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    init_tracing(&cli.log_level)?;

    match cli.command {
        Commands::Mcp { protocol_version, name, version, once, include_git_changes } => {
            run_mcp(protocol_version, name, version, once, include_git_changes)
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?
        }
        Commands::Web { addr } => {
            let addr: std::net::SocketAddr = addr.parse()?;
            let state = AppState {
                name: "GitAI-Web".to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                store: ScanStore::with_persistence(
                    std::env::var("SCAN_STORE_PATH")
                        .ok()
                        .map(std::path::PathBuf::from),
                ),
                ingest_token: std::env::var("SCAN_INGEST_TOKEN").ok(),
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
            };
            web_serve(addr, state).await?;
        }
    }

    Ok(())
}

fn init_tracing(level: &str) -> Result<(), Box<dyn std::error::Error>> {
    let env_filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new(level))
        .unwrap_or_else(|_| EnvFilter::new("info"));

    fmt()
        .with_env_filter(env_filter)
        .with_writer(std::io::stderr)
        .init();
    Ok(())
}

async fn run_mcp(
    protocol_version: String,
    name: String,
    version: String,
    once: bool,
    include_git_changes: bool,
) -> gitai_mcp::Result<()> {
    let config = ServerConfig {
        name: name.clone(),
        version: version.clone(),
        protocol_version: protocol_version.clone(),
        capabilities: ServerCapabilities::default(),
    };

    let mut server = McpServer::new(config);
    register_default_tools(server.tool_registry_mut(), include_git_changes)?;

    info!(%protocol_version, %name, %version, "MCP server ready on stdio");

    if once {
        server.run_once().await?;
        return Ok(());
    }

    loop {
        match server.run_once().await {
            Ok(_) => continue,
            Err(err) => {
                error!(%err, "Failed to process MCP message");
                return Err(err);
            }
        }
    }
}

fn register_default_tools(
    registry: &mut ToolRegistry,
    include_git_changes: bool,
) -> gitai_mcp::Result<()> {
    registry.register(Arc::new(EchoTool::new()))?;
    registry.register(Arc::new(MockScanTool::new()))?;
    registry.register(Arc::new(SuggestFixTool::new()))?;
    registry.register(Arc::new(JsonlValidateTool::new()))?;
    let mut arch = ArchitectureTool::new();
    arch.set_include_git_changes(include_git_changes);
    registry.register(Arc::new(arch))?;
    let mut arch_graph = ArchitectureGraphTool::new();
    arch_graph.set_include_git_changes(include_git_changes);
    registry.register(Arc::new(arch_graph))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_mcp_defaults() {
        let cli = Cli::try_parse_from(["gitai-cli", "mcp"]).unwrap();
        match cli.command {
            Commands::Mcp { protocol_version, name, version, once, include_git_changes } => {
                assert_eq!(protocol_version, "2024-11-05");
                assert_eq!(name, "GitAI-MCP-Server");
                assert_eq!(version, env!("CARGO_PKG_VERSION"));
                assert!(!once);
                assert!(include_git_changes);
            }
            _ => panic!("Expected MCP command"),
        }
    }

    #[test]
    fn parse_web_with_addr() {
        let cli = Cli::try_parse_from(["gitai-cli", "web", "--addr", "0.0.0.0:3000"]).unwrap();
        match cli.command {
            Commands::Web { addr } => assert_eq!(addr, "0.0.0.0:3000"),
            _ => panic!("Expected Web command"),
        }
    }
}
