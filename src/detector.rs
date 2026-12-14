use std::collections::HashMap;
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use futures::future::join_all;
use regex::Regex;
use tokio::process::Command;
use tokio::time::timeout;

use crate::config::DEFAULT_VERSION_REGEX;
use crate::models::{CheckResult, CheckStatus, SystemReport, ToolSpec};

pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);

pub(crate) enum CommandOutcome {
    Output {
        stdout: String,
        stderr: String,
        success: bool,
        exit_code: Option<i32>,
    },
    Timeout,
    IoError(String),
}

impl CommandOutcome {
    pub(crate) fn combined_output(stdout: &str, stderr: &str) -> String {
        match (stdout.trim().is_empty(), stderr.trim().is_empty()) {
            (false, true) => stdout.to_string(),
            (true, false) => stderr.to_string(),
            (false, false) => format!("{stdout}\n{stderr}"),
            (true, true) => String::new(),
        }
    }
}

pub async fn run_all_checks(tools: Vec<ToolSpec>, include_apps: bool) -> SystemReport {
    let kernel_handle = tokio::spawn(detect_kernel());
    let distro_handle = tokio::spawn(detect_distribution());
    let apps_handle = include_apps.then(|| tokio::spawn(crate::apps::detect_installed_apps()));

    let tool_handles: Vec<(String, tokio::task::JoinHandle<CheckResult>)> = tools
        .into_iter()
        .map(|spec| {
            let name = spec.name.clone();
            let handle = tokio::spawn(async move { detect_tool(spec).await });
            (name, handle)
        })
        .collect();

    let (kernel_res, distro_res) = tokio::join!(kernel_handle, distro_handle);

    let system = vec![
        unwrap_join_result("Noyau Linux", kernel_res),
        unwrap_join_result("Distribution", distro_res),
    ];

    let tool_futures = tool_handles
        .into_iter()
        .map(|(name, handle)| async move { unwrap_join_result(&name, handle.await) });
    let tools = join_all(tool_futures).await;

    let apps = match apps_handle {
        Some(handle) => match handle.await {
            Ok(list) => Some(list),
            Err(err) => Some(vec![CheckResult {
                name: "Logiciels".to_string(),
                version: None,
                source: None,
                status: CheckStatus::Error,
                detail: Some(format!("Erreur interne de tâche asynchrone: {err}")),
            }]),
        },
        None => None,
    };

    SystemReport {
        system,
        tools,
        apps,
    }
}

fn unwrap_join_result(
    name: &str,
    result: Result<CheckResult, tokio::task::JoinError>,
) -> CheckResult {
    match result {
        Ok(check) => check,
        Err(err) => CheckResult {
            name: name.to_string(),
            version: None,
            source: None,
            status: CheckStatus::Error,
            detail: Some(format!("Erreur interne de tâche asynchrone: {err}")),
        },
    }
}

async fn detect_kernel() -> CheckResult {
    let name = "Noyau Linux".to_string();
    let Some(uname_path) = resolve_in_path("uname") else {
        return CheckResult {
            name,
            version: None,
            source: None,
            status: CheckStatus::NotFound,
            detail: Some("Binaire 'uname' introuvable dans $PATH".to_string()),
        };
    };

    let source = Some(format!("{} -r", uname_path.display()));
    let args = vec!["-r".to_string()];

    match run_command_with_timeout(&uname_path, &args, COMMAND_TIMEOUT).await {
        CommandOutcome::Output {
            stdout,
            stderr,
            success,
            exit_code,
        } => {
            let combined = CommandOutcome::combined_output(&stdout, &stderr);
            let trimmed = combined.trim();
            if success && !trimmed.is_empty() {
                CheckResult {
                    name,
                    version: Some(trimmed.to_string()),
                    source,
                    status: CheckStatus::Ok,
                    detail: None,
                }
            } else {
                CheckResult {
                    name,
                    version: None,
                    source,
                    status: CheckStatus::Error,
                    detail: Some(format!("Échec de `uname -r` (code: {:?})", exit_code)),
                }
            }
        }
        CommandOutcome::Timeout => CheckResult {
            name,
            version: None,
            source,
            status: CheckStatus::Timeout,
            detail: Some("Délai dépassé (> 3s)".to_string()),
        },
        CommandOutcome::IoError(msg) => CheckResult {
            name,
            version: None,
            source,
            status: CheckStatus::Error,
            detail: Some(msg),
        },
    }
}

