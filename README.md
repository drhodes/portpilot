# PortPilot

PortPilot is an agent-friendly CLI (and MCP server) for porting a codebase **incrementally, commit-by-commit**.

It’s designed for workflows like C++ → Rust, but it’s language-agnostic: PortPilot’s job is to keep you (or an LLM agent) focused on **one small diff at a time**, with a repeatable loop: diff → port → build/test → commit → advance.

## Contents

- [How it works](#how-it-works)
- [Limitations and gotchas](#limitations-and-gotchas)
- [Prerequisites](#prerequisites)
- [Getting started (quickstart)](#getting-started-quickstart)
- [Day-to-day workflow](#day-to-day-workflow)
- [CLI reference](#cli-reference)
- [JSON output](#json-output)
- [MCP server](#mcp-server)
- [State file (`portpilot.json`)](#state-file-portpilotjson)
- [Troubleshooting](#troubleshooting)
- [Development](#development)

## How it works

Instead of asking an LLM to port an entire codebase at once, PortPilot:

1. Enumerates the source repo’s commits (oldest → newest)
2. Checks out the **oldest** commit in the source repo
3. Helps you port **only the current commit’s changes** into the target repo
4. Repeats until you reach the end of history

This makes each step small, verifiable, and easier to recover when something goes wrong.

## Limitations and gotchas

- History shape: PortPilot currently walks commits in a single oldest → newest order and diffs “current” vs “previous” in that list. On repos with merge commits, this may not match the commit’s first-parent relationship, so diffs can be surprising. Best results come from a mostly linear history (or a dedicated, rebased porting branch).
- Source repo cleanliness: PortPilot checks out commits but does not automatically clean untracked/ignored files. Use a dedicated clone and start from a clean working tree.
- Binary files: `snapshot` reads Git blobs and converts them to UTF-8 lossily; it is intended for source text, not large binaries.

## Prerequisites

- Rust toolchain (`cargo`, edition 2021)
- Git
- A **source repo** with at least one commit
- A **target repo** that is:
  - a Git repository (required for `portpilot commit`)
  - a Rust/Cargo project (required for `portpilot build`, `portpilot test`, `portpilot clippy`)

Safety note: PortPilot **checks out commits in your source repo** and leaves it on a detached `HEAD`. Use a dedicated clone and start from a clean working tree.

## Getting started (quickstart)

### 1) Install PortPilot

From this repo:

```bash
cargo install --path .
```

### 2) Prepare a source and target repo

Example layout:

```text
work/
  my-cpp-repo/      # source (existing history)
  my-rust-repo/     # target (your port)
```

Create a target repo if you don’t have one yet:

```bash
mkdir -p ./my-rust-repo
cd ./my-rust-repo
git init
cargo init
```

### 3) Initialize a porting session

Run `init` once to create the session state file and rewind the source repo to its first commit:

```bash
portpilot init --source ./my-cpp-repo --target ./my-rust-repo
```

At this point:
- the source repo working tree is checked out to commit `0` (oldest)
- `portpilot.json` is written into the target repo

## Day-to-day workflow

PortPilot’s loop is intentionally simple:

1) Inspect what needs to be ported
- For commit `0`: use `snapshot` (full file tree) or `diff` (diff vs empty tree)
- For later commits: use `diff` (diff vs previous commit)

2) Apply the change in your target repo (manually or via an agent)

3) Validate in the target repo
- `build` (fast feedback)
- `test` (correctness)
- `clippy` (treats warnings as errors)

4) Commit the target repo, then advance the source repo to the next commit

Concrete example:

```bash
# Check progress
portpilot status --target ./my-rust-repo

# Inspect what changed in the source at the current commit
portpilot diff --target ./my-rust-repo

# For the initial commit, you may prefer a full snapshot
portpilot snapshot --target ./my-rust-repo

# ...port changes into ./my-rust-repo...

# Validate the target repo
portpilot build  --target ./my-rust-repo
portpilot test   --target ./my-rust-repo
portpilot clippy --target ./my-rust-repo

# Commit the target repo (message optional)
portpilot commit --target ./my-rust-repo -m "port: commit 1"

# Move source repo to the next commit
portpilot advance --target ./my-rust-repo
```

When you’re on the final source commit, `status` will report `is_complete: true`. You generally still want to run `commit` for that last ported step; you just won’t need to run `advance` afterwards.

## CLI reference

Use `--help` on any subcommand for the authoritative usage:

```bash
portpilot --help
portpilot init --help
```

### Commands

- `init --source <PATH> --target <PATH> [--source-lang <NAME>] [--target-lang <NAME>]`
  - Creates/overwrites `portpilot.json` in the target repo
  - Checks out the source repo to commit `0` (oldest)
- `status [--target <PATH>]`
  - Shows current commit index, total commits, percent complete, and commit metadata
- `diff [--target <PATH>]`
  - Returns the unified diff for the current source commit (vs previous commit, or empty tree for commit `0`)
- `snapshot [--target <PATH>]`
  - Returns a JSON array of `{ path, content }` for all files in the current source commit
- `advance [--target <PATH>]`
  - Checks out the source repo to the next commit and updates `portpilot.json`
- `build | test | clippy [--target <PATH>]`
  - Runs `cargo build`, `cargo test`, or `cargo clippy -- -D warnings` in the target repo
- `commit [--target <PATH>] [-m|--message <TEXT>]`
  - Stages all changes and commits them in the target repo

### Global flags

- `--json`: print raw JSON instead of human-friendly output

## JSON output

Every command can emit machine-readable output with `--json`:

```bash
portpilot status --target ./my-rust-repo --json
portpilot diff   --target ./my-rust-repo --json
```

This is handy when you’re building your own agent loop around PortPilot.

## MCP server

PortPilot can run as an MCP server (stdio transport) so agents can call the same operations as tools.

### Start the server

```bash
portpilot mcp --target ./my-rust-repo
```

The `--target` passed here is the default; MCP tool calls can override it per-call.

### Example MCP configuration

One common pattern is configuring an MCP client to start PortPilot as a subprocess:

```json
{
  "mcpServers": {
    "portpilot": {
      "command": "portpilot",
      "args": ["mcp", "--target", "/absolute/path/to/my-rust-repo"]
    }
  }
}
```

### Available MCP tools

- `init`: `{ "source_repo": "...", "target_repo": "...", "source_language": "cpp", "target_language": "rust" }`
- `status`: `{ "target_repo": "..." }` (optional if a default target was set at startup)
- `diff`: `{ "target_repo": "..." }` (optional)
- `snapshot`: `{ "target_repo": "..." }` (optional)
- `advance`: `{ "target_repo": "..." }` (optional)
- `build`: `{ "target_repo": "..." }` (optional)
- `test`: `{ "target_repo": "..." }` (optional)
- `clippy`: `{ "target_repo": "..." }` (optional)
- `commit`: `{ "target_repo": "...", "message": "..." }` (both optional)

## State file (`portpilot.json`)

PortPilot stores progress in `portpilot.json` inside the target repo. This is what makes the session resumable.

Example:

```json
{
  "source_repo": "/path/to/cpp-repo",
  "target_repo": "/path/to/rust-repo",
  "source_language": "cpp",
  "target_language": "rust",
  "current_commit_index": 3,
  "total_commits": 47,
  "commit_shas": ["abc123", "def456"]
}
```

Recommendation: commit `portpilot.json` alongside your ported code so you can resume from any machine.

## Troubleshooting

- `Failed to open repo at ...` (source or target)
  - Ensure the path points to a Git repository (has a `.git/` directory)
- `Could not read state file at .../portpilot.json`
  - Run `portpilot init ...` first, or pass the correct `--target`
- `portpilot commit` fails for a freshly-created target directory
  - Initialize it as a Git repo: `git init`
- `portpilot build/test/clippy` fails
  - Ensure the target repo is a Cargo project (for example: `cargo init`)
  - Ensure Rust is installed and `cargo` is on your `PATH`
- Source repo ends up in “detached HEAD”
  - This is expected; PortPilot checks out specific commits. Use a dedicated clone and don’t do normal feature work in it.

## Development

Run locally:

```bash
cargo run -- --help
```

Lint and format:

```bash
cargo clippy
cargo fmt
```

If `cargo fmt` or `cargo clippy` aren’t available in your toolchain, install them with:

```bash
rustup component add rustfmt clippy
```
