//! Runs formatting, test layout, clippy, and unit test gates across the workspace.

use std::process::Command;

use crate::check_test_layout;

fn run_step(label: &str, args: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    println!("==> {label}");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let status = Command::new(cargo).args(args).status()?;
    if !status.success() {
        return Err(format!("{label} exited with {status}").into());
    }
    Ok(())
}

pub(crate) fn run() -> Result<(), Box<dyn std::error::Error>> {
    run_step(
        "cargo fmt --all -- --check",
        &["fmt", "--all", "--", "--check"],
    )?;
    check_test_layout::run()?;
    run_step(
        "cargo clippy --workspace --all-targets -- -D warnings",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    run_step("cargo test --workspace", &["test", "--workspace"])?;
    Ok(())
}