async fn detect_distribution() -> CheckResult {
    const OS_RELEASE_PATH: &str = "/etc/os-release";
    let name = "Distribution".to_string();
    let source = Some(OS_RELEASE_PATH.to_string());

    let read_result = timeout(COMMAND_TIMEOUT, tokio::fs::read_to_string(OS_RELEASE_PATH)).await;

    match read_result {
        Ok(Ok(content)) => match parse_os_release(&content) {
            Some(distro) => CheckResult {
                name,
                version: Some(distro),
                source,
                status: CheckStatus::Ok,
                detail: None,
            },
            None => CheckResult {
                name,
                version: None,
                source,
                status: CheckStatus::UnrecognizedVersion,
                detail: Some("Champs PRETTY_NAME/NAME introuvables".to_string()),
            },
        },
        Ok(Err(err)) => CheckResult {
            name,
            version: None,
            source,
            status: CheckStatus::NotFound,
            detail: Some(format!("Lecture impossible: {err}")),
        },
        Err(_) => CheckResult {
            name,
            version: None,
            source,
            status: CheckStatus::Timeout,
            detail: Some("Délai dépassé lors de la lecture (> 3s)".to_string()),
        },
    }
}

pub fn parse_os_release(content: &str) -> Option<String> {
    let mut fields: HashMap<&str, String> = HashMap::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let cleaned = unquote_os_release_value(value.trim());
            if !cleaned.is_empty() {
                fields.insert(key.trim(), cleaned);
            }
        }
    }

    if let Some(pretty) = fields.get("PRETTY_NAME") {
        return Some(pretty.clone());
    }

    match (
        fields.get("NAME"),
        fields.get("VERSION").or_else(|| fields.get("VERSION_ID")),
    ) {
        (Some(name), Some(version)) => Some(format!("{name} {version}")),
        (Some(name), None) => Some(name.clone()),
        _ => None,
    }
}

fn unquote_os_release_value(value: &str) -> String {
    let stripped = if (value.starts_with('"') && value.ends_with('"') && value.len() >= 2)
        || (value.starts_with('\'') && value.ends_with('\'') && value.len() >= 2)
    {
        &value[1..value.len() - 1]
    } else {
        value
    };
    stripped.replace("\\\"", "\"").replace("\\\\", "\\")
}

pub async fn detect_tool(spec: ToolSpec) -> CheckResult {
    detect_tool_with_timeout(spec, COMMAND_TIMEOUT).await
}

pub async fn detect_tool_with_timeout(spec: ToolSpec, timeout_duration: Duration) -> CheckResult {
    let Some(binary_path) = resolve_in_path(&spec.command) else {
        return CheckResult {
            name: spec.name,
            version: None,
            source: None,
            status: CheckStatus::NotFound,
            detail: Some(format!("'{}' introuvable dans $PATH", spec.command)),
        };
    };

    let source = Some(binary_path.display().to_string());

    match run_command_with_timeout(&binary_path, &spec.args, timeout_duration).await {
        CommandOutcome::Output {
            stdout,
            stderr,
            success,
            exit_code,
        } => {
            let combined = CommandOutcome::combined_output(&stdout, &stderr);
            match extract_version(&combined, spec.regex.as_deref()) {
                Ok(Some(version)) => CheckResult {
                    name: spec.name,
                    version: Some(version),
                    source,
                    status: CheckStatus::Ok,
                    detail: None,
                },
                Ok(None) => {
                    if !success && combined.trim().is_empty() {
                        CheckResult {
                            name: spec.name,
                            version: None,
                            source,
                            status: CheckStatus::Error,
                            detail: Some(format!("Commande échouée (code: {:?})", exit_code)),
                        }
                    } else {
                        CheckResult {
                            name: spec.name,
                            version: None,
                            source,
                            status: CheckStatus::UnrecognizedVersion,
                            detail: Some("Format de version non reconnu".to_string()),
                        }
                    }
                }
                Err(regex_err) => CheckResult {
                    name: spec.name,
                    version: None,
                    source,
                    status: CheckStatus::Error,
                    detail: Some(format!("Regex invalide: {regex_err}")),
                },
            }
        }
        CommandOutcome::Timeout => CheckResult {
            name: spec.name,
            version: None,
            source,
            status: CheckStatus::Timeout,
            detail: Some(format!("Délai dépassé (> {}s)", timeout_duration.as_secs())),
        },
        CommandOutcome::IoError(msg) => CheckResult {
            name: spec.name,
            version: None,
            source,
            status: CheckStatus::Error,
            detail: Some(msg),
        },
    }
}

