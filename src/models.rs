use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Ok,
    NotFound,
    Timeout,
    UnrecognizedVersion,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckResult {
    pub name: String,
    pub version: Option<String>,
    pub source: Option<String>,
    pub status: CheckStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub command: String,
    #[serde(default = "default_version_args")]
    pub args: Vec<String>,
    #[serde(default)]
    pub regex: Option<String>,
}

fn default_version_args() -> Vec<String> {
    vec!["--version".to_string()]
}

#[derive(Debug, Clone, Serialize)]
pub struct SystemReport {
    pub system: Vec<CheckResult>,
    pub tools: Vec<CheckResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apps: Option<Vec<CheckResult>>,
}
