use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const STATE_FILE: &str = "portpilot.json";

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PortPilotState {
    pub source_repo: PathBuf,
    pub target_repo: PathBuf,
    pub source_language: String,
    pub target_language: String,
    pub current_commit_index: usize,
    pub total_commits: usize,
    /// Ordered list of all commit SHAs in the source repo (oldest first)
    pub commit_shas: Vec<String>,
}

impl PortPilotState {
    pub fn state_path(target_repo: &Path) -> PathBuf {
        target_repo.join(STATE_FILE)
    }

    pub fn load(target_repo: &Path) -> Result<Self> {
        let path = Self::state_path(target_repo);
        let contents = std::fs::read_to_string(&path)
            .with_context(|| format!("Could not read state file at {}", path.display()))?;
        let state: Self = serde_json::from_str(&contents)
            .with_context(|| "Failed to parse portpilot.json")?;
        Ok(state)
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::state_path(&self.target_repo);
        let contents = serde_json::to_string_pretty(self)?;
        std::fs::write(&path, contents)
            .with_context(|| format!("Could not write state file at {}", path.display()))?;
        Ok(())
    }

    pub fn current_sha(&self) -> Option<&str> {
        self.commit_shas.get(self.current_commit_index).map(|s| s.as_str())
    }

    pub fn previous_sha(&self) -> Option<&str> {
        if self.current_commit_index == 0 {
            return None;
        }
        self.commit_shas.get(self.current_commit_index - 1).map(|s| s.as_str())
    }

    pub fn is_complete(&self) -> bool {
        self.current_commit_index >= self.total_commits - 1
    }

    pub fn progress_pct(&self) -> f64 {
        if self.total_commits == 0 {
            return 0.0;
        }
        (self.current_commit_index as f64 / (self.total_commits - 1) as f64) * 100.0
    }
}
