//! Enforces sibling `tests.rs` test modules instead of inline `#[cfg(test)] mod tests { ... }`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Violation {
    pub(crate) path: PathBuf,
    pub(crate) line: usize,
    pub(crate) text: String,
}

pub(crate) fn find_violations(source: &str, path: &Path) -> Vec<Violation> {
    let mut violations = Vec::new();
    let lines: Vec<&str> = source.lines().collect();
    let mut pending_cfg_test = false;

    for (idx, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if trimmed == "#[cfg(test)]" {
            pending_cfg_test = true;
            continue;
        }
        if pending_cfg_test && trimmed.starts_with("#[") {
            continue;
        }
        if pending_cfg_test {
            if is_inline_mod(trimmed) {
                violations.push(Violation {
                    path: path.to_path_buf(),
                    line: idx + 1,
                    text: trimmed.to_string(),
                });
            }
            pending_cfg_test = false;
        } else if is_inline_test_mod_single_line(trimmed) {
            violations.push(Violation {
                path: path.to_path_buf(),
                line: idx + 1,
                text: trimmed.to_string(),
            });
        }
    }

    violations
}

fn is_inline_mod(trimmed: &str) -> bool {
    let without_vis = trimmed
        .strip_prefix("pub(crate) ")
        .or_else(|| trimmed.strip_prefix("pub "))
        .unwrap_or(trimmed);
    let Some(rest) = without_vis.strip_prefix("mod ") else {
        return false;
    };
    if rest.contains(';') {
        return false;
    }
    rest.contains('{') || !rest.trim().is_empty()
}

fn is_inline_test_mod_single_line(trimmed: &str) -> bool {
    trimmed.starts_with("#[cfg(test)]") && trimmed.contains("mod ") && trimmed.contains('{')
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("rs")
            && path.file_name().and_then(|s| s.to_str()) != Some("tests.rs")
        {
            out.push(path);
        }
    }
    Ok(())
}

pub(crate) fn run() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("cannot locate workspace root")?;
    let mut files = Vec::new();
    collect_rs_files(&root.join("crates"), &mut files)?;
    collect_rs_files(&root.join("xtask").join("src"), &mut files)?;
    files.sort();

    let mut violations = Vec::new();
    for file in files {
        let content = fs::read_to_string(&file)?;
        violations.extend(find_violations(&content, &file));
    }

    if !violations.is_empty() {
        for v in &violations {
            eprintln!(
                "inline test module not allowed: {}:{}: {}",
                v.path.display(),
                v.line,
                v.text
            );
        }
        return Err(format!("found {} inline test module violation(s)", violations.len()).into());
    }

    println!("test layout OK: no inline #[cfg(test)] mod tests blocks found");
    Ok(())
}

#[cfg(test)]
mod tests;
