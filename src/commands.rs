use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::path::Path;

use crate::core::{repo, runner, state::PortPilotState};

// ---------------------------------------------------------------------------
// init
// ---------------------------------------------------------------------------

pub fn init(source_repo: &Path, target_repo: &Path, source_lang: &str, target_lang: &str) -> Result<Value> {
    let source_repo = source_repo.canonicalize()
        .unwrap_or_else(|_| source_repo.to_path_buf());
    let target_repo = target_repo.canonicalize()
        .unwrap_or_else(|_| target_repo.to_path_buf());

    let commit_shas = repo::get_all_commits(&source_repo)?;
    if commit_shas.is_empty() {
        bail!("Source repo has no commits");
    }

    let total = commit_shas.len();
    let first_sha = commit_shas[0].clone();

    // Checkout source to first commit
    repo::checkout_commit(&source_repo, &first_sha)?;

    let state = PortPilotState {
        source_repo: source_repo.clone(),
        target_repo: target_repo.clone(),
        source_language: source_lang.to_string(),
        target_language: target_lang.to_string(),
        current_commit_index: 0,
        total_commits: total,
        commit_shas,
    };

    // Ensure target repo exists
    std::fs::create_dir_all(&target_repo)?;
    state.save()?;

    Ok(json!({
        "status": "initialized",
        "source_repo": source_repo,
        "target_repo": target_repo,
        "source_language": source_lang,
        "target_language": target_lang,
        "total_commits": total,
        "current_commit_index": 0,
        "current_sha": &state.commit_shas[0],
        "message": format!("Ready to port {} commits from {} to {}", total, source_lang, target_lang),
        "system_prompt": "You have initialized the porting session. Your next step should be to run `snapshot` (for the initial commit) or `diff` to understand the code, then start porting it.",
    }))
}

// ---------------------------------------------------------------------------
// status
// ---------------------------------------------------------------------------

pub fn status(target_repo: &Path) -> Result<Value> {
    let state = PortPilotState::load(target_repo)?;
    let sha = state.current_sha().unwrap_or("unknown");
    let info = repo::get_commit_info(&state.source_repo, sha).ok();

    Ok(json!({
        "current_commit_index": state.current_commit_index,
        "total_commits": state.total_commits,
        "progress_pct": format!("{:.1}", state.progress_pct()),
        "is_complete": state.is_complete(),
        "current_sha": sha,
        "commit_message": info.as_ref().map(|i| &i.message),
        "commit_author": info.as_ref().map(|i| &i.author),
        "source_language": state.source_language,
        "target_language": state.target_language,
        "system_prompt": "Here is the current status. If `is_complete` is true, you are done. Otherwise, run `diff` or `snapshot` to proceed with porting the current commit.",
    }))
}

// ---------------------------------------------------------------------------
// diff  (what changed in the source at the current commit)
// ---------------------------------------------------------------------------

pub fn diff(target_repo: &Path) -> Result<Value> {
    let state = PortPilotState::load(target_repo)?;
    let current = state.current_sha().ok_or_else(|| anyhow::anyhow!("No current commit"))?;
    let previous = state.previous_sha();

    let diff_text = repo::get_diff(&state.source_repo, previous, current)?;
    let info = repo::get_commit_info(&state.source_repo, current)?;

    Ok(json!({
        "commit_index": state.current_commit_index,
        "sha": current,
        "message": info.message,
        "author": info.author,
        "is_initial_commit": previous.is_none(),
        "diff": diff_text,
        "system_prompt": "Review this diff. Port the changes to the target language ensuring: 1. Strict feature parity. 2. Fully port all tests, or write new tests in the target language to verify new features. 3. Write idiomatic code. 4. Port docstrings and relevant comments. 5. Update build files if they changed. 6. Ensure no regressions. Once done, run `build` and `test`.",
    }))
}

// ---------------------------------------------------------------------------
// snapshot  (full file tree at current source commit)
// ---------------------------------------------------------------------------