pub(crate) async fn run_command_with_timeout(
    binary: &Path,
    args: &[String],
    timeout_duration: Duration,
) -> CommandOutcome {
    let mut cmd = Command::new(binary);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            return CommandOutcome::IoError(format!("Impossible de lancer la commande: {err}"))
        }
    };

    match timeout(timeout_duration, child.wait_with_output()).await {
        Ok(Ok(output)) => CommandOutcome::Output {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            success: output.status.success(),
            exit_code: output.status.code(),
        },
        Ok(Err(err)) => CommandOutcome::IoError(format!("Erreur de lecture de la sortie: {err}")),
        Err(_) => CommandOutcome::Timeout,
    }
}

pub fn extract_version(output: &str, custom_regex: Option<&str>) -> Result<Option<String>, String> {
    let pattern = custom_regex.unwrap_or(DEFAULT_VERSION_REGEX);
    let re = Regex::new(pattern).map_err(|err| err.to_string())?;

    let Some(captures) = re.captures(output) else {
        return Ok(None);
    };

    let matched = captures
        .get(1)
        .or_else(|| captures.get(0))
        .map(|m| m.as_str().trim().to_string());

    Ok(matched.filter(|s| !s.is_empty()))
}

pub fn resolve_in_path(command: &str) -> Option<PathBuf> {
    if command.is_empty() {
        return None;
    }

    let candidate = Path::new(command);
    if command.contains('/') {
        return is_executable_file(candidate).then(|| candidate.to_path_buf());
    }

    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let full_path = dir.join(command);
        if is_executable_file(&full_path) {
            return Some(full_path);
        }
    }

    None
}

fn is_executable_file(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111 != 0),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_tools;

    #[test]
    fn parse_os_release_prefers_pretty_name() {
        let content = r#"
NAME="Fedora Linux"
VERSION="44 (Workstation Edition)"
PRETTY_NAME="Fedora Linux 44 (Workstation Edition)"
"#;
        assert_eq!(
            parse_os_release(content),
            Some("Fedora Linux 44 (Workstation Edition)".to_string())
        );
    }

    #[test]
    fn parse_os_release_falls_back_to_name_and_version() {
        let content = "NAME=\"Alpine Linux\"\nVERSION_ID=3.20\n";
        assert_eq!(
            parse_os_release(content),
            Some("Alpine Linux 3.20".to_string())
        );
    }

    #[test]
    fn extract_version_works_for_default_tool_samples() {
        let samples = [
            ("git", "git version 2.45.2", "2.45.2"),
            ("python3", "Python 3.12.4", "3.12.4"),
            ("node", "v22.3.0", "22.3.0"),
            ("npm", "10.8.1", "10.8.1"),
            ("docker", "Docker version 29.10.1, build 1.fc44", "29.10.1"),
            (
                "gcc",
                "gcc (GCC) 16.2.1 20261029 (Red Hat 16.2.1-3)",
                "16.2.1",
            ),
            ("rustc", "rustc 1.100.1 (20ddd0171 2026-11-25)", "1.100.1"),
            ("cargo", "cargo 1.100.1 (3acc79c0c 2026-11-05)", "1.100.1"),
            (
                "go",
                "go version go1.26.11-X:nodwarf5 linux/amd64",
                "1.26.11",
            ),
            ("curl", "curl 8.18.0 (x86_64-redhat-linux-gnu)", "8.18.0"),
            ("bash", "GNU bash, version 5.3.9(1)-release", "5.3.9"),
            ("code", "1.139.1\nabcdef123456\nx64", "1.139.1"),
        ];

        let defaults = default_tools();
        for (name, sample_output, expected) in samples {
            let spec = defaults
                .iter()
                .find(|t| t.name == name)
                .expect("Outil par défaut présent");
            let extracted =
                extract_version(sample_output, spec.regex.as_deref()).expect("Regex valide");
            assert_eq!(
                extracted.as_deref(),
                Some(expected),
                "Extraction échouée pour {name}"
            );
        }
    }

    #[tokio::test]
    async fn missing_binary_returns_not_found() {
        let spec = ToolSpec {
            name: "outil-inexistant".to_string(),
            command: "vercheck_binaire_totalement_inexistant_12345".to_string(),
            args: vec!["--version".to_string()],
            regex: None,
        };

        let result = detect_tool(spec).await;
        assert_eq!(result.status, CheckStatus::NotFound);
        assert!(result.version.is_none());
    }

    #[tokio::test]
    async fn slow_command_triggers_timeout() {
        let spec = ToolSpec {
            name: "sleep-test".to_string(),
            command: "sleep".to_string(),
            args: vec!["5".to_string()],
            regex: None,
        };

        let result = detect_tool_with_timeout(spec, Duration::from_millis(150)).await;
        assert_eq!(result.status, CheckStatus::Timeout);
        assert!(result.version.is_none());
    }
}
