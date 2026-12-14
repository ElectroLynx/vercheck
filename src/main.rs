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
    about = "Détecte et affiche les versions du système Linux et des outils de développement installés."
)]
struct Cli {
    #[arg(
        long,
        help = "Affiche uniquement un JSON valide sur stdout (désactive le spinner et le tableau)"
    )]
    json: bool,

    #[arg(
        short,
        long,
        value_name = "FICHIER",
        help = "Chemin vers un fichier de configuration TOML personnalisé (par défaut : ./vercheck.toml si présent)"
    )]
    config: Option<PathBuf>,

    #[arg(
        short,
        long,
        alias = "software",
        help = "Détecte également les logiciels et applications installés (paquets natifs, Flatpak, Snap)"
    )]
    apps: bool,
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();

    let tools = match config::load_tools(cli.config.as_deref()) {
        Ok(tools) => tools,
        Err(err) => {
            eprintln!("Erreur de configuration : {err}");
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
                eprintln!("Erreur de sérialisation JSON : {err}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        ui::render_report(&report);
    }

    ExitCode::SUCCESS
}