pub fn snapshot(target_repo: &Path) -> Result<Value> {
    let state = PortPilotState::load(target_repo)?;
    let sha = state.current_sha().ok_or_else(|| anyhow::anyhow!("No current commit"))?;
    let files = repo::get_snapshot(&state.source_repo, sha)?;

    Ok(json!({
        "commit_index": state.current_commit_index,
        "sha": sha,
        "files": files,
        "system_prompt": "Review these files. Port them to the target language ensuring: 1. Strict feature parity. 2. Fully port all tests, or write new tests in the target language to verify behavior. 3. Write idiomatic code. 4. Port docstrings and relevant comments. 5. Setup build files appropriately. Once done, run `build` and `test`.",
    }))
}

// ---------------------------------------------------------------------------
// advance  (move to the next source commit)
// ---------------------------------------------------------------------------

pub fn advance(target_repo: &Path) -> Result<Value> {
    let mut state = PortPilotState::load(target_repo)?;

    if state.is_complete() {
        return Ok(json!({
            "status": "already_complete",
            "message": "All commits have been ported. Nothing to advance.",
            "current_commit_index": state.current_commit_index,
            "total_commits": state.total_commits,
        }));
    }

    state.current_commit_index += 1;
    let new_sha = state.current_sha().unwrap().to_string();
    repo::checkout_commit(&state.source_repo, &new_sha)?;
    state.save()?;

    let info = repo::get_commit_info(&state.source_repo, &new_sha)?;

    Ok(json!({
        "status": "advanced",
        "current_commit_index": state.current_commit_index,
        "total_commits": state.total_commits,
        "progress_pct": format!("{:.1}", state.progress_pct()),
        "sha": new_sha,
        "commit_message": info.message,
        "commit_author": info.author,
        "is_complete": state.is_complete(),
        "system_prompt": "You have advanced to the next commit. Run `diff` to see what changed, and apply the equivalent changes to the target repository.",
    }))
}

// ---------------------------------------------------------------------------
// commit  (commit current state of the target repo)
// ---------------------------------------------------------------------------

pub fn commit(target_repo: &Path, message: Option<&str>) -> Result<Value> {
    let state = PortPilotState::load(target_repo)?;
    let sha = state.current_sha().unwrap_or("unknown");
    let info = repo::get_commit_info(&state.source_repo, sha).ok();

    let commit_msg = message.map(|s| s.to_string()).unwrap_or_else(|| {
        format!(
            "port: commit {}/{} - {}",
            state.current_commit_index + 1,
            state.total_commits,
            info.as_ref().map(|i| i.message.as_str()).unwrap_or("(no message)")
        )
    });

    let commit_sha = repo::commit_target(target_repo, &commit_msg)?;

    Ok(json!({
        "status": "committed",
        "commit_sha": commit_sha,
        "message": commit_msg,
        "source_commit_index": state.current_commit_index,
        "system_prompt": "You have successfully committed the target repo. Run `advance` to move to the next source commit.",
    }))
}

// ---------------------------------------------------------------------------
// build
// ---------------------------------------------------------------------------

pub fn build(target_repo: &Path) -> Result<Value> {
    let result = runner::cargo_build(target_repo)?;
    Ok(json!({
        "success": result.success,
        "exit_code": result.exit_code,
        "stdout": result.stdout,
        "stderr": result.stderr,
        "system_prompt": "If success is true, proceed to `test`. If false, analyze the stderr and fix the build errors.",
    }))
}

// ---------------------------------------------------------------------------
// test
// ---------------------------------------------------------------------------

pub fn test(target_repo: &Path) -> Result<Value> {
    let result = runner::cargo_test(target_repo)?;
    Ok(json!({
        "success": result.success,
        "exit_code": result.exit_code,
        "stdout": result.stdout,
        "stderr": result.stderr,
        "system_prompt": "If success is true, run `commit`. If false, analyze the test failures, fix the code, and run `test` again.",
    }))
}

// ---------------------------------------------------------------------------
// clippy
// ---------------------------------------------------------------------------

pub fn clippy(target_repo: &Path) -> Result<Value> {
    let result = runner::cargo_clippy(target_repo)?;
    Ok(json!({
        "success": result.success,
        "exit_code": result.exit_code,
        "stdout": result.stdout,
        "stderr": result.stderr,
        "system_prompt": "If success is false, fix the lints. If true, you can proceed.",
    }))
}
