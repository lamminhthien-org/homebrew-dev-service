//! Linux backend implementation (Linuxbrew + systemd --user Cerbos adapter + desktop terminal installer).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use uuid::Uuid;

use crate::core::backend::{CommandRunner, PlatformBackend, PlatformRefresh, SystemCommandRunner};
use crate::core::brew_common::{
    install_brew_formula, locate_brew, perform_brew_service_action, refresh_brew_services,
    search_brew_formulae,
};
use crate::core::validation::resolve_binary_in_prefix;
use crate::models::{CatalogItem, CerbosStatus, ManagedService, OsPlatform, ServiceAction};

pub const LINUX_CERBOS_UNIT_NAME: &str = "dev.localdevservices.cerbos.service";
pub const LINUX_CERBOS_TOKEN_ENV: &str = "LOCAL_DEV_SERVICES_CERBOS_TOKEN";
pub const LINUX_CERBOS_RECEIPT_FILENAME: &str = "cerbos-systemd-unit.receipt";
pub const LINUX_CERBOS_BINARY_CANDIDATES: &[&str] = &["bin/cerbos"];

const SYSTEMCTL_BIN: &str = "systemctl";

pub const LINUX_HOMEBREW_INSTALL_SCRIPT: &str = "/usr/bin/env -u NONINTERACTIVE /bin/bash -c \"$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh); echo; read -p 'Press Enter to close...' _\"";

fn default_home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/home/unknown"))
}

pub fn linux_brew_fallback_paths(home_dir: &Path) -> Vec<String> {
    let mut paths = vec!["/home/linuxbrew/.linuxbrew/bin/brew".to_string()];
    if let Some(home_brew) = home_dir
        .join(".linuxbrew")
        .join("bin")
        .join("brew")
        .to_str()
    {
        paths.push(home_brew.to_string());
    }
    paths.push("/usr/local/bin/brew".to_string());
    paths
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TerminalCandidate {
    executable: &'static str,
    prefix_args: &'static [&'static str],
}

const TERMINAL_CANDIDATES: &[TerminalCandidate] = &[
    TerminalCandidate {
        executable: "x-terminal-emulator",
        prefix_args: &["-e", "bash", "-lc"],
    },
    TerminalCandidate {
        executable: "gnome-terminal",
        prefix_args: &["--", "bash", "-lc"],
    },
    TerminalCandidate {
        executable: "konsole",
        prefix_args: &["-e", "bash", "-lc"],
    },
    TerminalCandidate {
        executable: "xfce4-terminal",
        prefix_args: &["-x", "bash", "-lc"],
    },
    TerminalCandidate {
        executable: "kitty",
        prefix_args: &["bash", "-lc"],
    },
    TerminalCandidate {
        executable: "alacritty",
        prefix_args: &["-e", "bash", "-lc"],
    },
    TerminalCandidate {
        executable: "xterm",
        prefix_args: &["-e", "bash", "-lc"],
    },
];

/// Probes Linux desktop terminal emulators in priority order to launch an interactive script.
pub fn launch_linux_terminal_installer(
    runner: &dyn CommandRunner,
    script: &str,
) -> Result<String, String> {
    for candidate in TERMINAL_CANDIDATES {
        let mut args: Vec<&str> = Vec::with_capacity(candidate.prefix_args.len() + 1);
        args.extend_from_slice(candidate.prefix_args);
        args.push(script);

        let out = runner.run(candidate.executable, &args);
        if out.succeeded() {
            return Ok(format!(
                "Launched the official Homebrew installer in {}. Follow its interactive prompts there; the app does not receive your password. Installation has not been verified. Refresh after it finishes.",
                candidate.executable
            ));
        }
    }

    Err("Could not launch an interactive desktop terminal emulator. Open your terminal and run the official Homebrew installation command from https://brew.sh/.".to_string())
}

/// Per-user `systemd --user` adapter for managing the app-owned Cerbos login service on Linux.
///
/// Completely cross-platform and unit-testable on any OS using an injected `home_dir`
/// and `Arc<dyn CommandRunner>`.
#[derive(Clone)]
pub struct LinuxCerbosAdapter {
    home_dir: PathBuf,
    runner: Arc<dyn CommandRunner>,
}

impl LinuxCerbosAdapter {
    pub fn new(home_dir: PathBuf, runner: Arc<dyn CommandRunner>) -> Self {
        Self { home_dir, runner }
    }

    pub fn system(runner: Arc<dyn CommandRunner>) -> Self {
        Self::new(default_home_dir(), runner)
    }

    pub fn unit_directory(&self) -> PathBuf {
        self.home_dir.join(".config").join("systemd").join("user")
    }

    pub fn state_directory(&self) -> PathBuf {
        self.home_dir
            .join(".local")
            .join("share")
            .join("LocalDevServices")
    }

