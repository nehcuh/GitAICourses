use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use tracing::{info, warn};

#[derive(Deserialize, Debug, Clone, Default)]
pub struct PromptsConfig {
    #[serde(default)]
    pub suggest_fix: SuggestFixConfig,
    #[serde(default)]
    pub secure_fix: SecureFixConfig,
    #[serde(default)]
    pub requirements_alignment: RequirementsAlignmentConfig,
}

#[derive(Deserialize, Debug, Clone)]
pub struct SuggestFixConfig {
    pub role: String,
    pub instructions: String,
    pub output_format: String,
}

impl Default for SuggestFixConfig {
    fn default() -> Self {
        Self {
            role: "You are a senior application security engineer. Produce targeted fix guidance.".to_string(),
            instructions: r#"- For each finding: explain root cause, propose fix steps, and show minimal code change or pseudo-diff.
- Do not invent code beyond provided snippets. If insufficient context, state what is missing.
- Keep output concise, structured per finding."#.to_string(),
            output_format: "Output format: list findings with fix summary and code suggestions (text or pseudo-diff). If unsure, ask for more context.".to_string(),
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
pub struct SecureFixConfig {
    pub role: String,
    pub rules: String,
    pub workflow: String,
}

impl Default for SecureFixConfig {
    fn default() -> Self {
        Self {
            role: "You are a secure coding assistant.".to_string(),
            rules: r#"Rules:
- Do not assume missing context.
- Prefer minimal, targeted changes.
- Preserve behavior unless the requirement says otherwise.
- Add tests when appropriate."#
                .to_string(),
            workflow: r#"Suggested workflow (using GitAI tools):
1) If findings are missing: call `scan_opengrep` on the changed files/snippet.
2) Call `architecture_summary` to understand blast radius.
3) If requirements are missing: call `github_issue_context`.
4) Call `suggest_fix` with vulnerabilities + requirements + architecture summary.
5) Produce a patch and explain how it fixes each finding."#
                .to_string(),
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
pub struct RequirementsAlignmentConfig {
    pub header: String,
}

impl Default for RequirementsAlignmentConfig {
    fn default() -> Self {
        Self {
            header: r#"You are implementing a change for a requirement.

Goals:
1) Match the acceptance criteria (AC) precisely.
2) Avoid scope creep.
3) If AC is missing/ambiguous, ask clarifying questions.

Process:
- If `RequirementContext` is not provided, fetch it first via `github_issue_context`.
- Convert AC items into a checklist.
- For each checklist item: point to the exact code change that satisfies it.
- If something cannot be satisfied with the current diff, explain and propose next steps."#
                .to_string(),
        }
    }
}

impl PromptsConfig {
    pub fn load() -> Self {
        // 1. Try project-local config (GITAI_ROOT or current dir)
        if let Some(root) = find_project_root() {
            let path = root.join(".gitai").join("prompts.toml");
            if path.exists()
                && let Some(cfg) = Self::load_from_path(&path)
            {
                info!("Loaded project-level prompt config from {}", path.display());
                return cfg;
            }
        }

        // 2. Try user-global config (~/.config/gitai/prompts.toml)
        if let Some(home) = dirs::home_dir() {
            let path = home.join(".config").join("gitai").join("prompts.toml");
            if path.exists()
                && let Some(cfg) = Self::load_from_path(&path)
            {
                info!("Loaded user-level prompt config from {}", path.display());
                return cfg;
            }
        }

        // 3. Fallback to built-in defaults
        Self::default()
    }

    fn load_from_path(path: &Path) -> Option<Self> {
        match fs::read_to_string(path) {
            Ok(content) => match toml::from_str(&content) {
                Ok(config) => Some(config),
                Err(e) => {
                    warn!("Failed to parse prompt config at {}: {}", path.display(), e);
                    None
                }
            },
            Err(e) => {
                warn!("Failed to read prompt config at {}: {}", path.display(), e);
                None
            }
        }
    }
}

fn find_project_root() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("GITAI_ROOT") {
        let v = v.trim().to_string();
        if !v.is_empty() {
            return Some(PathBuf::from(v));
        }
    }
    let mut current = std::env::current_dir().ok()?;
    loop {
        if current.join(".git").exists() || current.join(".gitai").exists() {
            return Some(current);
        }
        if !current.pop() {
            break;
        }
    }
    std::env::current_dir().ok()
}

// We need a simple home_dir function if `dirs` crate is not available.
// `gitai-mcp` does not depend on `dirs`.
// I should use `std::env::var("HOME")` or similar logic to avoid adding `dirs` dependency if possible,
// OR add `dirs` dependency.
// Given I just added `toml`, I can check if `dirs` is in workspace.
mod dirs {
    use std::path::PathBuf;
    pub fn home_dir() -> Option<PathBuf> {
        std::env::var("HOME").ok().map(PathBuf::from)
    }
}
