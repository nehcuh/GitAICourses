//! 内置 MCP 工具实现
//!
//! 提供常用的工具实现。

pub mod echo;
pub mod mock_scan;
pub mod architecture;

// 重新导出常用工具
pub use echo::EchoTool;
pub use mock_scan::MockScanTool;
pub use architecture::{ArchitectureTool, ArchitectureGraphTool};