    pub fn unit_path(&self) -> PathBuf {
        self.unit_directory().join(LINUX_CERBOS_UNIT_NAME)
    }

    pub fn receipt_path(&self) -> PathBuf {
        self.state_directory().join(LINUX_CERBOS_RECEIPT_FILENAME)
    }

    pub fn status(&self, prefix: &str) -> CerbosStatus {
        let installed = resolve_binary_in_prefix(prefix, LINUX_CERBOS_BINARY_CANDIDATES).is_ok();
        let unit_exists = fs::symlink_metadata(self.unit_path()).is_ok();
        let receipt_exists = fs::symlink_metadata(self.receipt_path()).is_ok();

        if !unit_exists && !receipt_exists {
            return CerbosStatus {
                installed,
                registered: Some(false),
                running: None,
                login_enabled: false,
                detail: "No app-owned Cerbos systemd user unit was found. Other Cerbos processes are not checked.".to_string(),
            };
        }

        if self.owned_unit_bytes().is_err() {
            return CerbosStatus {
                installed,
                registered: None,
                running: None,
                login_enabled: false,
                detail: "The Cerbos systemd user unit or ownership receipt conflicts with another file; no changes were made.".to_string(),
            };
        }

        let show = self.runner.run(
            SYSTEMCTL_BIN,
            &[
                "--user",
                "show",
                "--property=FragmentPath,ActiveState,UnitFileState",
                LINUX_CERBOS_UNIT_NAME,
            ],
        );

        if show.launch_error {
            return CerbosStatus {
                installed,
                registered: None,
                running: None,
                login_enabled: true,
                detail: "Could not query systemd --user; registration and running state are unknown.".to_string(),
            };
        }

        if !show.succeeded() {
            return CerbosStatus {
                installed,
                registered: None,
                running: None,
                login_enabled: true,
                detail: "App-owned systemd user unit exists, but systemd --user could not verify its state.".to_string(),
            };
        }

        let parsed = SystemdUnitShow::parse(&show.stdout);
        if !self.matches_fragment_path(parsed.fragment_path.as_deref()) {
            return CerbosStatus {
                installed,
                registered: None,
                running: None,
                login_enabled: true,
                detail: "App-owned systemd user unit exists, but systemd loaded a different unit path or has not loaded it.".to_string(),
            };
        }

        let login_enabled = matches!(
            parsed.unit_file_state.as_deref(),
            Some("enabled" | "enabled-runtime")
        );
        let registered = Some(true);
        let running = match parsed.active_state.as_deref() {
            Some("active" | "reloading") => Some(true),
            Some("inactive" | "failed" | "deactivating" | "activating") => Some(false),
            _ => None,
        };

        let state_note = match running {
            Some(true) => "Service is active; readiness is not verified.",
            Some(false) => "Service is registered with systemd --user but not currently active.",
            None => "Service is registered with systemd --user; running state is unknown.",
        };

        CerbosStatus {
            installed,
            registered,
            running,
            login_enabled,
            detail: format!("App-owned systemd user service verified. {state_note}"),
        }
    }

    pub fn start(
        &self,
        prefix: &str,
        policy_directory: &str,
        confirmed: bool,
    ) -> Result<String, String> {
        if !confirmed {
            return Err(
                "Starting Cerbos requires explicit confirmation of its network exposure."
                    .to_string(),
            );
        }

        let binary_path = resolve_binary_in_prefix(prefix, LINUX_CERBOS_BINARY_CANDIDATES)?;
        let binary_str = binary_path
            .to_str()
            .ok_or_else(|| "Resolved Cerbos binary path is not valid UTF-8.".to_string())?;

        let canonical_policy = validate_policy_directory(policy_directory)?;
        let policy_str = canonical_policy
            .to_str()
            .ok_or_else(|| "Selected Cerbos policy directory is not valid UTF-8.".to_string())?;

        if binary_str.contains(['\n', '\r', '\0']) || policy_str.contains(['\n', '\r', '\0']) {
            return Err(
                "Cerbos binary or policy path contains unsupported control characters.".to_string(),
            );
        }

        let token = Uuid::new_v4().to_string();
        let unit_contents = build_systemd_unit(binary_str, policy_str, &token);
        let unit_bytes = unit_contents.into_bytes();

        fs::create_dir_all(self.unit_directory())
            .map_err(|_| "Could not create ~/.config/systemd/user directory.".to_string())?;
        create_state_dir(&self.state_directory())?;

        let unit_path = self.unit_path();
        let receipt_path = self.receipt_path();

        // Exclusive file creation ensures an existing foreign unit or receipt is NEVER overwritten.
        write_exclusive_file(&unit_path, &unit_bytes)?;

        if let Err(receipt_err) = write_exclusive_file(&receipt_path, &unit_bytes) {
            if !self.remove_if_unchanged(&unit_path, &unit_bytes) {
                return Err(format!(
                    "Could not create the ownership receipt or remove the newly created systemd unit. Inspect {}; it may start at login.",
                    unit_path.display()
                ));
            }
            return Err(receipt_err);
        }

        let reload = self
            .runner
            .run(SYSTEMCTL_BIN, &["--user", "daemon-reload"]);
        if !reload.succeeded() {
            return Err(self.rollback_after_failure(
                &unit_path,
                &receipt_path,
                &unit_bytes,
                if reload.launch_error {
                    "Could not launch systemctl --user.".to_string()
                } else {
                    format!(
                        "systemctl --user daemon-reload failed (exit {}).",
                        reload.exit_code.unwrap_or(-1)
                    )
                },
            ));
        }

        let enable = self.runner.run(
            SYSTEMCTL_BIN,
            &["--user", "enable", "--now", LINUX_CERBOS_UNIT_NAME],
        );
        if !enable.succeeded() {
            let reason = if enable.launch_error {
                "Could not launch systemctl --user.".to_string()
            } else {
                format!(
                    "systemctl --user could not enable and start Cerbos (exit {}).",
                    enable.exit_code.unwrap_or(-1)
                )
            };
            let msg = self.rollback_after_failure(&unit_path, &receipt_path, &unit_bytes, reason);
            let _ = self
                .runner
                .run(SYSTEMCTL_BIN, &["--user", "daemon-reload"]);
            return Err(msg);
        }

        Ok("Cerbos login service enabled and started via systemd --user. Readiness is not verified.".to_string())
    }

