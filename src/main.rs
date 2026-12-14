mod apps;
mod config;
mod detector;
mod models;
mod ui;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

#[derive(Debug, Parser)]
#[command(
    name = "vercheck",
    version,
    about = "Detect and display versions of your Linux system, developer tools, and installed applications."
)]
struct Cli {
    #[arg(
        long,
        help = "Output valid JSON only on stdout (disables spinner and tables)"
    )]
    json: bool,

    #[arg(
        short,
        long,
        value_name = "FILE",
        help = "Path to a custom TOML config file (defaults to ./vercheck.toml if present)"
    )]
    config: Option<PathBuf>,

    #[arg(
        short,
        long,
        alias = "software",
        help = "Also detect installed software and applications (native packages, Flatpak, Snap)"
    )]
    apps: bool,
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();

    let tools = match config::load_tools(cli.config.as_deref()) {
        Ok(tools) => tools,
        Err(err) => {
            eprintln!("Configuration error: {err}");
            return ExitCode::FAILURE;
        }
    };

    let spinner = (!cli.json).then(|| ui::start_spinner(cli.apps));

    let report = detector::run_all_checks(tools, cli.apps).await;

    if let Some(pb) = spinner {
        ui::finish_spinner(pb);
    }

    if cli.json {
        match serde_json::to_string_pretty(&report) {
            Ok(json) => println!("{json}"),
            Err(err) => {
                eprintln!("JSON serialization error: {err}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        ui::render_report(&report);
    }

    ExitCode::SUCCESS
}
