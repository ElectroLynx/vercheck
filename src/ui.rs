use std::time::Duration;

use colored::Colorize;
use comfy_table::modifiers::UTF8_ROUND_CORNERS;
use comfy_table::presets::UTF8_FULL;
use comfy_table::{Attribute, Cell, Color, ContentArrangement, Table};
use indicatif::{ProgressBar, ProgressStyle};

use crate::models::{CheckResult, CheckStatus, SystemReport};

pub fn start_spinner(include_apps: bool) -> ProgressBar {
    let pb = ProgressBar::new_spinner();
    let style = ProgressStyle::with_template("{spinner:.cyan.bold} {msg}")
        .unwrap_or_else(|_| ProgressStyle::default_spinner())
        .tick_strings(&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]);

    let msg = if include_apps {
        "Scanning system and installed applications (this may take a few seconds)..."
    } else {
        "Scanning system (this may take a few seconds)..."
    };

    pb.set_style(style);
    pb.set_message(msg);
    pb.enable_steady_tick(Duration::from_millis(80));
    pb
}

pub fn finish_spinner(pb: ProgressBar) {
    pb.finish_and_clear();
}

pub fn render_report(report: &SystemReport) {
    println!(
        "{} {}",
        "vercheck".bold().cyan(),
        "— System & tool version inventory".dimmed()
    );
    println!();

    println!("{}", "System Information".bold().underline());
    println!("{}", build_table(&report.system));
    println!();

    println!("{}", "Tools & Dependencies".bold().underline());
    println!("{}", build_table(&report.tools));
    println!();

    if let Some(apps) = &report.apps {
        println!("{}", "Installed Applications".bold().underline());
        if apps.is_empty() {
            println!("{}", "No applications detected.".dimmed());
        } else {
            println!("{}", build_table(apps));
        }
        println!();
    }

    print_summary(&report.tools, report.apps.as_deref());
}

fn build_table(results: &[CheckResult]) -> Table {
    let mut table = Table::new();
    table
        .load_preset(UTF8_FULL)
        .apply_modifier(UTF8_ROUND_CORNERS)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(vec![
            header_cell("Name"),
            header_cell("Detected Version"),
            header_cell("Path / Source"),
            header_cell("Status"),
        ]);

    for item in results {
        let version_cell = match &item.version {
            Some(ver) => Cell::new(ver)
                .fg(Color::Green)
                .add_attribute(Attribute::Bold),
            None => Cell::new("—").fg(Color::DarkGrey),
        };

        let source_cell = match &item.source {
            Some(src) => Cell::new(src).fg(Color::Cyan),
            None => Cell::new("—").fg(Color::DarkGrey),
        };

        let status_cell = format_status_cell(item.status, item.detail.as_deref());

        table.add_row(vec![
            Cell::new(&item.name).add_attribute(Attribute::Bold),
            version_cell,
            source_cell,
            status_cell,
        ]);
    }

    table
}

fn header_cell(label: &str) -> Cell {
    Cell::new(label)
        .fg(Color::White)
        .add_attribute(Attribute::Bold)
}

fn format_status_cell(status: CheckStatus, detail: Option<&str>) -> Cell {
    match status {
        CheckStatus::Ok => Cell::new("OK")
            .fg(Color::Green)
            .add_attribute(Attribute::Bold),
        CheckStatus::NotFound => Cell::new("Missing").fg(Color::DarkGrey),
        CheckStatus::Timeout => Cell::new("Timeout (> 3s)")
            .fg(Color::Yellow)
            .add_attribute(Attribute::Bold),
        CheckStatus::UnrecognizedVersion => Cell::new("Unrecognized version").fg(Color::Yellow),
        CheckStatus::Error => {
            let label = match detail {
                Some(msg) => format!("Error ({msg})"),
                None => "Error".to_string(),
            };
            Cell::new(label)
                .fg(Color::Red)
                .add_attribute(Attribute::Bold)
        }
    }
}

fn print_summary(tools: &[CheckResult], apps: Option<&[CheckResult]>) {
    let ok_count = tools.iter().filter(|t| t.status == CheckStatus::Ok).count();
    let missing_count = tools
        .iter()
        .filter(|t| t.status == CheckStatus::NotFound)
        .count();
    let issue_count = tools.len().saturating_sub(ok_count + missing_count);

    print!(
        "{} {} | {} {} | {} {}",
        "Tools detected:".dimmed(),
        ok_count.to_string().green().bold(),
        "Missing:".dimmed(),
        missing_count.to_string().dimmed().bold(),
        "Warnings / Errors:".dimmed(),
        if issue_count > 0 {
            issue_count.to_string().yellow().bold()
        } else {
            issue_count.to_string().dimmed()
        }
    );

    if let Some(apps_list) = apps {
        let apps_ok = apps_list
            .iter()
            .filter(|a| a.status == CheckStatus::Ok)
            .count();
        print!(
            " | {} {}",
            "Applications detected:".dimmed(),
            apps_ok.to_string().cyan().bold()
        );
    }

    println!();
}