    pub fn stop(&self) -> Result<String, String> {
        let expected_bytes = self.owned_unit_bytes()?;

        let show = self.runner.run(
            SYSTEMCTL_BIN,
            &[
                "--user",
                "show",
                "--property=FragmentPath,ActiveState,UnitFileState",
                LINUX_CERBOS_UNIT_NAME,
            ],
        );

        let parsed = SystemdUnitShow::parse(&show.stdout);
        if !show.succeeded() || !self.matches_fragment_path(parsed.fragment_path.as_deref()) {
            return Err(
                "Cannot verify the loaded systemd Cerbos service belongs to this app; nothing was stopped or removed."
                    .to_string(),
            );
        }

        let disable = self.runner.run(
            SYSTEMCTL_BIN,
            &["--user", "disable", "--now", LINUX_CERBOS_UNIT_NAME],
        );
        if !disable.succeeded() {
            return Err(format!(
                "systemctl --user could not disable and stop the app-owned Cerbos service (exit {}).",
                disable.exit_code.unwrap_or(-1)
            ));
        }

        let unit_path = self.unit_path();
        let receipt_path = self.receipt_path();

        if !self.is_owned_regular_file(&unit_path)
            || !self.is_owned_regular_file(&receipt_path)
            || fs::read(&unit_path).ok().as_deref() != Some(expected_bytes.as_slice())
            || fs::read(&receipt_path).ok().as_deref() != Some(expected_bytes.as_slice())
        {
            return Err(
                "Cerbos was disabled, but its files changed and were not removed.".to_string(),
            );
        }

        fs::remove_file(&unit_path)
            .map_err(|_| "Cerbos was disabled, but the systemd unit file could not be removed.".to_string())?;
        fs::remove_file(&receipt_path)
            .map_err(|_| "Cerbos was disabled, but the ownership receipt could not be removed.".to_string())?;

        let _ = self
            .runner
            .run(SYSTEMCTL_BIN, &["--user", "daemon-reload"]);

        Ok("Cerbos login service stopped and unregistered from systemd --user.".to_string())
    }

    fn rollback_after_failure(
        &self,
        unit_path: &Path,
        receipt_path: &Path,
        expected_bytes: &[u8],
        reason: String,
    ) -> String {
        let removed_unit = self.remove_if_unchanged(unit_path, expected_bytes);
        let removed_receipt = self.remove_if_unchanged(receipt_path, expected_bytes);

        if !removed_unit {
            return format!(
                "{reason} Rollback could not remove the newly created systemd unit at {}; inspect it manually.",
                unit_path.display()
            );
        }
        if !removed_receipt {
            return format!(
                "{reason} Rollback could not remove the ownership receipt at {}.",
                receipt_path.display()
            );
        }
        reason
    }

