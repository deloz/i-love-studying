use super::find_violations;
use std::path::Path;

#[test]
fn accepts_sibling_test_module_declaration() {
    let src = "pub fn add(a: i32, b: i32) -> i32 { a + b }\n\n#[cfg(test)]\nmod tests;\n";
    assert_eq!(find_violations(src, Path::new("foo.rs")), vec![]);
}

#[test]
fn rejects_inline_test_module_block() {
    let src = "pub fn f() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn it_works() {}\n}\n";
    let violations = find_violations(src, Path::new("foo.rs"));
    assert_eq!(violations.len(), 1);
    let first = violations.first();
    assert_eq!(first.map(|v| v.line), Some(4));
}

#[test]
fn rejects_single_line_inline_test_module() {
    let src = "#[cfg(test)] mod tests { fn helper() {} }\n";
    let violations = find_violations(src, Path::new("bar.rs"));
    assert_eq!(violations.len(), 1);
}

#[test]
fn rejects_inline_mod_with_attribute_between() {
    let src = "#[cfg(test)]\n#[allow(clippy::all)]\nmod tests {\n}\n";
    let violations = find_violations(src, Path::new("baz.rs"));
    assert_eq!(violations.len(), 1);
}

#[test]
fn ignores_cfg_test_pattern_in_string_literal_expression() {
    let src = "fn check(trimmed: &str) -> bool { trimmed.contains(\"#[cfg(test)]\") && trimmed.contains(\"mod \") && trimmed.contains('{') }\n";
    assert_eq!(find_violations(src, Path::new("check.rs")), vec![]);
}
