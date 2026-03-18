use anyhow::Result;
use serde::Serialize;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Serialize)]
pub struct RunResult {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

/// Run `cargo build` in the target repo.
pub fn cargo_build(target_repo: &Path) -> Result<RunResult> {
    run_command(target_repo, "cargo", &["build"])
}

/// Run `cargo test` in the target repo.
pub fn cargo_test(target_repo: &Path) -> Result<RunResult> {
    run_command(target_repo, "cargo", &["test"])
}

/// Run `cargo clippy` in the target repo.
pub fn cargo_clippy(target_repo: &Path) -> Result<RunResult> {
    run_command(target_repo, "cargo", &["clippy", "--", "-D", "warnings"])
}

/// Run an arbitrary shell command in a given directory.
pub fn run_command(dir: &Path, program: &str, args: &[&str]) -> Result<RunResult> {
    let output = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()?;

    Ok(RunResult {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        exit_code: output.status.code().unwrap_or(-1),
    })
}
