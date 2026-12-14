# vercheck

A fast Linux CLI tool written in Rust to detect and display versions of your operating system, developer tools, and installed applications.

## Features

- **Parallel async execution** (`tokio` + `futures`) with a strict **3-second timeout** per command (`kill_on_drop`) so hung binaries never freeze the tool.
- **System information**: Linux kernel version (`uname -r`) and distribution (`/etc/os-release`).
- **Default CLI tools**: `git`, `python3`, `node`, `npm`, `docker`, `gcc`, `rustc`, `cargo`, `go`, `curl`, `bash`, `code`.
- **Installed applications (`--apps` / `-a` / `--software`)**: detects visible native desktop apps (`.desktop` entries resolved via `rpm`, `dpkg`/`dpkg-query`, or `pacman`), **Flatpak**, and **Snap** in parallel.
- **Extensible via TOML**: add or override tools in `vercheck.toml` (auto-loaded if present, or passed via `--config`).
- **Clean UX & automation-friendly**: animated spinner and colored aligned tables in interactive mode, or pure valid JSON on `stdout` with `--json`.

## Requirements

- Linux
- Rust toolchain (`rustc` + `cargo`)

## Build

```bash
cargo build --release
```

The binary is output to `target/release/vercheck`.

## Usage

```bash
# Default scan (system info + default CLI tools)
cargo run

# Include installed applications (native packages, Flatpak, Snap)
cargo run -- --apps
cargo run -- -a

# JSON-only output on stdout (no spinner, no table)
cargo run -- --json
cargo run -- --apps --json

# Use a custom configuration file
cargo run -- --config vercheck.toml.example

# Help and version
cargo run -- --help
cargo run -- --version
```

## Configuration (`vercheck.toml`)

Copy `vercheck.toml.example` to `vercheck.toml` to add or override tools:

```toml
include_defaults = true

[[tools]]
name = "java"
command = "java"
args = ["-version"]
regex = 'version "([^"]+)"'
```

## Tests & Quality

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## Architecture

```text
src/
├── main.rs      # Entry point, CLI parsing (clap), orchestration, and JSON/UI output
├── models.rs    # Shared data structures (ToolSpec, CheckStatus, CheckResult, SystemReport)
├── config.rs    # Default tool definitions and vercheck.toml loading/merging
├── detector.rs  # Parallel async system and CLI tool detection with timeout
├── apps.rs      # Installed software detection (rpm/dpkg/pacman, flatpak, snap)
└── ui.rs        # indicatif spinner and colored tables (comfy-table + colored)
```
