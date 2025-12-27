use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use tracing::{error, info};
use tracing_subscriber::{EnvFilter, fmt};

mod github_writeback;
mod guard;

#[derive(Parser, Debug)]
#[command(name = "gitai", about = "GitAI MCP/Web entrypoint", version, author)]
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
        #[arg(long, default_value_t = true, num_args = 0..=1, default_missing_value = "true")]
        include_git_changes: bool,
    },
    /// 启动 Web 服务 (预留)
    Web {
        /// 监听地址
        #[arg(long, default_value = "127.0.0.1:8080")]
        addr: String,
    },
    /// 运行 Guard（扫描→结构→需求→修复提示→决策）
    Guard(Box<guard::GuardCmd>),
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
            let mut args = Vec::new();
            args.push(format!("--log-level={}", cli.log_level));
            args.push(format!("--protocol-version={protocol_version}"));
            args.push(format!("--name={name}"));
            args.push(format!("--version={version}"));
            if once {
                args.push("--once".to_string());
            }
            args.push(format!("--include-git-changes={include_git_changes}"));

            exec_sibling_bin("gitai-mcp", &args)
        }
        Commands::Web { addr } => {
            let mut args = Vec::new();
            args.push(format!("--log-level={}", cli.log_level));
            args.push(format!("--addr={addr}"));
            exec_sibling_bin("gitai-web", &args)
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

fn exec_sibling_bin(name: &str, args: &[String]) -> Result<i32, Box<dyn std::error::Error>> {
    let bin = sibling_bin_path(name)?;
    let mut cmd = std::process::Command::new(&bin);
    cmd.args(args);

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = cmd.exec();
        Err(Box::new(err))
    }

    #[cfg(not(unix))]
    {
        let status = cmd.status()?;
        Ok(status.code().unwrap_or(1))
    }
}

fn sibling_bin_path(name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().unwrap_or(Path::new("."));
    let candidate = dir.join(name);

    #[cfg(windows)]
    {
        let mut candidate = candidate;
        candidate.set_extension("exe");
        return Ok(candidate);
    }

    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_mcp_defaults() {
        let cli = Cli::try_parse_from(["gitai", "mcp"]).unwrap();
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
        let cli = Cli::try_parse_from(["gitai", "web", "--addr", "0.0.0.0:3000"]).unwrap();
        match cli.command {
            Commands::Web { addr } => assert_eq!(addr, "0.0.0.0:3000"),
            _ => panic!("Expected Web command"),
        }
    }

    #[test]
    fn parse_guard_defaults() {
        let cli = Cli::try_parse_from(["gitai", "guard"]).unwrap();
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
