use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OsPlatform {
    Macos,
    Linux,
    Windows,
}

impl OsPlatform {
    pub fn package_manager_name(&self) -> &'static str {
        match self {
            OsPlatform::Macos | OsPlatform::Linux => "Homebrew",
            OsPlatform::Windows => "Scoop",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ServiceAction {
    Run,
    Start,
    Stop,
    Restart,
    EnableAtLogin,
    DisableAtLogin,
    Uninstall,
}

impl ServiceAction {
    pub fn label(&self) -> &'static str {
        match self {
            ServiceAction::Run => "run",
            ServiceAction::Start => "start",
            ServiceAction::Stop => "stop",
            ServiceAction::Restart => "restart",
            ServiceAction::EnableAtLogin => "enable login start",
            ServiceAction::DisableAtLogin => "disable login start",
            ServiceAction::Uninstall => "uninstall",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedService {
    pub id: String,
    pub name: String,
    pub status: String,
    pub running: Option<bool>,
    pub registered: Option<bool>,
    pub pid: Option<u32>,
    pub user: Option<String>,
    pub log_path: Option<String>,
    pub error_log_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub formula: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CerbosStatus {
    pub installed: bool,
    pub registered: Option<bool>,
    pub running: Option<bool>,
    pub login_enabled: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemporalStatus {
    pub installed: bool,
    pub running: bool,
    pub web_ui_address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceDetail {
    pub title: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub label: String,
    pub path: String,
    pub text: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceLogs {
    pub title: String,
    pub entries: Vec<LogEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub os: OsPlatform,
    pub package_manager_name: String,
    pub manager_path: Option<String>,
    pub prefix: Option<String>,
    pub services: Vec<ManagedService>,
    pub catalog: Vec<CatalogItem>,
    pub cerbos_status: Option<CerbosStatus>,
    pub temporal_status: TemporalStatus,
    pub message: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionResponse {
    pub snapshot: AppSnapshot,
    pub output: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResponse {
    pub results: Vec<CatalogItem>,
    pub output: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallManagerResponse {
    pub output: String,
    pub error: Option<String>,
}
