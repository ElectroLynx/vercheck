use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::detector::{resolve_in_path, run_command_with_timeout, CommandOutcome, COMMAND_TIMEOUT};
use crate::models::{CheckResult, CheckStatus};

const DESKTOP_DIRS: &[&str] = &["/usr/share/applications", "/usr/local/share/applications"];

pub async fn detect_installed_apps() -> Vec<CheckResult> {
    let native_handle = tokio::spawn(detect_native_desktop_apps());
    let flatpak_handle = tokio::spawn(detect_flatpak_apps());
    let snap_handle = tokio::spawn(detect_snap_apps());

    let (native_res, flatpak_res, snap_res) =
        tokio::join!(native_handle, flatpak_handle, snap_handle);

    let mut apps = Vec::new();
    collect_source_result(&mut apps, "paquets natifs", native_res);
    collect_source_result(&mut apps, "flatpak", flatpak_res);
    collect_source_result(&mut apps, "snap", snap_res);

    let mut seen: HashSet<(String, Option<String>)> = HashSet::new();
    apps.retain(|item| seen.insert((item.name.to_lowercase(), item.source.clone())));
    apps.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.source.cmp(&b.source))
    });

    apps
}

fn collect_source_result(
    target: &mut Vec<CheckResult>,
    source_name: &str,
    join_res: Result<Vec<CheckResult>, tokio::task::JoinError>,
) {
    match join_res {
        Ok(mut items) => target.append(&mut items),
        Err(err) => target.push(CheckResult {
            name: source_name.to_string(),
            version: None,
            source: Some(source_name.to_string()),
            status: CheckStatus::Error,
            detail: Some(format!("Erreur interne de tâche asynchrone: {err}")),
        }),
    }
}

async fn detect_native_desktop_apps() -> Vec<CheckResult> {
    let desktop_files = collect_visible_desktop_files(DESKTOP_DIRS);
    if desktop_files.is_empty() {
        return Vec::new();
    }

    if let Some(rpm) = resolve_in_path("rpm") {
        return detect_via_rpm(&rpm, &desktop_files).await;
    }

    if let (Some(dpkg), Some(dpkg_query)) = (resolve_in_path("dpkg"), resolve_in_path("dpkg-query"))
    {
        return detect_via_dpkg(&dpkg, &dpkg_query, &desktop_files).await;
    }

    if let Some(pacman) = resolve_in_path("pacman") {
        return detect_via_pacman(&pacman, &desktop_files).await;
    }

    Vec::new()
}

fn collect_visible_desktop_files(dirs: &[&str]) -> Vec<PathBuf> {
    let mut files = Vec::new();

    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            if let Ok(content) = fs::read_to_string(&path) {
                if is_visible_desktop_application(&content) {
                    files.push(path);
                }
            }
        }
    }

    files.sort();
    files
}

pub fn is_visible_desktop_application(content: &str) -> bool {
    let mut in_desktop_entry = false;
    let mut is_application = false;
    let mut hidden_or_nodisplay = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }

        if let Some((key, value)) = line.split_once('=') {
            match (key.trim(), value.trim()) {
                ("Type", "Application") => is_application = true,
                ("NoDisplay", "true") | ("Hidden", "true") => hidden_or_nodisplay = true,
                _ => {}
            }
        }
    }

    is_application && !hidden_or_nodisplay
}

async fn detect_via_rpm(rpm_bin: &Path, desktop_files: &[PathBuf]) -> Vec<CheckResult> {
    let mut args = vec![
        "-qf".to_string(),
        "--qf".to_string(),
        "%{NAME}\t%{VERSION}\n".to_string(),
    ];
    args.extend(desktop_files.iter().map(|p| p.display().to_string()));

    match run_command_with_timeout(rpm_bin, &args, COMMAND_TIMEOUT).await {
        CommandOutcome::Output { stdout, .. } => parse_rpm_output(&stdout),
        CommandOutcome::Timeout => vec![timeout_row("rpm", rpm_bin)],
        CommandOutcome::IoError(msg) => vec![error_row("rpm", rpm_bin, msg)],
    }
}

pub fn parse_rpm_output(stdout: &str) -> Vec<CheckResult> {
    let mut packages: BTreeMap<String, String> = BTreeMap::new();

    for line in stdout.lines() {
        let Some((name, version)) = line.split_once('\t') else {
            continue;
        };
        let name = name.trim();
        let version = version.trim();
        if !name.is_empty() && !version.is_empty() {
            packages
                .entry(name.to_string())
                .or_insert_with(|| version.to_string());
        }
    }

    packages
        .into_iter()
        .map(|(name, version)| CheckResult {
            name,
            version: Some(version),
            source: Some("rpm".to_string()),
            status: CheckStatus::Ok,
            detail: None,
        })
        .collect()
}

