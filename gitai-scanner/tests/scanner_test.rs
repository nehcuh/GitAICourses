use gitai_scanner::MockScanner;

#[test]
fn scans_fixture_for_basic_secrets() {
    let code = include_str!("fixtures/vulnerable.rs");
    let findings = MockScanner::scan_snippet(code, Some("tests/fixtures/vulnerable.rs"));

    assert!(findings.iter().any(|f| f.id == "G-003"), "expected API key detection");
    assert!(findings.iter().any(|f| f.id == "G-002"), "expected password detection");
    assert!(findings.iter().any(|f| f.id == "G-006"), "expected SQL string detection");
    assert!(findings.iter().any(|f| f.id == "G-007"), "expected shell exec detection");
}
