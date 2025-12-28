pub mod architecture;
pub mod guard;
pub mod scan;
pub mod snippets;
pub mod suggest_fix;

#[test]
fn crate_loads() {
    let snippet = crate::snippets::snippet_from_source("a\n", 1, 1);
    assert!(!snippet.is_empty());
}
