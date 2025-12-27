use std::path::PathBuf;

/// Normalize common IDE-provided path payloads into a filesystem path string.
///
/// Supports:
/// - plain paths: `/a/b`, `a/b`
/// - file URIs: `file:///a/b`, `file://localhost/a/b`
/// - Markdown links: `[@Name](file:///a/b)`
pub fn normalize_path_input(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return String::new();
    }

    if let Some(uri) = extract_markdown_file_uri(raw) {
        return file_uri_to_path(&uri).unwrap_or_else(|| raw.to_string());
    }

    if raw.starts_with("file://") {
        return file_uri_to_path(raw).unwrap_or_else(|| raw.to_string());
    }

    raw.to_string()
}

pub fn normalize_pathbuf_input(raw: &str) -> PathBuf {
    PathBuf::from(normalize_path_input(raw))
}

fn extract_markdown_file_uri(raw: &str) -> Option<String> {
    // Expect a shape like: [label](file:///path)
    let open = raw.find('(')?;
    let close = raw.rfind(')')?;
    if close <= open + 1 {
        return None;
    }
    let inner = raw[open + 1..close].trim();
    if inner.starts_with("file://") { Some(inner.to_string()) } else { None }
}

fn file_uri_to_path(uri: &str) -> Option<String> {
    let uri = uri.trim();
    if !uri.starts_with("file://") {
        return None;
    }
    let mut rest = &uri["file://".len()..];

    // Handle localhost prefix: file://localhost/path
    if rest.starts_with("localhost/") {
        rest = &rest["localhost/".len()..];
    }

    // Normalize: collapse multiple leading slashes to a single one
    // file:///path => /path
    // file:////path => /path
    // file://path => /path
    while rest.starts_with("//") {
        rest = &rest[1..];
    }

    // Ensure the path starts with a single slash for absolute paths
    if !rest.starts_with('/') && !rest.is_empty() {
        Some(percent_decode(&format!("/{}", rest)))
    } else {
        Some(percent_decode(rest))
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(a), Some(b)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((a << 4) | b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_plain_path() {
        assert_eq!(normalize_path_input("src/lib.rs"), "src/lib.rs");
    }

    #[test]
    fn normalizes_file_uri() {
        assert_eq!(
            normalize_path_input("file:///Users/huchen/Projects/Exercise/CherryQuant"),
            "/Users/huchen/Projects/Exercise/CherryQuant"
        );
    }

    #[test]
    fn normalizes_markdown_file_uri() {
        assert_eq!(
            normalize_path_input(
                "[@CherryQuant](file:///Users/huchen/Projects/Exercise/CherryQuant)"
            ),
            "/Users/huchen/Projects/Exercise/CherryQuant"
        );
    }

    #[test]
    fn percent_decodes_spaces() {
        assert_eq!(normalize_path_input("file:///a/b%20c"), "/a/b c");
    }

    #[test]
    fn normalizes_localhost_file_uri() {
        assert_eq!(normalize_path_input("file://localhost/a/b"), "/a/b");
    }

    #[test]
    fn normalizes_file_uri_with_extra_slashes() {
        // Handle cases where path already has leading slashes
        // Note: "file:////" is a malformed URI, but we handle it gracefully
        assert_eq!(normalize_path_input("file:////Users/huchen/test"), "/Users/huchen/test");
    }

    #[test]
    fn normalizes_markdown_with_file_uri() {
        // Full test case matching Zed IDE format
        assert_eq!(
            normalize_path_input("[@Project](file:///Users/huchen/test)"),
            "/Users/huchen/test"
        );
    }
}