async fn detect_via_dpkg(
    dpkg_bin: &Path,
    dpkg_query_bin: &Path,
    desktop_files: &[PathBuf],
) -> Vec<CheckResult> {
    let mut search_args = vec!["-S".to_string()];
    search_args.extend(desktop_files.iter().map(|p| p.display().to_string()));

    let pkg_names = match run_command_with_timeout(dpkg_bin, &search_args, COMMAND_TIMEOUT).await {
        CommandOutcome::Output { stdout, .. } => parse_dpkg_search_output(&stdout),
        CommandOutcome::Timeout => return vec![timeout_row("dpkg", dpkg_bin)],
        CommandOutcome::IoError(msg) => return vec![error_row("dpkg", dpkg_bin, msg)],
    };

    if pkg_names.is_empty() {
        return Vec::new();
    }

    let mut query_args = vec!["-W".to_string(), "-f=${Package}\t${Version}\n".to_string()];
    query_args.extend(pkg_names);

    match run_command_with_timeout(dpkg_query_bin, &query_args, COMMAND_TIMEOUT).await {
        CommandOutcome::Output { stdout, .. } => parse_dpkg_query_output(&stdout),
        CommandOutcome::Timeout => vec![timeout_row("dpkg-query", dpkg_query_bin)],
        CommandOutcome::IoError(msg) => vec![error_row("dpkg-query", dpkg_query_bin, msg)],
    }
}

pub fn parse_dpkg_search_output(stdout: &str) -> Vec<String> {
    let mut names: HashSet<String> = HashSet::new();

    for line in stdout.lines() {
        let Some((pkg_part, _)) = line.split_once(':') else {
            continue;
        };
        for pkg in pkg_part.split(',') {
            let trimmed = pkg.trim();
            if !trimmed.is_empty() {
                names.insert(trimmed.to_string());
            }
        }
    }

    let mut list: Vec<String> = names.into_iter().collect();
    list.sort();
    list
}

pub fn parse_dpkg_query_output(stdout: &str) -> Vec<CheckResult> {
    let mut results = Vec::new();

    for line in stdout.lines() {
        let Some((name, version)) = line.split_once('\t') else {
            continue;
        };
        let name = name.trim();
        let version = version.trim();
        if !name.is_empty() && !version.is_empty() {
            results.push(CheckResult {
                name: name.to_string(),
                version: Some(version.to_string()),
                source: Some("dpkg".to_string()),
                status: CheckStatus::Ok,
                detail: None,
            });
        }
    }

    results
}

async fn detect_via_pacman(pacman_bin: &Path, desktop_files: &[PathBuf]) -> Vec<CheckResult> {
    let mut args = vec!["-Qo".to_string()];
    args.extend(desktop_files.iter().map(|p| p.display().to_string()));

    match run_command_with_timeout(pacman_bin, &args, COMMAND_TIMEOUT).await {
        CommandOutcome::Output { stdout, .. } => parse_pacman_output(&stdout),
        CommandOutcome::Timeout => vec![timeout_row("pacman", pacman_bin)],
        CommandOutcome::IoError(msg) => vec![error_row("pacman", pacman_bin, msg)],
    }
}

pub fn parse_pacman_output(stdout: &str) -> Vec<CheckResult> {
    let mut packages: BTreeMap<String, String> = BTreeMap::new();

    for line in stdout.lines() {
        let Some((_, owner_part)) = line.split_once(" is owned by ") else {
            continue;
        };
        let mut parts = owner_part.split_whitespace();
        if let (Some(name), Some(version)) = (parts.next(), parts.next()) {
            packages
                .entry(name.to_string())
                .or_insert_with(|| version.to_string());
        }
    }

    packages
        .into_iter()
        .map(|(name, version)| CheckResult {
            name,
            version: Some(version),
            source: Some("pacman".to_string()),
            status: CheckStatus::Ok,
            detail: None,
        })
        .collect()
}

async fn detect_flatpak_apps() -> Vec<CheckResult> {
    let Some(flatpak_bin) = resolve_in_path("flatpak") else {
        return Vec::new();
    };

    let args = vec![
        "list".to_string(),
        "--app".to_string(),
        "--columns=name,version,application".to_string(),
    ];

    match run_command_with_timeout(&flatpak_bin, &args, COMMAND_TIMEOUT).await {
        CommandOutcome::Output { stdout, .. } => parse_flatpak_output(&stdout),
        CommandOutcome::Timeout => vec![timeout_row("flatpak", &flatpak_bin)],
        CommandOutcome::IoError(msg) => vec![error_row("flatpak", &flatpak_bin, msg)],
    }
}

pub fn parse_flatpak_output(stdout: &str) -> Vec<CheckResult> {
    let mut results = Vec::new();

    for line in stdout.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        let Some(raw_name) = cols.first().map(|s| s.trim()).filter(|s| !s.is_empty()) else {
            continue;
        };
        let version = cols
            .get(1)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let app_id = cols.get(2).map(|s| s.trim()).filter(|s| !s.is_empty());

        let source = match app_id {
            Some(id) => format!("flatpak ({id})"),
            None => "flatpak".to_string(),
        };

        let (status, detail) = if version.is_some() {
            (CheckStatus::Ok, None)
        } else {
            (
                CheckStatus::UnrecognizedVersion,
                Some("Version non renseignée par Flatpak".to_string()),
            )
        };

        results.push(CheckResult {
            name: raw_name.to_string(),
            version,
            source: Some(source),
            status,
            detail,
        });
    }

    results
}

