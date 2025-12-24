#!/usr/bin/env python3
"""
GitAI Environment Setup Script

This script checks and configures the environment for GitAI:
1. Checks if Opengrep (scan-opengrep) is installed.
2. Checks/Downloads Semgrep rules to ~/.cache/gitai/semgrep-rules.
3. Checks/Writes default Tree-sitter queries to ~/.cache/gitai/queries (or $GITAI_QUERIES_DIR).

Usage:
    python3 scripts/setup_env.py
"""

import os
import shutil
import subprocess
import sys
import urllib.request
from pathlib import Path

# --- Configuration ---
CACHE_DIR = Path.home() / ".cache" / "gitai"
RULES_DIR = CACHE_DIR / "semgrep-rules"
QUERIES_DIR = Path(os.environ.get("GITAI_QUERIES_DIR", str(CACHE_DIR / "queries")))

# Default Tree-sitter import queries (embedded here for bootstrapping)
# These match the defaults in gitai-core/src/graph/ast_parser.rs
DEFAULT_IMPORT_QUERIES = {
    "rust": """
(use_declaration
    argument: (scoped_identifier) @import)
(use_declaration
    argument: (identifier) @import)
""",
    "python": """
(import_statement
    name: (dotted_name) @import)
(import_from_statement
    module_name: (dotted_name) @from_module)
""",
    "c": """
(preproc_include
    path: (_) @import)
""",
    "cpp": """
(preproc_include
    path: (_) @import)
""",
    "go": """
(import_spec
    path: (string_literal) @import)
""",
    "java": """
(import_declaration
    (scoped_identifier) @import)
""",
    "typescript": """
(import_statement
    source: (string) @import)
"""
}

# Rust symbol-level queries (v3 semantic graph)
# These match the defaults in gitai-core/src/graph/rust_semantic.rs
DEFAULT_RUST_SYMBOLS_QUERY = r"""
; Function/method definitions
(function_item
  name: (identifier) @symbol.name) @symbol.def
"""

DEFAULT_RUST_CALLS_QUERY = r"""
; Direct function call: foo()
(call_expression
  function: (identifier) @call.name) @call.expr

; Qualified call: foo::bar()
(call_expression
  function: (scoped_identifier) @call.name) @call.expr

; Method call: foo.bar()
(call_expression
  function: (field_expression
    field: (field_identifier) @call.name)) @call.expr
"""

# Example Semgrep rule URL (using a popular open source set or a placeholder)
# For now, we'll download a basic security set if possible, or just create a placeholder
SEMGREP_RULES_REPO_ZIP = "https://github.com/semgrep/semgrep-rules/archive/refs/heads/develop.zip"

def print_status(msg, status="INFO"):
    colors = {
        "INFO": "\033[94m",  # Blue
        "OK": "\033[92m",    # Green
        "WARN": "\033[93m",  # Yellow
        "ERR": "\033[91m",   # Red
        "END": "\033[0m",
    }
    print(f"{colors.get(status, '')}[{status}] {msg}{colors['END']}")

def check_opengrep():
    print_status("Checking for Opengrep (opengrep)...")
    # Check for 'opengrep' or 'semgrep' (fallback)
    path = shutil.which("opengrep") or shutil.which("semgrep")
    if path:
        print_status(f"Found Opengrep/Semgrep at: {path}", "OK")
        return True
    else:
        print_status("Opengrep not found in PATH.", "WARN")
        print_status("  To install: brew install opengrep (or pip install semgrep)", "INFO")
        return False

# Repo URL for Nvim-treesitter
NVIM_TREESITTER_REPO = "https://github.com/nvim-treesitter/nvim-treesitter.git"
REPOS_DIR = CACHE_DIR / "repos"

def update_nvim_treesitter_repo():
    repo_dir = REPOS_DIR / "nvim-treesitter"
    if not repo_dir.exists():
        print_status("Cloning nvim-treesitter repository...", "INFO")
        REPOS_DIR.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            ["git", "clone", "--depth", "1", NVIM_TREESITTER_REPO, str(repo_dir)],
            check=True
        )
    else:
        print_status("Updating nvim-treesitter repository...", "INFO")
        subprocess.run(["git", "pull"], cwd=repo_dir, check=False) # specific check=False to avoid failure on network issues if already exists
    return repo_dir

def setup_queries():
    print_status("Configuring Tree-sitter queries...")
    QUERIES_DIR.mkdir(parents=True, exist_ok=True)
    
    # 1. Clone/Update nvim-treesitter
    try:
        repo_dir = update_nvim_treesitter_repo()
        runtime_queries = repo_dir / "runtime" / "queries"
    except Exception as e:
        print_status(f"Failed to clone/update nvim-treesitter: {e}", "WARN")
        runtime_queries = None

    for lang, default_import_query in DEFAULT_IMPORT_QUERIES.items():
        lang_dir = QUERIES_DIR / lang
        lang_dir.mkdir(exist_ok=True)
        
        # 2. Copy queries from nvim-treesitter if available
        if runtime_queries and (runtime_queries / lang).exists():
            print_status(f"Copying community queries for {lang}...", "INFO")
            src_dir = runtime_queries / lang
            for scm in src_dir.glob("*.scm"):
                shutil.copy2(scm, lang_dir / scm.name)
        
        # 3. Ensure imports.scm exists (using our specialized default if not present)
        # Note: We overwrite/create imports.scm only if it doesn't exist, preserving user custom logic.
        # But wait, we just copied files. nvim-treesitter usually DOES NOT have imports.scm.
        # So we check again.
        import_file = lang_dir / "imports.scm"
        if not import_file.exists():
            print_status(f"Writing default imports.scm for {lang}...", "INFO")
            import_file.write_text(default_import_query.strip() + "\n")

    # Rust symbol-level query pack (v3)
    rust_dir = QUERIES_DIR / "rust"
    rust_dir.mkdir(exist_ok=True)
    symbols_file = rust_dir / "symbols.scm"
    if not symbols_file.exists():
        print_status("Writing default symbols.scm for rust...", "INFO")
        symbols_file.write_text(DEFAULT_RUST_SYMBOLS_QUERY.strip() + "\n")

    calls_file = rust_dir / "calls.scm"
    if not calls_file.exists():
        print_status("Writing default calls.scm for rust...", "INFO")
        calls_file.write_text(DEFAULT_RUST_CALLS_QUERY.strip() + "\n")

    print_status(f"Queries configured in {QUERIES_DIR}", "OK")

