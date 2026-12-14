use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::models::ToolSpec;

pub const DEFAULT_CONFIG_FILE: &str = "vercheck.toml";
pub const DEFAULT_VERSION_REGEX: &str = r"v?(\d+\.\d+(?:\.\d+)?)";

#[derive(Debug, Deserialize)]
struct ConfigFile {
    #[serde(default = "default_include_defaults")]
    include_defaults: bool,
    #[serde(default)]
    tools: Vec<ToolSpec>,
}

fn default_include_defaults() -> bool {
    true
}

pub fn default_tools() -> Vec<ToolSpec> {
    vec![
        tool(
            "git",
            "git",
            &["--version"],
            Some(r"git version\s+(\d+\.\d+(?:\.\d+)?)"),
        ),
        tool(
            "python3",
            "python3",
            &["--version"],
            Some(r"Python\s+(\d+\.\d+(?:\.\d+)?)"),
        ),
        tool(
            "node",
            "node",
            &["--version"],
            Some(r"v?(\d+\.\d+(?:\.\d+)?)"),
        ),
        tool("npm", "npm", &["--version"], Some(r"(\d+\.\d+(?:\.\d+)?)")),
        tool(
            "docker",
            "docker",
            &["--version"],
            Some(r"Docker version\s+(\d+\.\d+(?:\.\d+)?)"),
        ),
        tool(
            "gcc",
            "gcc",
            &["--version"],
            Some(r"(?m)(?:\)\s+|gcc\s+)(\d+\.\d+(?:\.\d+)?)"),
        ),
        tool(
            "rustc",
            "rustc",
            &["--version"],
            Some(r"rustc\s+(\d+\.\d+(?:\.\d+)?)"),
        ),
        tool(
            "cargo",
            "cargo",
            &["--version"],
            Some(r"cargo\s+(\d+\.\d+(?:\.\d+)?)"),
        ),
        tool("go", "go", &["version"], Some(r"go(\d+\.\d+(?:\.\d+)?)")),
        tool(
            "curl",
            "curl",
            &["--version"],
            Some(r"curl\s+(\d+\.\d+(?:\.\d+)?)"),
        ),
        tool(
            "bash",
            "bash",
            &["--version"],
            Some(r"version\s+(\d+\.\d+(?:\.\d+)?)"),
        ),
        tool(
            "code",
            "code",
            &["--version"],
            Some(r"(?m)^(\d+\.\d+(?:\.\d+)?)"),
        ),
    ]
}

fn tool(name: &str, command: &str, args: &[&str], regex: Option<&str>) -> ToolSpec {
    ToolSpec {
        name: name.to_string(),
        command: command.to_string(),
        args: args.iter().map(|arg| (*arg).to_string()).collect(),
        regex: regex.map(str::to_string),
    }
}

pub fn load_tools(explicit_path: Option<&Path>) -> Result<Vec<ToolSpec>, String> {
    let path_to_load = match explicit_path {
        Some(path) => Some(path),
        None => {
            let default_path = Path::new(DEFAULT_CONFIG_FILE);
            if default_path.exists() {
                Some(default_path)
            } else {
                None
            }
        }
    };

    let Some(path) = path_to_load else {
        return Ok(default_tools());
    };

    let raw = fs::read_to_string(path).map_err(|err| {
        format!(
            "Impossible de lire le fichier de configuration '{}': {}",
            path.display(),
            err
        )
    })?;

    parse_and_merge_config(&raw).map_err(|err| {
        format!(
            "Fichier de configuration '{}' invalide: {}",
            path.display(),
            err
        )
    })
}

fn parse_and_merge_config(raw: &str) -> Result<Vec<ToolSpec>, String> {
    let parsed: ConfigFile = toml::from_str(raw).map_err(|err| err.to_string())?;

    let mut result = if parsed.include_defaults {
        default_tools()
    } else {
        Vec::new()
    };

    for custom in parsed.tools {
        if let Some(existing) = result.iter_mut().find(|item| item.name == custom.name) {
            *existing = custom;
        } else {
            result.push(custom);
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_tools_contains_all_required_entries() {
        let names: Vec<String> = default_tools().into_iter().map(|t| t.name).collect();
        for expected in [
            "git", "python3", "node", "npm", "docker", "gcc", "rustc", "cargo", "go", "curl",
            "bash", "code",
        ] {
            assert!(
                names.iter().any(|name| name == expected),
                "Outil manquant dans la liste par défaut: {expected}"
            );
        }
    }

    #[test]
    fn merge_adds_new_tools_and_overrides_existing() {
        let toml_input = r#"
            [[tools]]
            name = "jq"
            command = "jq"

            [[tools]]
            name = "python3"
            command = "/opt/python/bin/python3"
            args = ["-V"]
        "#;

        let merged = parse_and_merge_config(toml_input).expect("TOML valide attendu");
        assert_eq!(merged.len(), default_tools().len() + 1);

        let jq = merged.iter().find(|t| t.name == "jq").expect("jq présent");
        assert_eq!(jq.args, vec!["--version"]);

        let py = merged
            .iter()
            .find(|t| t.name == "python3")
            .expect("python3 présent");
        assert_eq!(py.command, "/opt/python/bin/python3");
        assert_eq!(py.args, vec!["-V"]);
    }

    #[test]
    fn can_disable_defaults_in_config() {
        let toml_input = r#"
            include_defaults = false

            [[tools]]
            name = "make"
            command = "make"
        "#;

        let tools = parse_and_merge_config(toml_input).expect("TOML valide attendu");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "make");
    }

    #[test]
    fn missing_explicit_config_returns_error() {
        let err = load_tools(Some(Path::new("/chemin/inexistant/vercheck.toml")))
            .expect_err("Une erreur est attendue pour un fichier explicitement absent");
        assert!(err.contains("Impossible de lire"));
    }
}
