use std::sync::Arc;

use clap::{Parser, Subcommand};
use gitai_mcp::{
    ArchitectureGraphTool, ArchitectureTool, EchoTool, GitHubIssueContextTool, JsonlValidateTool,
    McpServer, MockScanTool, RequirementAlignmentPrompt, ResourceInfo, SecureFixPrompt,
    ServerConfig, SuggestFixTool, ToolRegistry, handshake::ServerCapabilities,
};
use gitai_web::{AppState, ArchStore, GuardStore, ScanStore, llm::LlmClient, serve as web_serve};
use serde::Deserialize;
use tracing::{error, info, warn};
use tracing_subscriber::{EnvFilter, fmt};

mod github_writeback;
mod guard;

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
    /// 运行 Guard（扫描→结构→需求→修复提示→决策）
    Guard(guard::GuardCmd),
    /// 安装/检查依赖 (scan rules, opengrep)
    Setup,
}

#[tokio::main]
async fn main() {
    match run().await {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    }
}

async fn run() -> Result<i32, Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    init_tracing(&cli.log_level)?;

    match cli.command {
        Commands::Mcp { protocol_version, name, version, once, include_git_changes } => {
            run_mcp(protocol_version, name, version, once, include_git_changes)
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
            Ok(0)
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
            web_serve(addr, state).await?;
            Ok(0)
        }
        Commands::Guard(cmd) => {
            let outcome = guard::execute_guard(&cmd)
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;

            let mut wrote_anything = false;
            if matches!(cmd.format, guard::OutputFormat::Human | guard::OutputFormat::Both) {
                println!("{}", guard::render_human(&outcome.report));
                wrote_anything = true;
            }
            if matches!(cmd.format, guard::OutputFormat::Json | guard::OutputFormat::Both) {
                let json = guard::render_json(&outcome.report)?;
                if wrote_anything {
                    println!();
                }
                println!("{json}");
            }
            if let Some(path) = &cmd.output_json {
                let json = guard::render_json(&outcome.report)?;
                std::fs::write(path, json)?;
            }

            Ok(outcome.exit_code)
        }
        Commands::Setup => match gitai_scanner::setup::ensure_opengrep_available().await {
            Ok(path) => {
                info!("Opengrep is available at: {}", path.display());
                Ok(0)
            }
            Err(e) => {
                error!("Setup failed: {}", e);
                Err(Box::new(e))
            }
        },
    }
}

fn init_tracing(level: &str) -> Result<(), Box<dyn std::error::Error>> {
    let env_filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new(level))
        .unwrap_or_else(|_| EnvFilter::new("info"))
        .add_directive("gitai_cli=info".parse().unwrap())
        .add_directive("gitai_scanner=info".parse().unwrap())
        .add_directive("gitai_web=info".parse().unwrap())
        .add_directive("gitai_mcp=info".parse().unwrap());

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
    register_default_resources_and_prompts(&mut server)?;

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
    registry.register(Arc::new(GitHubIssueContextTool::new()))?;
    let mut arch = ArchitectureTool::new();
    arch.set_include_git_changes(include_git_changes);
    registry.register(Arc::new(arch))?;
    let mut arch_graph = ArchitectureGraphTool::new();
    arch_graph.set_include_git_changes(include_git_changes);
    registry.register(Arc::new(arch_graph))?;
    Ok(())
}

fn register_default_resources_and_prompts(server: &mut McpServer) -> gitai_mcp::Result<()> {
    let root = infer_root();

    server.resource_registry_mut().register_file(
        ResourceInfo {
            uri: "gitai://docs/project_brief".to_string(),
            name: "Project Brief".to_string(),
            description: Some("Repository overview (docs/PROJECT_BRIEF.md)".to_string()),
            mime_type: Some("text/markdown".to_string()),
        },
        &root,
        "docs/PROJECT_BRIEF.md",
    )?;

    server.resource_registry_mut().register_file(
        ResourceInfo {
            uri: "gitai://docs/course_roadmap".to_string(),
            name: "Course Roadmap".to_string(),
            description: Some("Course roadmap (docs/课程路线图_模块化渐进建设.md)".to_string()),
            mime_type: Some("text/markdown".to_string()),
        },
        &root,
        "docs/课程路线图_模块化渐进建设.md",
    )?;

    server.resource_registry_mut().register_file(
        ResourceInfo {
            uri: "gitai://docs/github_integration".to_string(),
            name: "GitHub Integration Design".to_string(),
            description: Some(
                "GitHub integration design (docs/设计_GitHub接口对接.md)".to_string(),
            ),
            mime_type: Some("text/markdown".to_string()),
        },
        &root,
        "docs/设计_GitHub接口对接.md",
    )?;

    server.resource_registry_mut().register_file(
        ResourceInfo {
            uri: "gitai://docs/gitaiignore".to_string(),
            name: "False Positive Management (.gitaiignore)".to_string(),
            description: Some(
                "How to use .gitaiignore (docs/使用_.gitaiignore误报管理.md)".to_string(),
            ),
            mime_type: Some("text/markdown".to_string()),
        },
        &root,
        "docs/使用_.gitaiignore误报管理.md",
    )?;

    server
        .prompt_registry_mut()
        .register(Arc::new(RequirementAlignmentPrompt))?;
    server
        .prompt_registry_mut()
        .register(Arc::new(SecureFixPrompt))?;

    Ok(())
}

fn infer_root() -> std::path::PathBuf {
    if let Ok(v) = std::env::var("GITAI_ROOT") {
        let v = v.trim().to_string();
        if !v.is_empty() {
            return std::path::PathBuf::from(v);
        }
    }
    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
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

    #[test]
    fn parse_guard_defaults() {
        let cli = Cli::try_parse_from(["gitai-cli", "guard"]).unwrap();
        match cli.command {
            Commands::Guard(cmd) => {
                assert_eq!(cmd.root, ".");
                assert!(cmd.changed.is_empty());
                assert!(!cmd.no_git_auto);
                assert!(cmd.github_repo.is_none());
                assert!(cmd.github_issue.is_none());
                assert!(!cmd.github_issue_auto);
                assert_eq!(cmd.github_issue_strategy, guard::IssueAutoStrategy::First);
                assert!(cmd.github_api_base.is_none());
                assert!(cmd.github_pr.is_none());
                assert!(!cmd.github_comment);
                assert!(!cmd.github_comment_strict);
                assert!(!cmd.github_check);
                assert!(!cmd.github_check_strict);
                assert_eq!(cmd.fail_on, guard::FailOnArg::High);
                assert_eq!(cmd.format, guard::OutputFormat::Both);
                assert!(cmd.output_json.is_none());
            }
            _ => panic!("Expected Guard command"),
        }
    }
}