    fn owned_unit_bytes(&self) -> Result<Vec<u8>, String> {
        let unit_path = self.unit_path();
        let receipt_path = self.receipt_path();

        if !self.is_owned_regular_file(&unit_path) || !self.is_owned_regular_file(&receipt_path) {
            return Err(
                "No verifiable app-owned Cerbos systemd unit was found; nothing was changed."
                    .to_string(),
            );
        }

        let unit_bytes = fs::read(&unit_path).map_err(|_| {
            "No verifiable app-owned Cerbos systemd unit was found; nothing was changed."
                .to_string()
        })?;
        let receipt_bytes = fs::read(&receipt_path).map_err(|_| {
            "No verifiable app-owned Cerbos systemd unit was found; nothing was changed."
                .to_string()
        })?;

        if unit_bytes != receipt_bytes {
            return Err(
                "No verifiable app-owned Cerbos systemd unit was found; nothing was changed."
                    .to_string(),
            );
        }

        let text = std::str::from_utf8(&unit_bytes).map_err(|_| {
            "No verifiable app-owned Cerbos systemd unit was found; nothing was changed."
                .to_string()
        })?;

        if !has_valid_cerbos_token(text) {
            return Err(
                "No verifiable app-owned Cerbos systemd unit was found; nothing was changed."
                    .to_string(),
            );
        }

        Ok(unit_bytes)
    }

    fn is_owned_regular_file(&self, path: &Path) -> bool {
        let Ok(meta) = fs::symlink_metadata(path) else {
            return false;
        };
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.nlink() != 1 {
                return false;
            }
            if let Ok(home_meta) = fs::metadata(&self.home_dir) {
                if meta.uid() != home_meta.uid() {
                    return false;
                }
            }
        }
        true
    }

    fn matches_fragment_path(&self, fragment_path: Option<&str>) -> bool {
        let Some(actual) = fragment_path else {
            return false;
        };
        let unit_path = self.unit_path();
        if Path::new(actual) == unit_path {
            return true;
        }
        match (fs::canonicalize(actual), fs::canonicalize(&unit_path)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
    }

    fn remove_if_unchanged(&self, path: &Path, expected_bytes: &[u8]) -> bool {
        if !self.is_owned_regular_file(path) {
            return false;
        }
        let Ok(current) = fs::read(path) else {
            return false;
        };
        if current != expected_bytes {
            return false;
        }
        fs::remove_file(path).is_ok()
    }
}

#[derive(Debug, Default)]
struct SystemdUnitShow {
    fragment_path: Option<String>,
    active_state: Option<String>,
    unit_file_state: Option<String>,
}

impl SystemdUnitShow {
    fn parse(output: &str) -> Self {
        let mut parsed = Self::default();
        for line in output.lines() {
            let trimmed = line.trim();
            if let Some(val) = trimmed.strip_prefix("FragmentPath=") {
                if !val.is_empty() {
                    parsed.fragment_path = Some(val.to_string());
                }
            } else if let Some(val) = trimmed.strip_prefix("ActiveState=") {
                if !val.is_empty() {
                    parsed.active_state = Some(val.to_string());
                }
            } else if let Some(val) = trimmed.strip_prefix("UnitFileState=") {
                if !val.is_empty() {
                    parsed.unit_file_state = Some(val.to_string());
                }
            }
        }
        parsed
    }
}

