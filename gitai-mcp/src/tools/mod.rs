//! 内置 MCP 工具实现
//!
//! 提供常用的工具实现。

pub mod architecture;
pub mod devops_story;
pub mod echo;
pub mod github_issue;
pub mod jsonl;
pub mod mock_scan;
pub mod suggest_fix;

// 重新导出常用工具
pub use architecture::{ArchitectureGraphTool, ArchitectureTool};
pub use devops_story::FetchDevOpsStoryTool;
pub use echo::EchoTool;
pub use github_issue::GitHubIssueContextTool;
pub use jsonl::JsonlValidateTool;
pub use mock_scan::MockScanTool;
pub use suggest_fix::SuggestFixTool;
