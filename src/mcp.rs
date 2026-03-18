use anyhow::Result;
use rmcp::{
    handler::server::tool::Parameters,
    model::{CallToolResult, Content, Implementation, ProtocolVersion, ServerCapabilities, ServerInfo},
    schemars, tool, ServerHandler,
};
use schemars::JsonSchema;
use serde::Deserialize;
use std::path::PathBuf;

use crate::commands;

#[derive(Debug, Clone)]
pub struct PortPilotMcp {
    /// Default target repo path (can be overridden per-call)
    pub default_target: PathBuf,
}

impl PortPilotMcp {
    pub fn new(default_target: PathBuf) -> Self {
        Self { default_target }
    }

    fn target(&self, override_path: Option<PathBuf>) -> PathBuf {
        override_path.unwrap_or_else(|| self.default_target.clone())
    }
}

// ---------------------------------------------------------------------------
// Input schemas
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
pub struct InitInput {
    /// Absolute or relative path to the source (C++) repository
    pub source_repo: String,
    /// Absolute or relative path to the target (Rust) repository
    pub target_repo: String,
    #[serde(default = "default_source_lang")]
    pub source_language: String,
    #[serde(default = "default_target_lang")]
    pub target_language: String,
}

fn default_source_lang() -> String { "cpp".to_string() }
fn default_target_lang() -> String { "rust".to_string() }

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TargetRepoInput {
    /// Path to the target repo (where portpilot.json lives). Optional if a default was set at startup.
    pub target_repo: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CommitInput {
    pub target_repo: Option<String>,
    /// Optional commit message. Auto-generated if omitted.
    pub message: Option<String>,
}

// ---------------------------------------------------------------------------
// Tool implementations
// ---------------------------------------------------------------------------

#[tool(tool_box)]
impl PortPilotMcp {
    /// Initialize a new PortPilot porting session. Call this once before anything else.
    /// Checks out the source repo to its first commit and writes portpilot.json to the target repo.
    #[tool(description = "Initialize a PortPilot session. Rewinds the source repo to commit 0 and creates portpilot.json in the target repo.")]
    async fn init(&self, Parameters(input): Parameters<InitInput>) -> Result<CallToolResult, rmcp::Error> {
        let result = commands::init(
            &PathBuf::from(&input.source_repo),
            &PathBuf::from(&input.target_repo),
            &input.source_language,
            &input.target_language,
        );
        Ok(to_tool_result(result))
    }

    /// Get the current porting progress.
    #[tool(description = "Return current progress: which commit index we're on, total commits, percentage complete, and the current commit message.")]
    async fn status(&self, Parameters(input): Parameters<TargetRepoInput>) -> Result<CallToolResult, rmcp::Error> {
        let target = self.target(input.target_repo.map(PathBuf::from));
        Ok(to_tool_result(commands::status(&target)))
    }

    /// Get the diff of the current source commit vs the previous one.
    /// For commit 0 this is the full initial snapshot as a diff.
    #[tool(description = "Get the unified diff of what changed in the source repo at the current commit. Use this to understand what you need to port.")]
    async fn diff(&self, Parameters(input): Parameters<TargetRepoInput>) -> Result<CallToolResult, rmcp::Error> {
        let target = self.target(input.target_repo.map(PathBuf::from));
        Ok(to_tool_result(commands::diff(&target)))
    }

    /// Get the full file snapshot of the current source commit.
    #[tool(description = "Get all source files at the current commit as a JSON array of {path, content}. Useful for the initial commit when you need the full picture.")]
    async fn snapshot(&self, Parameters(input): Parameters<TargetRepoInput>) -> Result<CallToolResult, rmcp::Error> {
        let target = self.target(input.target_repo.map(PathBuf::from));
        Ok(to_tool_result(commands::snapshot(&target)))
    }

    /// Advance the source repo to the next commit.
    #[tool(description = "Move the source repo to the next commit. Call this only after you have successfully ported the current commit (tests pass and changes are committed to the target repo).")]
    async fn advance(&self, Parameters(input): Parameters<TargetRepoInput>) -> Result<CallToolResult, rmcp::Error> {
        let target = self.target(input.target_repo.map(PathBuf::from));
        Ok(to_tool_result(commands::advance(&target)))
    }

    /// Run `cargo build` in the target repo.
    #[tool(description = "Run `cargo build` in the target (Rust) repo. Returns stdout, stderr, and whether it succeeded.")]
    async fn build(&self, Parameters(input): Parameters<TargetRepoInput>) -> Result<CallToolResult, rmcp::Error> {
        let target = self.target(input.target_repo.map(PathBuf::from));
        Ok(to_tool_result(commands::build(&target)))
    }

    /// Run `cargo test` in the target repo.
    #[tool(description = "Run `cargo test` in the target (Rust) repo. Returns test output and pass/fail status.")]
    async fn test(&self, Parameters(input): Parameters<TargetRepoInput>) -> Result<CallToolResult, rmcp::Error> {
        let target = self.target(input.target_repo.map(PathBuf::from));
        Ok(to_tool_result(commands::test(&target)))
    }

    /// Run `cargo clippy` in the target repo.
    #[tool(description = "Run `cargo clippy` in the target (Rust) repo. Useful for catching idiomatic issues after porting.")]
    async fn clippy(&self, Parameters(input): Parameters<TargetRepoInput>) -> Result<CallToolResult, rmcp::Error> {
        let target = self.target(input.target_repo.map(PathBuf::from));
        Ok(to_tool_result(commands::clippy(&target)))
    }

    /// Commit current state of the target repo.
    #[tool(description = "Stage and commit all changes in the target (Rust) repo. Auto-generates a commit message referencing the source commit if none is provided.")]
    async fn commit(&self, Parameters(input): Parameters<CommitInput>) -> Result<CallToolResult, rmcp::Error> {
        let target = self.target(input.target_repo.map(PathBuf::from));
        Ok(to_tool_result(commands::commit(&target, input.message.as_deref())))
    }
}

impl ServerHandler for PortPilotMcp {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            protocol_version: ProtocolVersion::LATEST,
            capabilities: ServerCapabilities::builder().enable_tools().build(),
            server_info: Implementation {
                name: "portpilot".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
            instructions: Some(
                "PortPilot helps you incrementally port a codebase commit-by-commit. \
                 Start with `init`, then loop: `diff` → port the code → `build` → `test` → `commit` → `advance`. \
                 Use `status` any time to check progress."
                    .into(),
            ),
        }
    }

    fn list_tools(
        &self,
        _request: rmcp::model::PaginatedRequestParam,
        _context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> impl std::future::Future<Output = Result<rmcp::model::ListToolsResult, rmcp::Error>> + Send + '_ {
        std::future::ready(Ok(rmcp::model::ListToolsResult {
            tools: PortPilotMcp::tool_box().list(),
            ..Default::default()
        }))
    }

    fn call_tool(
        &self,
        request: rmcp::model::CallToolRequestParam,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> impl std::future::Future<Output = Result<rmcp::model::CallToolResult, rmcp::Error>> + Send + '_ {
        let toolbox = PortPilotMcp::tool_box();
        async move {
            toolbox.call(rmcp::handler::server::tool::ToolCallContext::new(
                self,
                request,
                context,
            )).await
        }
    }
}

// ---------------------------------------------------------------------------
// Helper
// ---------------------------------------------------------------------------

fn to_tool_result(result: anyhow::Result<serde_json::Value>) -> CallToolResult {
    match result {
        Ok(val) => CallToolResult::success(vec![Content::text(
            serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string()),
        )]),
        Err(e) => CallToolResult::error(vec![Content::text(format!("Error: {:#}", e))]),
    }
}