fn escape_systemd_quoted(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' => out.push_str("$$"),
            '%' => out.push_str("%%"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn build_systemd_unit(binary_path: &str, canonical_policy_path: &str, token: &str) -> String {
    let escaped_bin = escape_systemd_quoted(binary_path);
    let escaped_policy = escape_systemd_quoted(canonical_policy_path);

    format!(
        "[Unit]\n\
Description=Cerbos Authorization Server (Local Dev Services)\n\
After=network.target\n\
\n\
[Service]\n\
Type=simple\n\
Environment=\"{LINUX_CERBOS_TOKEN_ENV}={token}\"\n\
ExecStart=\"{escaped_bin}\" server \"--set=storage.disk.directory={escaped_policy}\"\n\
Restart=on-failure\n\
\n\
[Install]\n\
WantedBy=default.target\n"
    )
}

fn has_valid_cerbos_token(unit_text: &str) -> bool {
    let prefix = format!("Environment=\"{LINUX_CERBOS_TOKEN_ENV}=");
    for line in unit_text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(&prefix) {
            if let Some(token) = rest.strip_suffix('"') {
                if Uuid::parse_str(token).is_ok() {
                    return true;
                }
            }
        }
    }
    false
}

fn validate_policy_directory(policy_directory: &str) -> Result<PathBuf, String> {
    if policy_directory.is_empty() || policy_directory.contains('\0') {
        return Err("Select an existing absolute Cerbos policy directory.".to_string());
    }
    let path = Path::new(policy_directory);
    if !path.is_absolute() {
        return Err("Select an existing absolute Cerbos policy directory.".to_string());
    }
    let meta = fs::metadata(path)
        .map_err(|_| "The selected Cerbos policy directory is not readable.".to_string())?;
    if !meta.is_dir() {
        return Err("The selected Cerbos policy directory is not a directory.".to_string());
    }
    fs::read_dir(path)
        .map_err(|_| "The selected Cerbos policy directory is not readable.".to_string())?;
    fs::canonicalize(path)
        .map_err(|_| "The selected Cerbos policy directory could not be resolved.".to_string())
}

fn create_state_dir(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path)
        .map_err(|_| "Could not create local state directory.".to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn write_exclusive_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    let mut file = opts.open(path).map_err(|_| {
        format!(
            "Cannot create {filename}; it may already exist or be inaccessible. No existing file was overwritten."
        )
    })?;

    if file.write_all(bytes).is_err() || file.flush().is_err() {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(format!("Could not write {filename}."));
    }

    Ok(())
}

pub struct LinuxBackend {
    home_dir: PathBuf,
    runner: Arc<dyn CommandRunner>,
    cerbos: LinuxCerbosAdapter,
}

impl LinuxBackend {
    pub fn new() -> Self {
        let home_dir = default_home_dir();
        let runner: Arc<dyn CommandRunner> = Arc::new(SystemCommandRunner);
        let cerbos = LinuxCerbosAdapter::new(home_dir.clone(), Arc::clone(&runner));
        Self {
            home_dir,
            runner,
            cerbos,
        }
    }

    pub fn with_runner(home_dir: PathBuf, runner: Arc<dyn CommandRunner>) -> Self {
        let cerbos = LinuxCerbosAdapter::new(home_dir.clone(), Arc::clone(&runner));
        Self {
            home_dir,
            runner,
            cerbos,
        }
    }

    pub fn cerbos_adapter(&self) -> &LinuxCerbosAdapter {
        &self.cerbos
    }
}

impl Default for LinuxBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformBackend for LinuxBackend {
    fn os(&self) -> OsPlatform {
        OsPlatform::Linux
    }

    fn refresh(&self) -> PlatformRefresh {
        let fallback_owned = linux_brew_fallback_paths(&self.home_dir);
        let fallback_refs: Vec<&str> = fallback_owned.iter().map(String::as_str).collect();

        let Some(brew_path) = locate_brew(self.runner.as_ref(), &fallback_refs) else {
            return PlatformRefresh {
                manager_path: None,
                prefix: None,
                services: Vec::new(),
                cerbos_status: None,
                message: "Homebrew was not found.".to_string(),
                error: Some(
                    "Homebrew on Linux was not found. Install Homebrew or open https://brew.sh/ to set it up."
                        .to_string(),
                ),
            };
        };

        let (prefix, services_result) = refresh_brew_services(self.runner.as_ref(), &brew_path);
        let cerbos_status = prefix.as_deref().map(|p| self.cerbos.status(p));

        match services_result {
            Ok((services, message)) => PlatformRefresh {
                manager_path: Some(brew_path),
                prefix,
                services,
                cerbos_status,
                message,
                error: None,
            },
            Err(err) => PlatformRefresh {
                manager_path: Some(brew_path),
                prefix,
                services: Vec::new(),
                cerbos_status,
                message: "Could not load services.".to_string(),
                error: Some(err),
            },
        }
    }

    fn install_package_manager(&self) -> Result<String, String> {
        launch_linux_terminal_installer(self.runner.as_ref(), LINUX_HOMEBREW_INSTALL_SCRIPT)
    }

    fn perform_service_action(
        &self,
        manager_path: &str,
        service: &ManagedService,
        action: ServiceAction,
    ) -> Result<String, String> {
        perform_brew_service_action(self.runner.as_ref(), manager_path, service, action)
    }

    fn install_package(&self, manager_path: &str, formula: &str) -> Result<String, String> {
        install_brew_formula(self.runner.as_ref(), manager_path, formula)
    }

    fn search_packages(&self, manager_path: &str, query: &str) -> Result<Vec<CatalogItem>, String> {
        search_brew_formulae(self.runner.as_ref(), manager_path, query)
    }

    fn install_cerbos(&self, manager_path: &str, confirmed: bool) -> Result<String, String> {
        if !confirmed {
            return Err(
                "Cerbos installation cancelled: trust confirmation is required for cerbos/tap/cerbos."
                    .to_string(),
            );
        }

        let tap_out = self.runner.run(manager_path, &["tap", "cerbos/tap"]);
        if !tap_out.succeeded() {
            return Err(format!(
                "{} The formula was not installed; check Homebrew's tap configuration for partial changes.",
                tap_out.failure_message("Homebrew could not configure cerbos/tap")
            ));
        }

        let formula_out = self
            .runner
            .run(manager_path, &["install", "--formula", "cerbos/tap/cerbos"]);
        if !formula_out.succeeded() {
            return Err(format!(
                "{} The cerbos/tap tap remains configured.",
                formula_out.failure_message("Homebrew could not install cerbos/tap/cerbos")
            ));
        }

        Ok("Homebrew configured the cerbos/tap tap and installed the official cerbos/tap/cerbos formula. The tap remains configured.".to_string())
    }

    fn start_cerbos(
        &self,
        prefix: &str,
        policy_directory: &str,
        confirmed: bool,
    ) -> Result<String, String> {
        self.cerbos.start(prefix, policy_directory, confirmed)
    }

    fn stop_cerbos(&self) -> Result<String, String> {
        self.cerbos.stop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::backend::CommandOutput;
    use std::sync::Mutex;
    use tempfile::TempDir;

    struct RecordedCall {
        executable: String,
        args: Vec<String>,
    }

    struct MockRunner {
        calls: Mutex<Vec<RecordedCall>>,
        handler: Box<dyn Fn(&str, &[&str]) -> CommandOutput + Send + Sync>,
    }

    impl MockRunner {
        fn new<F>(handler: F) -> Self
        where
            F: Fn(&str, &[&str]) -> CommandOutput + Send + Sync + 'static,
        {
            Self {
                calls: Mutex::new(Vec::new()),
                handler: Box::new(handler),
            }
        }

        fn recorded_calls(&self) -> Vec<(String, Vec<String>)> {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .map(|c| (c.executable.clone(), c.args.clone()))
                .collect()
        }
    }

    impl CommandRunner for MockRunner {
        fn run(&self, executable: &str, args: &[&str]) -> CommandOutput {
            self.calls.lock().unwrap().push(RecordedCall {
                executable: executable.to_string(),
                args: args.iter().map(|s| (*s).to_string()).collect(),
            });
            (self.handler)(executable, args)
        }
    }

    fn ok_output(stdout: &str) -> CommandOutput {
        CommandOutput {
            stdout: stdout.to_string(),
            stderr: String::new(),
            exit_code: Some(0),
            launch_error: false,
        }
    }

    fn fail_output(code: i32) -> CommandOutput {
        CommandOutput {
            stdout: String::new(),
            stderr: "error".to_string(),
            exit_code: Some(code),
            launch_error: false,
        }
    }

    fn launch_err_output() -> CommandOutput {
        CommandOutput {
            stdout: String::new(),
            stderr: String::new(),
            exit_code: None,
            launch_error: true,
        }
    }

    fn create_fake_cerbos_prefix(root: &Path) -> PathBuf {
        let prefix = root.join("linuxbrew");
        let bin_dir = prefix.join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let binary = bin_dir.join("cerbos");
        fs::write(&binary, b"#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
        }
        prefix
    }

    #[test]
    fn systemd_unit_generation_enable_show_status_and_disable_cleanup() {
        let tmp = TempDir::new().unwrap();
        let prefix = create_fake_cerbos_prefix(tmp.path());
        let policy_dir = tmp.path().join("policies with spaces");
        fs::create_dir_all(&policy_dir).unwrap();

        let expected_unit_path = tmp
            .path()
            .join(".config/systemd/user/dev.localdevservices.cerbos.service");
        let show_unit_path = expected_unit_path.clone();
        let active_state = Arc::new(Mutex::new("active".to_string()));
        let active_state_for_mock = Arc::clone(&active_state);

        let runner = Arc::new(MockRunner::new(move |exe, args| {
            assert_eq!(exe, "systemctl");
            match args {
                ["--user", "daemon-reload"] => ok_output(""),
                ["--user", "enable", "--now", "dev.localdevservices.cerbos.service"] => {
                    ok_output("")
                }
                ["--user", "show", "--property=FragmentPath,ActiveState,UnitFileState", "dev.localdevservices.cerbos.service"] => {
                    let st = active_state_for_mock.lock().unwrap().clone();
                    ok_output(&format!(
                        "FragmentPath={}\nActiveState={}\nUnitFileState=enabled\n",
                        show_unit_path.display(),
                        st
                    ))
                }
                ["--user", "disable", "--now", "dev.localdevservices.cerbos.service"] => {
                    ok_output("")
                }
                _ => fail_output(1),
            }
        }));

        let adapter = LinuxCerbosAdapter::new(
            tmp.path().to_path_buf(),
            runner.clone() as Arc<dyn CommandRunner>,
        );

        let initial = adapter.status(prefix.to_str().unwrap());
        assert!(initial.installed);
        assert_eq!(initial.registered, Some(false));
        assert_eq!(initial.running, None);
        assert!(!initial.login_enabled);

        adapter
            .start(prefix.to_str().unwrap(), policy_dir.to_str().unwrap(), true)
            .expect("systemd start should succeed");

        assert!(expected_unit_path.exists());
        assert!(adapter.receipt_path().exists());

        let unit_text = fs::read_to_string(&expected_unit_path).unwrap();
        let receipt_text = fs::read_to_string(adapter.receipt_path()).unwrap();
        assert_eq!(unit_text, receipt_text);
        assert!(unit_text.contains("[Unit]"));
        assert!(unit_text.contains("Description=Cerbos Authorization Server (Local Dev Services)"));
        assert!(unit_text.contains("LOCAL_DEV_SERVICES_CERBOS_TOKEN="));
        assert!(unit_text.contains("WantedBy=default.target"));

        let canonical_bin = fs::canonicalize(prefix.join("bin/cerbos")).unwrap();
        let canonical_policy = fs::canonicalize(&policy_dir).unwrap();
        assert!(unit_text.contains(&format!(
            "ExecStart=\"{}\" server \"--set=storage.disk.directory={}\"",
            canonical_bin.display(),
            canonical_policy.display()
        )));

        let active_status = adapter.status(prefix.to_str().unwrap());
        assert_eq!(active_status.registered, Some(true));
        assert_eq!(active_status.running, Some(true));
        assert!(active_status.login_enabled);

        // Verify inactive/failed state parsing
        *active_state.lock().unwrap() = "failed".to_string();
        let failed_status = adapter.status(prefix.to_str().unwrap());
        assert_eq!(failed_status.registered, Some(true));
        assert_eq!(failed_status.running, Some(false));

        adapter.stop().expect("systemd stop should succeed");
        assert!(!expected_unit_path.exists());
        assert!(!adapter.receipt_path().exists());

        let calls = runner.recorded_calls();
        assert!(calls.iter().any(|(exe, args)| {
            exe == "systemctl"
                && args
                    == &[
                        "--user",
                        "enable",
                        "--now",
                        "dev.localdevservices.cerbos.service",
                    ]
        }));
        assert!(calls.iter().any(|(exe, args)| {
            exe == "systemctl"
                && args
                    == &[
                        "--user",
                        "disable",
                        "--now",
                        "dev.localdevservices.cerbos.service",
                    ]
        }));
    }

    #[test]
    fn foreign_unit_file_never_overwritten_or_stopped() {
        let tmp = TempDir::new().unwrap();
        let prefix = create_fake_cerbos_prefix(tmp.path());
        let policy_dir = tmp.path().join("policies");
        fs::create_dir_all(&policy_dir).unwrap();

        let unit_dir = tmp.path().join(".config/systemd/user");
        fs::create_dir_all(&unit_dir).unwrap();
        let unit_path = unit_dir.join("dev.localdevservices.cerbos.service");
        let foreign_content = b"[Service]\nExecStart=/usr/bin/cerbos\n";
        fs::write(&unit_path, foreign_content).unwrap();

        let runner = Arc::new(MockRunner::new(|_, _| ok_output("")));
        let adapter = LinuxCerbosAdapter::new(
            tmp.path().to_path_buf(),
            runner.clone() as Arc<dyn CommandRunner>,
        );

        assert!(adapter
            .start(prefix.to_str().unwrap(), policy_dir.to_str().unwrap(), true)
            .is_err());
        assert!(adapter.stop().is_err());

        let st = adapter.status(prefix.to_str().unwrap());
        assert_eq!(st.registered, None);
        assert!(!st.login_enabled);

        assert_eq!(fs::read(&unit_path).unwrap(), foreign_content);
        assert!(runner.recorded_calls().is_empty());
    }

    #[test]
    fn foreign_fragment_path_in_systemctl_show_is_not_stopped() {
        let tmp = TempDir::new().unwrap();
        let prefix = create_fake_cerbos_prefix(tmp.path());
        let policy_dir = tmp.path().join("policies");
        fs::create_dir_all(&policy_dir).unwrap();

        let runner = Arc::new(MockRunner::new(|_, args| match args {
            ["--user", "daemon-reload"] => ok_output(""),
            ["--user", "enable", "--now", "dev.localdevservices.cerbos.service"] => ok_output(""),
            ["--user", "show", ..] => ok_output(
                "FragmentPath=/etc/systemd/user/dev.localdevservices.cerbos.service\nActiveState=active\nUnitFileState=enabled\n",
            ),
            _ => fail_output(1),
        }));

        let adapter = LinuxCerbosAdapter::new(
            tmp.path().to_path_buf(),
            runner.clone() as Arc<dyn CommandRunner>,
        );

        adapter
            .start(prefix.to_str().unwrap(), policy_dir.to_str().unwrap(), true)
            .unwrap();

        assert_eq!(adapter.status(prefix.to_str().unwrap()).registered, None);
        assert!(adapter.stop().is_err());

        let calls = runner.recorded_calls();
        assert!(!calls
            .iter()
            .any(|(_, args)| args.iter().any(|a| a == "disable")));
        assert!(adapter.unit_path().exists());
        assert!(adapter.receipt_path().exists());
    }

    #[test]
    fn failed_systemctl_enable_rolls_back_unit_and_receipt() {
        let tmp = TempDir::new().unwrap();
        let prefix = create_fake_cerbos_prefix(tmp.path());
        let policy_dir = tmp.path().join("policies");
        fs::create_dir_all(&policy_dir).unwrap();

        let runner = Arc::new(MockRunner::new(|_, args| match args {
            ["--user", "daemon-reload"] => ok_output(""),
            ["--user", "enable", "--now", "dev.localdevservices.cerbos.service"] => fail_output(1),
            _ => fail_output(1),
        }));

        let adapter = LinuxCerbosAdapter::new(
            tmp.path().to_path_buf(),
            runner.clone() as Arc<dyn CommandRunner>,
        );

        let err = adapter
            .start(prefix.to_str().unwrap(), policy_dir.to_str().unwrap(), true)
            .unwrap_err();
        assert!(err.contains("exit 1"));
        assert!(!adapter.unit_path().exists());
        assert!(!adapter.receipt_path().exists());
    }

    #[test]
    fn cerbos_tap_and_formula_install_on_linux() {
        let tmp = TempDir::new().unwrap();
        let brew_path = "/home/linuxbrew/.linuxbrew/bin/brew";

        // 1. Consent required
        let runner_consent = Arc::new(MockRunner::new(|_, _| ok_output("")));
        let backend_consent = LinuxBackend::with_runner(
            tmp.path().to_path_buf(),
            runner_consent.clone() as Arc<dyn CommandRunner>,
        );
        assert!(backend_consent.install_cerbos(brew_path, false).is_err());
        assert!(runner_consent.recorded_calls().is_empty());

        // 2. Full success uses --formula (not --cask)
        let runner_ok = Arc::new(MockRunner::new(|exe, args| {
            assert_eq!(exe, "/home/linuxbrew/.linuxbrew/bin/brew");
            match args {
                ["tap", "cerbos/tap"] => ok_output(""),
                ["install", "--formula", "cerbos/tap/cerbos"] => ok_output(""),
                _ => fail_output(1),
            }
        }));
        let backend_ok = LinuxBackend::with_runner(
            tmp.path().to_path_buf(),
            runner_ok.clone() as Arc<dyn CommandRunner>,
        );
        let msg = backend_ok.install_cerbos(brew_path, true).unwrap();
        assert!(msg.contains("formula"));
        let calls = runner_ok.recorded_calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].1, vec!["tap", "cerbos/tap"]);
        assert_eq!(calls[1].1, vec!["install", "--formula", "cerbos/tap/cerbos"]);

        // 3. Partial failure preserves tap message
        let runner_partial = Arc::new(MockRunner::new(|_, args| match args {
            ["tap", "cerbos/tap"] => ok_output(""),
            ["install", "--formula", "cerbos/tap/cerbos"] => fail_output(2),
            _ => fail_output(1),
        }));
        let backend_partial = LinuxBackend::with_runner(
            tmp.path().to_path_buf(),
            runner_partial as Arc<dyn CommandRunner>,
        );
        let partial_err = backend_partial.install_cerbos(brew_path, true).unwrap_err();
        assert!(partial_err.contains("The cerbos/tap tap remains configured."));
    }

    #[test]
    fn linux_terminal_installer_fallback_logic() {
        let tmp = TempDir::new().unwrap();

        // Succeeds on kitty after earlier terminals fail to launch
        let runner_kitty = Arc::new(MockRunner::new(|exe, args| {
            if exe == "kitty" {
                assert_eq!(args[0], "bash");
                assert_eq!(args[1], "-lc");
                assert!(args[2].contains("Homebrew/install/HEAD/install.sh"));
                ok_output("")
            } else {
                launch_err_output()
            }
        }));
        let backend_kitty = LinuxBackend::with_runner(
            tmp.path().to_path_buf(),
            runner_kitty.clone() as Arc<dyn CommandRunner>,
        );
        let ok_msg = backend_kitty.install_package_manager().unwrap();
        assert!(ok_msg.contains("kitty"));

        let tried: Vec<String> = runner_kitty
            .recorded_calls()
            .into_iter()
            .map(|(exe, _)| exe)
            .collect();
        assert_eq!(
            tried,
            vec![
                "x-terminal-emulator",
                "gnome-terminal",
                "konsole",
                "xfce4-terminal",
                "kitty"
            ]
        );

        // All terminals unavailable -> clean manual instructions pointing to https://brew.sh/
        let runner_none = Arc::new(MockRunner::new(|_, _| launch_err_output()));
        let backend_none = LinuxBackend::with_runner(
            tmp.path().to_path_buf(),
            runner_none.clone() as Arc<dyn CommandRunner>,
        );
        let err_msg = backend_none.install_package_manager().unwrap_err();
        assert!(err_msg.contains("https://brew.sh/"));
        assert_eq!(runner_none.recorded_calls().len(), TERMINAL_CANDIDATES.len());
    }
}
