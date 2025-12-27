use gitai_core::graph::discovery::AutoDiscoveryGuardrails;

#[test]
fn prefers_project_query_pack() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join(".gitai/queries/rust")).unwrap();
    std::fs::write(
        root.join(".gitai/queries/rust/symbols.scm"),
        r#"
; Only index function `a`
(function_item
  name: (identifier) @symbol.name
  (#eq? @symbol.name "a")) @symbol.def
"#,
    )
    .unwrap();

    std::fs::write(
        root.join(".gitai/queries/rust/calls.scm"),
        r#"
; Direct function call: foo()
(call_expression
  function: (identifier) @call.name) @call.expr
"#,
    )
    .unwrap();

    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("src/lib.rs"),
        r#"
pub fn a() { b(); }
pub fn b() {}
"#,
    )
    .unwrap();

    let res = gitai_io::rust_semantic::discover_rust_symbol_graph(
        root,
        100,
        AutoDiscoveryGuardrails::default(),
    );
    assert!(!res.summary.truncated);
    assert!(res.warnings.is_empty(), "warnings: {:?}", res.warnings);
    assert!(res.graph.nodes.iter().any(|n| n.name == "a"));
    assert!(!res.graph.nodes.iter().any(|n| n.name == "b"));
}

#[test]
fn incremental_cache_reuses_unchanged_and_reparses_changed_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("src")).unwrap();

    let file = root.join("src/lib.rs");
    std::fs::write(&file, "pub fn a() { b(); }\npub fn b() {}\n").unwrap();

    let res1 = gitai_io::rust_semantic::discover_rust_symbol_graph(
        root,
        100,
        AutoDiscoveryGuardrails::default(),
    );
    assert!(!res1.summary.truncated);
    assert_eq!(res1.summary.parsed_files, 1);
    assert!(root.join(".cache/gitai/rust_symbol_graph_v1.json").exists());

    let res2 = gitai_io::rust_semantic::discover_rust_symbol_graph(
        root,
        100,
        AutoDiscoveryGuardrails::default(),
    );
    assert!(!res2.summary.truncated);
    assert_eq!(res2.summary.parsed_files, 0);

    std::fs::write(&file, "pub fn a() { c(); }\npub fn b() {}\npub fn c() {}\n").unwrap();
    let res3 = gitai_io::rust_semantic::discover_rust_symbol_graph(
        root,
        100,
        AutoDiscoveryGuardrails::default(),
    );
    assert!(!res3.summary.truncated);
    assert_eq!(res3.summary.parsed_files, 1);
}
