use gitai_scanner::Vulnerability;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use tracing::warn;

pub fn snippet_from_source(source: &str, line: u32, context_lines: usize) -> String {
    if context_lines == 0 {
        return String::new();
    }

    let start = line.saturating_sub(context_lines as u32).max(1);
    let end = line.saturating_add(context_lines as u32);

    let mut buf = String::new();
    for (idx, text) in source.lines().enumerate() {
        let ln = (idx + 1) as u32;
        if ln >= start && ln <= end {
            buf.push_str(&format!("{ln:>4} | {text}\n"));
        }
    }
    buf
}

pub fn read_snippet(path: &Path, line: u32, context_lines: usize) -> Option<String> {
    let src = std::fs::read_to_string(path).ok()?;
    let snippet = snippet_from_source(&src, line, context_lines);
    if snippet.trim().is_empty() { None } else { Some(snippet) }
}

pub fn read_snippet_under_root(
    root: &Path,
    file: &str,
    line: u32,
    context_lines: usize,
) -> Option<String> {
    if context_lines == 0 {
        return None;
    }

    let root = match root.canonicalize() {
        Ok(r) => r,
        Err(e) => {
            warn!("read_snippet: root canonicalize failed: {}", e);
            return None;
        }
    };

    let file_path = PathBuf::from(file);
    let abs = if file_path.is_absolute() { file_path } else { root.join(file_path) };
    let abs = match abs.canonicalize() {
        Ok(a) => a,
        Err(e) => {
            warn!("read_snippet: file canonicalize failed: {:?} ({})", abs, e);
            return None;
        }
    };

    if !abs.starts_with(&root) {
        warn!("read_snippet: security check failed: {:?} not in {:?}", abs, root);
        return None;
    }

    read_snippet(&abs, line, context_lines)
}

pub fn snippets_for_findings_under_root(
    root: &Path,
    findings: &[Vulnerability],
    context_lines: usize,
) -> HashMap<String, String> {
    let mut by_file: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for f in findings {
        by_file
            .entry(f.location.file.clone())
            .or_default()
            .push(f.location.line);
    }

    let mut out = HashMap::new();
    for (file, lines) in by_file {
        let path = root.join(&file);
        let src = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(_) => continue,
        };

        let mut wanted: HashSet<u32> = HashSet::new();
        for line in lines {
            let start = line.saturating_sub(context_lines as u32);
            let end = line.saturating_add(context_lines as u32);
            for ln in start..=end {
                wanted.insert(ln);
            }
        }

        let mut buf = String::new();
        for (idx, text) in src.lines().enumerate() {
            let ln = (idx + 1) as u32;
            if wanted.contains(&ln) {
                buf.push_str(&format!("{ln:>4} | {text}\n"));
            }
        }
        if !buf.trim().is_empty() {
            out.insert(file, buf);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippet_from_source_handles_bounds() {
        let src = "a\nb\nc\nd\ne\n";

        let s1 = snippet_from_source(src, 1, 2);
        assert!(s1.contains("   1 | a"));
        assert!(s1.contains("   2 | b"));
        assert!(s1.contains("   3 | c"));
        assert!(!s1.contains("   4 | d"));

        let s2 = snippet_from_source(src, 5, 2);
        assert!(!s2.contains("   1 | a"));
        assert!(s2.contains("   3 | c"));
        assert!(s2.contains("   4 | d"));
        assert!(s2.contains("   5 | e"));
    }

    #[test]
    fn snippet_from_source_zero_context_is_empty() {
        let src = "a\nb\n";
        assert_eq!(snippet_from_source(src, 1, 0), "");
    }
}
