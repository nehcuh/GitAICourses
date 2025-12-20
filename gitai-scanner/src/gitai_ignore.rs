use crate::{FilteredFindings, Severity, SuppressedFinding, Vulnerability};
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const GITAIIGNORE_FILENAME: &str = ".gitaiignore";

#[derive(Debug, Error)]
pub enum GitAiIgnoreError {
    #[error("failed to read {path}: {error}")]
    Io { path: String, error: String },
}

#[derive(Debug, Clone)]
pub struct GitAiIgnoreLoad {
    pub path: PathBuf,
    pub ignore: GitAiIgnore,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitAiIgnore {
    rules: Vec<IgnoreRule>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct IgnoreRule {
    line: usize,
    kind: IgnoreRuleKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum IgnoreRuleKind {
    Id(IdPattern),
    PathPrefix(String),
    Severity(Severity),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum IdPattern {
    Exact(String),
    Prefix(String),
}

impl GitAiIgnore {
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn load_from_root(root: &Path) -> Result<Option<GitAiIgnoreLoad>, GitAiIgnoreError> {
        let path = root.join(GITAIIGNORE_FILENAME);
        if !path.exists() {
            return Ok(None);
        }
        let content = std::fs::read_to_string(&path).map_err(|e| GitAiIgnoreError::Io {
            path: path.display().to_string(),
            error: e.to_string(),
        })?;
        let (ignore, warnings) = GitAiIgnore::parse(&content);
        Ok(Some(GitAiIgnoreLoad { path, ignore, warnings }))
    }

    pub fn parse(text: &str) -> (GitAiIgnore, Vec<String>) {
        let mut ignore = GitAiIgnore::default();
        let mut warnings = Vec::new();

        for (idx, raw) in text.lines().enumerate() {
            let line_no = idx + 1;
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('#') || line.starts_with("//") {
                continue;
            }

            match parse_rule(line_no, line) {
                Ok(Some(rule)) => ignore.rules.push(rule),
                Ok(None) => {}
                Err(msg) => warnings.push(format!("line {line_no}: {msg}")),
            }
        }

        (ignore, warnings)
    }

    pub fn apply(&self, findings: Vec<Vulnerability>, root: Option<&Path>) -> FilteredFindings {
        if self.rules.is_empty() {
            return FilteredFindings { findings, suppressed: Vec::new() };
        }

        let mut out = Vec::with_capacity(findings.len());
        let mut suppressed = Vec::new();

        for f in findings {
            let file_for_match = normalize_file_for_match(&f.location.file, root);
            if let Some(reason) = self.suppression_reason(&f, &file_for_match) {
                suppressed.push(SuppressedFinding {
                    id: f.id.clone(),
                    severity: f.severity.clone(),
                    location: f.location.clone(),
                    reason,
                });
                continue;
            }
            out.push(f);
        }

        FilteredFindings { findings: out, suppressed }
    }

    fn suppression_reason(&self, finding: &Vulnerability, file_for_match: &str) -> Option<String> {
        for rule in &self.rules {
            match &rule.kind {
                IgnoreRuleKind::Id(pat) => {
                    if id_matches(pat, &finding.id) {
                        return Some(format!(
                            "id:{pat} (line {line})",
                            pat = pat,
                            line = rule.line
                        ));
                    }
                }
                IgnoreRuleKind::PathPrefix(prefix) => {
                    if file_for_match.starts_with(prefix) {
                        return Some(format!(
                            "path:{prefix} (line {line})",
                            prefix = prefix,
                            line = rule.line
                        ));
                    }
                }
                IgnoreRuleKind::Severity(sev) => {
                    if &finding.severity == sev {
                        return Some(format!(
                            "severity:{sev} (line {line})",
                            sev = severity_label(sev),
                            line = rule.line
                        ));
                    }
                }
            }
        }
        None
    }
}

fn parse_rule(line_no: usize, line: &str) -> std::result::Result<Option<IgnoreRule>, String> {
    let (key, value) = split_key_value(line);

    match key.as_str() {
        "id" | "rule" | "rule_id" | "check_id" => {
            let v = value.trim();
            if v.is_empty() {
                return Err("missing id value".to_string());
            }
            let pat = parse_id_pattern(v)?;
            Ok(Some(IgnoreRule { line: line_no, kind: IgnoreRuleKind::Id(pat) }))
        }
        "path" | "file" => {
            let v = value.trim();
            if v.is_empty() {
                return Err("missing path value".to_string());
            }
            let prefix = normalize_prefix(v);
            if prefix.is_empty() {
                return Err("path value is empty after normalization".to_string());
            }
            Ok(Some(IgnoreRule { line: line_no, kind: IgnoreRuleKind::PathPrefix(prefix) }))
        }
        "severity" | "sev" => {
            let v = value.trim();
            if v.is_empty() {
                return Err("missing severity value".to_string());
            }
            let sev = parse_severity(v)?;
            Ok(Some(IgnoreRule { line: line_no, kind: IgnoreRuleKind::Severity(sev) }))
        }
        _ => Err(format!("unknown rule key '{key}' (supported: id:, path:, severity:)", key = key)),
    }
}

fn split_key_value(line: &str) -> (String, String) {
    let raw = line.trim();

    let sep_pos = {
        let colon = raw.find(':');
        let eq = raw.find('=');
        match (colon, eq) {
            (Some(c), Some(e)) => Some(c.min(e)),
            (Some(c), None) => Some(c),
            (None, Some(e)) => Some(e),
            (None, None) => None,
        }
    };

    if let Some(pos) = sep_pos {
        let (k, v) = raw.split_at(pos);
        let v = v[1..].to_string();
        return (k.trim().to_ascii_lowercase(), v.trim().to_string());
    }

    let mut parts = raw.split_whitespace();
    let first = parts.next().unwrap_or_default();
    let rest: String = parts.collect::<Vec<_>>().join(" ");
    if rest.is_empty() {
        (first.trim().to_ascii_lowercase(), String::new())
    } else {
        (first.trim().to_ascii_lowercase(), rest.trim().to_string())
    }
}

fn parse_id_pattern(value: &str) -> std::result::Result<IdPattern, String> {
    let v = value.trim();
    if let Some(prefix) = v.strip_suffix('*') {
        let prefix = prefix.trim();
        if prefix.is_empty() {
            return Err("id prefix must not be empty".to_string());
        }
        return Ok(IdPattern::Prefix(prefix.to_string()));
    }
    Ok(IdPattern::Exact(v.to_string()))
}

fn id_matches(pat: &IdPattern, id: &str) -> bool {
    match pat {
        IdPattern::Exact(v) => id == v,
        IdPattern::Prefix(p) => id.starts_with(p),
    }
}

impl std::fmt::Display for IdPattern {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IdPattern::Exact(v) => write!(f, "{v}"),
            IdPattern::Prefix(p) => write!(f, "{p}*"),
        }
    }
}

fn normalize_prefix(prefix: &str) -> String {
    prefix
        .trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string()
}

fn normalize_file_for_match(file: &str, root: Option<&Path>) -> String {
    let raw = file.trim().replace('\\', "/");
    let raw = raw.trim_start_matches("./").to_string();

    let path = Path::new(&raw);
    if path.is_absolute()
        && let Some(root) = root
    {
        if let Ok(rel) = path.strip_prefix(root) {
            return rel
                .to_string_lossy()
                .replace('\\', "/")
                .trim_start_matches("./")
                .to_string();
        }

        if let (Ok(root_abs), Ok(path_abs)) = (root.canonicalize(), path.canonicalize())
            && let Ok(rel) = path_abs.strip_prefix(&root_abs)
        {
            return rel
                .to_string_lossy()
                .replace('\\', "/")
                .trim_start_matches("./")
                .to_string();
        }
    }

    raw
}

fn parse_severity(value: &str) -> std::result::Result<Severity, String> {
    let v = value.trim().to_ascii_lowercase();
    match v.as_str() {
        "critical" | "crit" => Ok(Severity::Critical),
        "high" => Ok(Severity::High),
        "medium" | "med" => Ok(Severity::Medium),
        "low" => Ok(Severity::Low),
        _ => Err(format!("unknown severity '{value}' (critical|high|medium|low)")),
    }
}

fn severity_label(sev: &Severity) -> &'static str {
    match sev {
        Severity::Critical => "critical",
        Severity::High => "high",
        Severity::Medium => "medium",
        Severity::Low => "low",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Location;

    fn vuln(id: &str, severity: Severity, file: &str, line: u32) -> Vulnerability {
        Vulnerability {
            id: id.to_string(),
            severity,
            title: "t".to_string(),
            description: "d".to_string(),
            remediation: "r".to_string(),
            location: Location { file: file.to_string(), line },
        }
    }

    #[test]
    fn parses_rules_with_warnings() {
        let input = r#"
        # comment
        id: G-001
        path: src/generated/
        severity: low
        unknown: x
        id: bad*
        "#;
        let (ignore, warnings) = GitAiIgnore::parse(input);
        assert_eq!(ignore.rules.len(), 4);
        assert!(warnings.iter().any(|w| w.contains("unknown rule key")));
        assert!(!warnings.iter().any(|w| w.contains("bad*")));
    }

    #[test]
    fn applies_suppressions_with_reasons() {
        let input = r#"
        id: G-001
        path: src/generated/
        severity: low
        "#;
        let (ignore, warnings) = GitAiIgnore::parse(input);
        assert!(warnings.is_empty());

        let findings = vec![
            vuln("G-001", Severity::High, "src/main.rs", 1),
            vuln("G-002", Severity::Low, "src/main.rs", 2),
            vuln("G-003", Severity::High, "src/generated/out.rs", 3),
            vuln("G-004", Severity::High, "src/lib.rs", 4),
        ];
        let filtered = ignore.apply(findings, None);
        assert_eq!(filtered.findings.len(), 1);
        assert_eq!(filtered.findings[0].id, "G-004");
        assert_eq!(filtered.suppressed.len(), 3);
        assert!(
            filtered
                .suppressed
                .iter()
                .any(|s| s.id == "G-001" && s.reason.starts_with("id:G-001"))
        );
        assert!(
            filtered
                .suppressed
                .iter()
                .any(|s| s.id == "G-002" && s.reason.starts_with("severity:low"))
        );
        assert!(
            filtered
                .suppressed
                .iter()
                .any(|s| s.id == "G-003" && s.reason.starts_with("path:src/generated/"))
        );
    }

    #[test]
    fn path_prefix_matches_after_stripping_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let abs_file = root.join("src/main.rs");
        std::fs::create_dir_all(abs_file.parent().unwrap()).unwrap();
        std::fs::write(&abs_file, "x").unwrap();

        let input = "path: src/";
        let (ignore, warnings) = GitAiIgnore::parse(input);
        assert!(warnings.is_empty());

        let findings = vec![vuln("G-004", Severity::High, &abs_file.display().to_string(), 1)];
        let filtered = ignore.apply(findings, Some(root));
        assert!(filtered.findings.is_empty());
        assert_eq!(filtered.suppressed.len(), 1);
    }
}
