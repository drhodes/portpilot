mod commands;
mod core;
mod mcp;

use anyhow::Result;
use clap::{Parser, Subcommand};
use colored::*;
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// CLI definition
// ---------------------------------------------------------------------------

#[derive(Parser)]
#[command(name = "portpilot")]
#[command(about = "Incrementally port a codebase commit-by-commit using an LLM agent")]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,

    /// Output raw JSON (for agent/script consumption)
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Initialize a new porting session
    Init {
        /// Path to the source (C++) repository
        #[arg(long)]
        source: PathBuf,
        /// Path to the target (Rust) repository
        #[arg(long)]
        target: PathBuf,
        #[arg(long, default_value = "cpp")]
        source_lang: String,
        #[arg(long, default_value = "rust")]
        target_lang: String,
    },

    /// Show current porting progress
    Status {
        #[arg(long, default_value = ".")]
        target: PathBuf,
    },

    /// Show the diff at the current source commit
    Diff {
        #[arg(long, default_value = ".")]
        target: PathBuf,
    },

    /// Show all source files at the current commit
    Snapshot {
        #[arg(long, default_value = ".")]
        target: PathBuf,
    },

    /// Advance the source repo to the next commit
    Advance {
        #[arg(long, default_value = ".")]
        target: PathBuf,
    },

    /// Commit current state of the target repo
    Commit {
        #[arg(long, default_value = ".")]
        target: PathBuf,
        /// Commit message (auto-generated if omitted)
        #[arg(short, long)]
        message: Option<String>,
    },

    /// Run cargo build in the target repo
    Build {
        #[arg(long, default_value = ".")]
        target: PathBuf,
    },

    /// Run cargo test in the target repo
    Test {
        #[arg(long, default_value = ".")]
        target: PathBuf,
    },

    /// Run cargo clippy in the target repo
    Clippy {
        #[arg(long, default_value = ".")]
        target: PathBuf,
    },

    /// Start PortPilot as an MCP server (stdio transport)
    Mcp {
        /// Default target repo path (agents can override per-call)
        #[arg(long, default_value = ".")]
        target: PathBuf,
    },
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Mcp { target } => {
            run_mcp_server(target).await?;
            return Ok(());
        }
        _ => {}
    }

    let result = match cli.command {
        Commands::Init { source, target, source_lang, target_lang } => {
            commands::init(&source, &target, &source_lang, &target_lang)
        }
        Commands::Status { target } => commands::status(&target),
        Commands::Diff { target } => commands::diff(&target),
        Commands::Snapshot { target } => commands::snapshot(&target),
        Commands::Advance { target } => commands::advance(&target),
        Commands::Commit { target, message } => commands::commit(&target, message.as_deref()),
        Commands::Build { target } => commands::build(&target),
        Commands::Test { target } => commands::test(&target),
        Commands::Clippy { target } => commands::clippy(&target),
        Commands::Mcp { .. } => unreachable!(),
    };

    match result {
        Ok(val) => {
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&val)?);
            } else {
                print_human(&val);
            }
            std::process::exit(0);
        }
        Err(e) => {
            if cli.json {
                let err = serde_json::json!({ "error": format!("{:#}", e) });
                eprintln!("{}", serde_json::to_string_pretty(&err)?);
            } else {
                eprintln!("{} {:#}", "Error:".red().bold(), e);
            }
            std::process::exit(1);
        }
    }
}

// ---------------------------------------------------------------------------
// MCP server runner
// ---------------------------------------------------------------------------

async fn run_mcp_server(target: PathBuf) -> Result<()> {
    use rmcp::transport::stdio;
    use mcp::PortPilotMcp;

    let server = PortPilotMcp::new(target);
    let transport = stdio();
    rmcp::serve_server(server, transport).await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Human-friendly output
// ---------------------------------------------------------------------------

fn print_human(val: &serde_json::Value) {
    // Try to pretty-print some well-known shapes, fall back to JSON
    if let Some(obj) = val.as_object() {
        // Status output
        if let Some(idx) = obj.get("current_commit_index") {
            let total = obj.get("total_commits").and_then(|v| v.as_u64()).unwrap_or(0);
            let pct = obj.get("progress_pct").and_then(|v| v.as_str()).unwrap_or("?");
            let msg = obj.get("commit_message").and_then(|v| v.as_str()).unwrap_or("(no message)");
            println!("{}", "── PortPilot Status ──────────────────────".cyan());
            println!("  Commit : {}/{}", idx.to_string().yellow(), total.to_string().yellow());
            println!("  Progress: {}%", pct.green());
            println!("  Message : {}", msg);
            if obj.get("is_complete").and_then(|v| v.as_bool()).unwrap_or(false) {
                println!("  {}", "✓ Port complete!".green().bold());
            }
            return;
        }

        // Build/test/clippy output
        if let Some(success) = obj.get("success") {
            let ok = success.as_bool().unwrap_or(false);
            let label = if ok { "✓ Success".green().bold() } else { "✗ Failed".red().bold() };
            println!("{}", label);
            if let Some(stdout) = obj.get("stdout").and_then(|v| v.as_str()) {
                if !stdout.trim().is_empty() {
                    println!("{}", stdout);
                }
            }
            if let Some(stderr) = obj.get("stderr").and_then(|v| v.as_str()) {
                if !stderr.trim().is_empty() {
                    eprintln!("{}", stderr);
                }
            }
            return;
        }
    }

    // Default: pretty JSON
    println!("{}", serde_json::to_string_pretty(val).unwrap_or_else(|_| val.to_string()));
}
