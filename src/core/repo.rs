use anyhow::{Context, Result};
use git2::{DiffOptions, Repository};
use std::path::Path;

/// Check out the source repo to the commit at the given index (0 = first/oldest commit).
pub fn checkout_commit(repo_path: &Path, sha: &str) -> Result<()> {
    let repo = Repository::open(repo_path)
        .with_context(|| format!("Failed to open repo at {}", repo_path.display()))?;

    let oid = repo.revparse_single(sha)?.id();
    let commit = repo.find_commit(oid)?;
    let tree = commit.tree()?;

    repo.checkout_tree(tree.as_object(), None)?;
    repo.set_head_detached(oid)?;

    Ok(())
}

/// Return all commit SHAs in chronological order (oldest first).
pub fn get_all_commits(repo_path: &Path) -> Result<Vec<String>> {
    let repo = Repository::open(repo_path)
        .with_context(|| format!("Failed to open repo at {}", repo_path.display()))?;

    let mut revwalk = repo.revwalk()?;
    revwalk.push_head()?;
    // Reverse so we go oldest → newest
    revwalk.set_sorting(git2::Sort::TOPOLOGICAL | git2::Sort::REVERSE)?;

    let shas: Result<Vec<String>> = revwalk
        .map(|oid| Ok(oid?.to_string()))
        .collect();

    shas
}

/// Get the unified diff between two commits (or initial commit vs empty tree).
pub fn get_diff(repo_path: &Path, from_sha: Option<&str>, to_sha: &str) -> Result<String> {
    let repo = Repository::open(repo_path)?;

    let to_commit = repo.find_commit(repo.revparse_single(to_sha)?.id())?;
    let to_tree = to_commit.tree()?;

    let diff = if let Some(from) = from_sha {
        let from_commit = repo.find_commit(repo.revparse_single(from)?.id())?;
        let from_tree = from_commit.tree()?;
        let mut opts = DiffOptions::new();
        repo.diff_tree_to_tree(Some(&from_tree), Some(&to_tree), Some(&mut opts))?
    } else {
        // First commit: diff against empty tree
        let mut opts = DiffOptions::new();
        repo.diff_tree_to_tree(None, Some(&to_tree), Some(&mut opts))?
    };

    let mut diff_text = String::new();
    diff.print(git2::DiffFormat::Patch, |_delta, _hunk, line| {
        let content = std::str::from_utf8(line.content()).unwrap_or("");
        match line.origin() {
            '+' | '-' | ' ' => diff_text.push(line.origin()),
            _ => {}
        }
        diff_text.push_str(content);
        true
    })?;

    Ok(diff_text)
}

/// Get commit metadata (SHA, author, message) for a given SHA.
pub fn get_commit_info(repo_path: &Path, sha: &str) -> Result<CommitInfo> {
    let repo = Repository::open(repo_path)?;
    let commit = repo.find_commit(repo.revparse_single(sha)?.id())?;

    let info = CommitInfo {
        sha: commit.id().to_string(),
        short_sha: commit.id().to_string()[..8].to_string(),
        author: commit.author().name().unwrap_or("Unknown").to_string(),
        message: commit.message().unwrap_or("").trim().to_string(),
    };
    Ok(info)
}

/// Commit all current changes in the target repo with a given message.
pub fn commit_target(repo_path: &Path, message: &str) -> Result<String> {
    let repo = Repository::open(repo_path)?;

    let mut index = repo.index()?;
    index.add_all(["*"].iter(), git2::IndexAddOption::DEFAULT, None)?;
    index.write()?;

    let tree_oid = index.write_tree()?;
    let tree = repo.find_tree(tree_oid)?;

    let sig = repo.signature()?;

    let parent_commit = match repo.head() {
        Ok(head) => {
            let oid = head.target().context("HEAD has no target")?;
            Some(repo.find_commit(oid)?)
        }
        Err(_) => None, // initial commit
    };

    let parents: Vec<&git2::Commit> = parent_commit.iter().collect();

    let commit_oid = repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        message,
        &tree,
        &parents,
    )?;

    Ok(commit_oid.to_string())
}

#[derive(Debug, serde::Serialize)]
pub struct CommitInfo {
    pub sha: String,
    pub short_sha: String,
    pub author: String,
    pub message: String,
}

/// Get the snapshot of all files at a given commit SHA.
pub fn get_snapshot(repo_path: &Path, sha: &str) -> Result<Vec<FileSnapshot>> {
    let repo = Repository::open(repo_path)?;
    let commit = repo.find_commit(repo.revparse_single(sha)?.id())?;
    let tree = commit.tree()?;

    let mut files = Vec::new();

    tree.walk(git2::TreeWalkMode::PreOrder, |dir, entry| {
        if entry.kind() == Some(git2::ObjectType::Blob) {
            if let Ok(blob) = repo.find_blob(entry.id()) {
                let path = format!("{}{}", dir, entry.name().unwrap_or(""));
                let content = String::from_utf8_lossy(blob.content()).to_string();
                files.push(FileSnapshot { path, content });
            }
        }
        git2::TreeWalkResult::Ok
    })?;

    Ok(files)
}

#[derive(Debug, serde::Serialize)]
pub struct FileSnapshot {
    pub path: String,
    pub content: String,
}