async fn detect_snap_apps() -> Vec<CheckResult> {
    let Some(snap_bin) = resolve_in_path("snap") else {
        return Vec::new();
    };

    let args = vec!["list".to_string()];

    match run_command_with_timeout(&snap_bin, &args, COMMAND_TIMEOUT).await {
        CommandOutcome::Output {
            stdout, success, ..
        } => {
            if success {
                parse_snap_output(&stdout)
            } else {
                Vec::new()
            }
        }
        CommandOutcome::Timeout => vec![timeout_row("snap", &snap_bin)],
        CommandOutcome::IoError(msg) => vec![error_row("snap", &snap_bin, msg)],
    }
}

pub fn parse_snap_output(stdout: &str) -> Vec<CheckResult> {
    let mut results = Vec::new();

    for line in stdout.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 2 {
            continue;
        }
        let name = cols[0];
        let version = cols[1];
        let notes = cols.get(5).copied().unwrap_or("");

        if notes
            .split(',')
            .any(|flag| matches!(flag.trim(), "base" | "snapd"))
        {
            continue;
        }

        results.push(CheckResult {
            name: name.to_string(),
            version: Some(version.to_string()),
            source: Some("snap".to_string()),
            status: CheckStatus::Ok,
            detail: None,
        });
    }

    results
}

fn timeout_row(manager: &str, binary: &Path) -> CheckResult {
    CheckResult {
        name: format!("Source {manager}"),
        version: None,
        source: Some(binary.display().to_string()),
        status: CheckStatus::Timeout,
        detail: Some(format!("Délai dépassé (> {}s)", COMMAND_TIMEOUT.as_secs())),
    }
}

fn error_row(manager: &str, binary: &Path, msg: String) -> CheckResult {
    CheckResult {
        name: format!("Source {manager}"),
        version: None,
        source: Some(binary.display().to_string()),
        status: CheckStatus::Error,
        detail: Some(msg),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_visibility_filters_hidden_and_nodisplay() {
        let visible = "[Desktop Entry]\nType=Application\nName=Firefox\nExec=firefox %u\n";
        let nodisplay = "[Desktop Entry]\nType=Application\nName=Helper\nNoDisplay=true\n";
        let hidden = "[Desktop Entry]\nType=Application\nName=Old\nHidden=true\n";
        let not_app = "[Desktop Entry]\nType=Link\nName=Docs\n";

        assert!(is_visible_desktop_application(visible));
        assert!(!is_visible_desktop_application(nodisplay));
        assert!(!is_visible_desktop_application(hidden));
        assert!(!is_visible_desktop_application(not_app));
    }

    #[test]
    fn parses_rpm_tsv_and_deduplicates() {
        let sample = "firefox\t162.0\nfirefox\t162.0\ncode\t1.139.1\n";
        let parsed = parse_rpm_output(sample);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "code");
        assert_eq!(parsed[0].version.as_deref(), Some("1.139.1"));
        assert_eq!(parsed[1].name, "firefox");
        assert_eq!(parsed[1].version.as_deref(), Some("162.0"));
    }

    #[test]
    fn parses_dpkg_search_and_query_outputs() {
        let search = "firefox: /usr/share/applications/firefox.desktop\nvlc, vlc-bin: /usr/share/applications/vlc.desktop\n";
        let pkgs = parse_dpkg_search_output(search);
        assert_eq!(pkgs, vec!["firefox", "vlc", "vlc-bin"]);

        let query = "firefox\t128.0+build1\nvlc\t3.0.21-1\n";
        let results = parse_dpkg_query_output(query);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].source.as_deref(), Some("dpkg"));
    }

    #[test]
    fn parses_pacman_output() {
        let sample = "/usr/share/applications/firefox.desktop is owned by firefox 128.0-1\n";
        let results = parse_pacman_output(sample);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "firefox");
        assert_eq!(results[0].version.as_deref(), Some("128.0-1"));
        assert_eq!(results[0].source.as_deref(), Some("pacman"));
    }

    #[test]
    fn parses_flatpak_output_with_missing_version() {
        let sample = "OBS Studio\t32.2.2\tcom.obsproject.Studio\nCustomApp\t\torg.example.App\n";
        let results = parse_flatpak_output(sample);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].status, CheckStatus::Ok);
        assert_eq!(
            results[0].source.as_deref(),
            Some("flatpak (com.obsproject.Studio)")
        );
        assert_eq!(results[1].status, CheckStatus::UnrecognizedVersion);
    }

    #[test]
    fn parses_snap_output_excluding_base_snaps() {
        let sample = "\
Name               Version   Rev    Tracking       Publisher   Notes
bare               1.0       5      latest/stable  canonical✓  base
core22             20240408  1380   latest/stable  canonical✓  base
firefox            128.0     4424   latest/stable  mozilla✓    -
snapd              2.63      21759  latest/stable  canonical✓  snapd
";
        let results = parse_snap_output(sample);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "firefox");
        assert_eq!(results[0].version.as_deref(), Some("128.0"));
        assert_eq!(results[0].source.as_deref(), Some("snap"));
    }
}
