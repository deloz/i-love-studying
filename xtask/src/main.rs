//! Repository automation tasks for formatting, linting, testing, and layout checks.

mod check_all;
mod check_test_layout;

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(command) = args.next() else {
        eprintln!("usage: cargo xtask <check-test-layout|check>");
        return ExitCode::FAILURE;
    };

    let result = match command.as_str() {
        "check-test-layout" => check_test_layout::run(),
        "check" => check_all::run(),
        other => {
            eprintln!("unknown xtask command: {other}");
            eprintln!("usage: cargo xtask <check-test-layout|check>");
            return ExitCode::FAILURE;
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("xtask {command} failed: {err}");
            ExitCode::FAILURE
        }
    }
}