def setup_semgrep_rules():
    print_status("Checking Semgrep rules...")
    RULES_DIR.mkdir(parents=True, exist_ok=True)
    
    # Check if directory is empty
    if not any(RULES_DIR.iterdir()):
        print_status("Rules directory is empty. Attempting to fetch basic rules...", "WARN")
        # In a real scenario, we might git clone or unzip a rule pack.
        # For this exercise, let's create a minimal rule file to ensure the scanner works.
        
        demo_rule = """
rules:
  - id: gitai-demo-rule
    patterns:
      - pattern: "TODO"
    message: "Found a TODO"
    languages: [rust, python, go, java, c, cpp, ts]
    severity: INFO
"""
        (RULES_DIR / "demo.yml").write_text(demo_rule)
        print_status(f"Created demo rule in {RULES_DIR}", "OK")
        print_status("  (Note: You can populate this directory with real Semgrep rules)", "INFO")
    else:
        print_status(f"Rules found in {RULES_DIR}", "OK")

def setup_config_templates():
    print_status("Checking configuration templates...")
    CONFIG_DIR = Path.home() / ".config" / "gitai"
    CONFIG_DIR.mkdir(parents=True, exist_ok=True)

    llm_toml = CONFIG_DIR / "llm.toml"
    if not llm_toml.exists():
        content = """# GitAI LLM Configuration
# Place this file in ~/.config/gitai/llm.toml

# api_key = "sk-..."
# base_url = "https://api.openai.com/v1"
# model = "gpt-3.5-turbo"
# temperature = 0.2
"""
        llm_toml.write_text(content)
        print_status(f"Created LLM config template at {llm_toml}", "OK")
    else:
        print_status(f"LLM config exists at {llm_toml}", "INFO")

    prompts_toml = CONFIG_DIR / "prompts.toml"
    if not prompts_toml.exists():
        content = """# GitAI Prompts Configuration
# Place this file in ~/.config/gitai/prompts.toml

[suggest_fix]
role = "You are a senior application security engineer. Produce targeted fix guidance."
instructions = \"\"\"
- For each finding: explain root cause, propose fix steps, and show minimal code change or pseudo-diff.
- Do not invent code beyond provided snippets. If insufficient context, state what is missing.
- Keep output concise, structured per finding.
\"\"\"
output_format = "Output format: list findings with fix summary and code suggestions (text or pseudo-diff). If unsure, ask for more context."

[secure_fix]
role = "You are a secure coding assistant."
rules = \"\"\"
Rules:
- Do not assume missing context.
- Prefer minimal, targeted changes.
- Preserve behavior unless the requirement says otherwise.
- Add tests when appropriate.
\"\"\"
workflow = \"\"\"
Suggested workflow (using GitAI tools):
1) If findings are missing: call `scan_opengrep` on the changed files/snippet.
2) Call `architecture_summary` to understand blast radius.
3) If requirements are missing: call `github_issue_context`.
4) Call `suggest_fix` with vulnerabilities + requirements + architecture summary.
5) Produce a patch and explain how it fixes each finding.
\"\"\"

[requirements_alignment]
header = \"\"\"
You are implementing a change for a requirement.

Goals:
1) Match the acceptance criteria (AC) precisely.
2) Avoid scope creep.
3) If AC is missing/ambiguous, ask clarifying questions.

Process:
- If `RequirementContext` is not provided, fetch it first via `github_issue_context`.
- Convert AC items into a checklist.
- For each checklist item: point to the exact code change that satisfies it.
- If something cannot be satisfied with the current diff, explain and propose next steps.
\"\"\"
"""
        prompts_toml.write_text(content)
        print_status(f"Created Prompts config template at {prompts_toml}", "OK")
    else:
        print_status(f"Prompts config exists at {prompts_toml}", "INFO")

def main():
    print_status("Starting GitAI Environment Setup...", "INFO")
    
    # 1. Check Opengrep
    has_opengrep = check_opengrep()
    
    # 2. Setup Queries
    setup_queries()
    
    # 3. Setup Rules
    setup_semgrep_rules()

    # 4. Setup Config Templates
    setup_config_templates()
    
    print_status("-" * 40)
    print_status("Setup complete!", "OK")
    
    if not has_opengrep:
        print_status("Reminder: Install Opengrep for full scanning capabilities.", "WARN")

if __name__ == "__main__":
    main()
