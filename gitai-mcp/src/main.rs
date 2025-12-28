use std::sync::Arc;

use clap::Parser;
use tracing::{error, info};
use tracing_subscriber::{EnvFilter, fmt};

use gitai_mcp::{
    ArchitectureGraphTool, ArchitectureTool, EchoTool, GitHubIssueContextTool, IdeGuardTool,
    JsonlValidateTool, McpServer, MockScanTool, PatchValidateTool, RequirementAlignmentPrompt,
    ResourceInfo, ScanCodeTool, SecureFixPrompt, ServerConfig, SuggestFixTool, ToolRegistry,
    handshake::ServerCapabilities,
};

#[derive(Parser, Debug)]
#[command(
    name = "gitai-mcp",
    about = "GitAI MCP server (stdio)",
    version,
    author,
    disable_version_flag = true
)]
struct Cli {
    /// 全局日志级别 (trace, debug, info, warn, error)
    #[arg(long, default_value = "info")]
    log_level: String,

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
    #[arg(long, default_value_t = true, num_args = 0..=1, default_missing_value = "true")]
    include_git_changes: bool,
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

    let config = ServerConfig {
        name: cli.name.clone(),
        version: cli.version.clone(),
        protocol_version: cli.protocol_version.clone(),
        capabilities: ServerCapabilities::default(),
    };

    let mut server = McpServer::new(config);
    register_default_tools(server.tool_registry_mut(), cli.include_git_changes)?;
    register_default_resources_and_prompts(&mut server)?;

    info!(
        protocol_version = %cli.protocol_version,
        name = %cli.name,
        version = %cli.version,
        "MCP server ready on stdio"
    );

    if cli.once {
        server.run_once().await?;
        return Ok(());
    }

    loop {
        match server.run_once().await {
            Ok(_) => continue,
            Err(err) => {
                error!(%err, "Failed to process MCP message");
                return Err(Box::new(err));
            }
        }
    }
}

fn init_tracing(level: &str) -> Result<(), Box<dyn std::error::Error>> {
    let env_filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new(level))
        .unwrap_or_else(|_| EnvFilter::new("info"))
        .add_directive("gitai_mcp=info".parse().unwrap())
        .add_directive("gitai_core=info".parse().unwrap())
        .add_directive("gitai_scanner=info".parse().unwrap())
        .add_directive("gitai_services=info".parse().unwrap());

    fmt()
        .with_env_filter(env_filter)
        .with_writer(std::io::stderr)
        .init();

    Ok(())
}

fn register_default_tools(
    registry: &mut ToolRegistry,
    include_git_changes: bool,
) -> gitai_mcp::Result<()> {
    registry.register(Arc::new(EchoTool::new()))?;
    registry.register(Arc::new(ScanCodeTool::new()))?;
    registry.register(Arc::new(MockScanTool::new()))?;
    registry.register(Arc::new(SuggestFixTool::new()))?;
    registry.register(Arc::new(PatchValidateTool::new()))?;
    registry.register(Arc::new(IdeGuardTool::new()))?;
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
