use std::process::Command;

use crate::models::{CatalogItem, CerbosStatus, ManagedService, OsPlatform, ServiceAction};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i32>,
    pub launch_error: bool,
}

impl CommandOutput {
    pub fn succeeded(&self) -> bool {
        !self.launch_error && self.exit_code == Some(0)
    }

    /// Redacted failure message withholding raw stdout/stderr because command output may contain secrets.
    pub fn failure_message(&self, action: &str) -> String {
        let reason = if self.launch_error {
            "The process could not be launched.".to_string()
        } else {
            format!("Exit code: {}.", self.exit_code.unwrap_or(-1))
        };
        format!(
            "{action}. {reason} Command output is withheld because it may contain sensitive information; run the command in your terminal for diagnostics."
        )
    }
}

pub trait CommandRunner: Send + Sync {
    fn run(&self, executable: &str, args: &[&str]) -> CommandOutput;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemCommandRunner;

impl CommandRunner for SystemCommandRunner {
    fn run(&self, executable: &str, args: &[&str]) -> CommandOutput {
        let mut cmd = Command::new(executable);
        cmd.args(args);
        cmd.env("NONINTERACTIVE", "1");
        cmd.stdin(std::process::Stdio::null());
        match cmd.output() {
            Ok(out) => CommandOutput {
                stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
                exit_code: out.status.code(),
                launch_error: false,
            },
            Err(_) => CommandOutput {
                stdout: String::new(),
                stderr: String::new(),
                exit_code: None,
                launch_error: true,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlatformRefresh {
    pub manager_path: Option<String>,
    pub prefix: Option<String>,
    pub services: Vec<ManagedService>,
    pub cerbos_status: Option<CerbosStatus>,
    pub message: String,
    pub error: Option<String>,
}

/// Clean per-OS backend contract implemented independently in `platforms/macos.rs`,
/// `platforms/linux.rs`, and `platforms/windows.rs`.
pub trait PlatformBackend: Send + Sync {
    fn os(&self) -> OsPlatform;

    /// Refresh package manager location, prefix, current-user services, and Cerbos status.
    fn refresh(&self) -> PlatformRefresh;

    /// Launch the official interactive package-manager installer in a visible terminal window.
    fn install_package_manager(&self) -> Result<String, String>;

    /// Perform lifecycle action (run, start, stop, restart, enableAtLogin, disableAtLogin, uninstall)
    /// against an existing service in the current snapshot.
    fn perform_service_action(
        &self,
        manager_path: &str,
        service: &ManagedService,
        action: ServiceAction,
    ) -> Result<String, String>;

    /// Install a regular catalog or search package.
    fn install_package(&self, manager_path: &str, formula: &str) -> Result<String, String>;

    /// Search available packages/formulae.
    fn search_packages(&self, manager_path: &str, query: &str) -> Result<Vec<CatalogItem>, String>;

    /// Install Cerbos (requires `confirmed == true`).
    fn install_cerbos(&self, manager_path: &str, confirmed: bool) -> Result<String, String>;

    /// Register and start the app-owned Cerbos login service with a user-selected policy directory.
    fn start_cerbos(
        &self,
        prefix: &str,
        policy_directory: &str,
        confirmed: bool,
    ) -> Result<String, String>;

    /// Stop and unregister the app-owned Cerbos login service if ownership receipt matches.
    fn stop_cerbos(&self) -> Result<String, String>;
}
