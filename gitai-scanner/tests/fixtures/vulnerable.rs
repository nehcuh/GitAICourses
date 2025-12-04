// 包含安全漏洞的示例代码，用于测试扫描引擎

use std::process::Command;

// 硬编码密钥 - 应该被检测为安全漏洞
const API_KEY: &str = "sk-1234567890abcdef";
const DATABASE_PASSWORD: &str = "admin123";

// SQL 注入风险
pub fn unsafe_query(user_input: &str) -> String {
    format!("SELECT * FROM users WHERE name = '{}'", user_input)
}

// 命令注入风险
pub fn unsafe_exec(user_command: &str) {
    Command::new("sh")
        .arg("-c")
        .arg(user_command)
        .spawn()
        .expect("Failed to execute");
}

// 路径遍历风险
pub fn unsafe_file_read(filename: &str) -> std::io::Result<String> {
    std::fs::read_to_string(filename)
}
