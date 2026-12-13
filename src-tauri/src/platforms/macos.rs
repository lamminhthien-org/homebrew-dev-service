//! macOS backend implementation (Homebrew + launchd Cerbos adapter + Terminal.app installer).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use plist::{Dictionary, Value};
use uuid::Uuid;

use crate::core::backend::{CommandRunner, PlatformBackend, PlatformRefresh, SystemCommandRunner};
use crate::core::brew_common::{
    install_brew_formula, locate_brew, perform_brew_service_action, refresh_brew_services,
    search_brew_formulae,
};
use crate::core::validation::resolve_binary_in_prefix;
use crate::models::{CatalogItem, CerbosStatus, ManagedService, OsPlatform, ServiceAction};

pub const MACOS_BREW_FALLBACK_PATHS: &[&str] = &["/opt/homebrew/bin/brew", "/usr/local/bin/brew"];

pub const MACOS_CERBOS_LABEL: &str = "dev.localdevservices.cerbos";
pub const MACOS_CERBOS_TOKEN_ENV: &str = "LOCAL_DEV_SERVICES_CERBOS_TOKEN";
pub const MACOS_CERBOS_RECEIPT_FILENAME: &str = "cerbos-launch-agent.receipt";
pub const MACOS_CERBOS_BINARY_CANDIDATES: &[&str] = &["bin/cerbos"];

const LAUNCHCTL_PATH: &str = "/bin/launchctl";
const OSASCRIPT_PATH: &str = "/usr/bin/osascript";
const HOMEBREW_INSTALL_APPLESCRIPT_CMD: &str = "tell application \"Terminal\" to do script \"/usr/bin/env -u NONINTERACTIVE /bin/bash -c \\\"$(/usr/bin/curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)\\\"\"";

fn current_uid() -> u32 {
    #[cfg(unix)]
    {
        std::fs::metadata("/dev/fd/0")
            .or_else(|_| {
                dirs::home_dir()
                    .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no home"))
                    .and_then(|p| std::fs::metadata(p))
            })
            .map(|m| {
                use std::os::unix::fs::MetadataExt;
                m.uid()
            })
            .unwrap_or(501)
    }
    #[cfg(not(unix))]
    {
        501
    }
}

fn default_home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/Users/unknown"))
}

/// Per-user `launchd` adapter for managing the app-owned Cerbos login agent on macOS.
///
/// Designed to be completely cross-platform and unit-testable with an injected
/// `home_dir`, `uid`, and `Arc<dyn CommandRunner>`.
#[derive(Clone)]
pub struct MacOsCerbosAdapter {
    home_dir: PathBuf,
    uid: u32,
    runner: Arc<dyn CommandRunner>,
}

impl MacOsCerbosAdapter {
    pub fn new(home_dir: PathBuf, uid: u32, runner: Arc<dyn CommandRunner>) -> Self {
        Self {
            home_dir,
            uid,
            runner,
        }
    }

    pub fn system(runner: Arc<dyn CommandRunner>) -> Self {
        Self::new(default_home_dir(), current_uid(), runner)
    }

    pub fn agent_directory(&self) -> PathBuf {
        self.home_dir.join("Library").join("LaunchAgents")
    }

    pub fn state_directory(&self) -> PathBuf {
        self.home_dir
            .join("Library")
            .join("Application Support")
            .join("LocalDevServices")
    }

    pub fn plist_path(&self) -> PathBuf {
        self.agent_directory()
            .join(format!("{MACOS_CERBOS_LABEL}.plist"))
    }

    pub fn receipt_path(&self) -> PathBuf {
        self.state_directory().join(MACOS_CERBOS_RECEIPT_FILENAME)
    }

    pub fn gui_domain(&self) -> String {
        format!("gui/{}", self.uid)
    }

    pub fn launchd_target(&self) -> String {
        format!("gui/{}/{MACOS_CERBOS_LABEL}", self.uid)
    }

    pub fn status(&self, prefix: &str) -> CerbosStatus {
        let installed = resolve_binary_in_prefix(prefix, MACOS_CERBOS_BINARY_CANDIDATES).is_ok();
        let plist_exists = fs::symlink_metadata(self.plist_path()).is_ok();
        let receipt_exists = fs::symlink_metadata(self.receipt_path()).is_ok();

        if !plist_exists && !receipt_exists {
            return CerbosStatus {
                installed,
                registered: Some(false),
                running: None,
                login_enabled: false,
                detail: "No app-owned Cerbos launch agent was found. Other Cerbos processes are not checked.".to_string(),
            };
        }

        if self.owned_plist_bytes().is_err() {
            return CerbosStatus {
                installed,
                registered: None,
                running: None,
                login_enabled: false,
                detail: "The Cerbos launch agent or ownership receipt conflicts with another file; no changes were made.".to_string(),
            };
        }

        let target = self.launchd_target();
        let out = self.runner.run(LAUNCHCTL_PATH, &["print", &target]);
        if out.launch_error {
            return CerbosStatus {
                installed,
                registered: None,
                running: None,
                login_enabled: true,
                detail: "Could not query launchd; registration and readiness are unknown.".to_string(),
            };
        }

        if out.succeeded() && self.matches_loaded_path(&out.stdout) {
            return CerbosStatus {
                installed,
                registered: Some(true),
                running: Self::parse_launchd_running(&out.stdout),
                login_enabled: true,
                detail: "App-owned launch agent registered for login. Readiness is not verified.".to_string(),
            };
        }

        CerbosStatus {
            installed,
            registered: None,
            running: None,
            login_enabled: true,
            detail: "App-owned login agent exists, but its registration could not be verified.".to_string(),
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

        let binary_path = resolve_binary_in_prefix(prefix, MACOS_CERBOS_BINARY_CANDIDATES)?;
        let binary_str = binary_path
            .to_str()
            .ok_or_else(|| "Resolved Cerbos binary path is not valid UTF-8.".to_string())?
            .to_string();

        let canonical_policy = validate_policy_directory(policy_directory)?;
        let policy_str = canonical_policy
            .to_str()
            .ok_or_else(|| "Selected Cerbos policy directory is not valid UTF-8.".to_string())?;

        let token = Uuid::new_v4().to_string();
        let plist_bytes = build_plist_xml(&binary_str, policy_str, &token)?;

        fs::create_dir_all(self.agent_directory())
            .map_err(|_| "Could not create ~/Library/LaunchAgents directory.".to_string())?;
        create_state_dir(&self.state_directory())?;

        let plist_path = self.plist_path();
        let receipt_path = self.receipt_path();

        // Exclusive file creation ensures an existing foreign plist or receipt is NEVER overwritten.
        write_exclusive_file(&plist_path, &plist_bytes)?;

        if let Err(receipt_err) = write_exclusive_file(&receipt_path, &plist_bytes) {
            if !self.remove_if_unchanged(&plist_path, &plist_bytes) {
                return Err(format!(
                    "Could not create the ownership receipt or remove the newly created launch agent. Inspect {}; it may start at login.",
                    plist_path.display()
                ));
            }
            return Err(receipt_err);
        }

        let domain = self.gui_domain();
        let plist_path_str = plist_path
            .to_str()
            .ok_or_else(|| "LaunchAgent plist path is not valid UTF-8.".to_string())?;

        let bootstrap = self
            .runner
            .run(LAUNCHCTL_PATH, &["bootstrap", &domain, plist_path_str]);
        if !bootstrap.succeeded() {
            let reason = if bootstrap.launch_error {
                "Could not launch launchctl.".to_string()
            } else {
                format!(
                    "launchctl could not register Cerbos (exit {}); an existing job may already use this label.",
                    bootstrap.exit_code.unwrap_or(-1)
                )
            };

            let removed_plist = self.remove_if_unchanged(&plist_path, &plist_bytes);
            let removed_receipt = self.remove_if_unchanged(&receipt_path, &plist_bytes);

            if !removed_plist {
                return Err(format!(
                    "Cerbos registration failed and the new launch agent could not be removed. Inspect {}; it may start at login.",
                    plist_path.display()
                ));
            }
            if !removed_receipt {
                return Err(
                    "Cerbos registration failed and its ownership receipt could not be removed."
                        .to_string(),
                );
            }
            return Err(reason);
        }

        Ok("Cerbos login service registered via launchd. Readiness is not verified; after upgrading Cerbos, the service may need recreation.".to_string())
    }

    pub fn stop(&self) -> Result<String, String> {
        let expected_bytes = self.owned_plist_bytes()?;
        let target = self.launchd_target();

        let printed = self.runner.run(LAUNCHCTL_PATH, &["print", &target]);
        if !printed.succeeded() || !self.matches_loaded_path(&printed.stdout) {
            return Err(
                "Cannot verify the loaded Cerbos job belongs to this app; nothing was stopped or removed."
                    .to_string(),
            );
        }

        let stopped = self.runner.run(LAUNCHCTL_PATH, &["bootout", &target]);
        if !stopped.succeeded() {
            return Err(format!(
                "launchctl could not unregister the app-owned Cerbos job (exit {}).",
                stopped.exit_code.unwrap_or(-1)
            ));
        }

        let plist_path = self.plist_path();
        let receipt_path = self.receipt_path();

        if !self.is_owned_regular_file(&plist_path)
            || !self.is_owned_regular_file(&receipt_path)
            || fs::read(&plist_path).ok().as_deref() != Some(expected_bytes.as_slice())
            || fs::read(&receipt_path).ok().as_deref() != Some(expected_bytes.as_slice())
        {
            return Err(
                "Cerbos was unregistered, but its files changed and were not removed.".to_string(),
            );
        }

        fs::remove_file(&plist_path)
            .map_err(|_| "Cerbos was unregistered, but the LaunchAgent plist could not be removed.".to_string())?;
        fs::remove_file(&receipt_path)
            .map_err(|_| "Cerbos was unregistered, but the ownership receipt could not be removed.".to_string())?;

        Ok("Cerbos login service stopped and unregistered.".to_string())
    }

    fn owned_plist_bytes(&self) -> Result<Vec<u8>, String> {
        let plist_path = self.plist_path();
        let receipt_path = self.receipt_path();

        if !self.is_owned_regular_file(&plist_path) || !self.is_owned_regular_file(&receipt_path) {
            return Err(
                "No verifiable app-owned Cerbos launch agent was found; nothing was changed."
                    .to_string(),
            );
        }

        let plist_bytes = fs::read(&plist_path).map_err(|_| {
            "No verifiable app-owned Cerbos launch agent was found; nothing was changed."
                .to_string()
        })?;
        let receipt_bytes = fs::read(&receipt_path).map_err(|_| {
            "No verifiable app-owned Cerbos launch agent was found; nothing was changed."
                .to_string()
        })?;

        if plist_bytes != receipt_bytes {
            return Err(
                "No verifiable app-owned Cerbos launch agent was found; nothing was changed."
                    .to_string(),
            );
        }

        let parsed: Value = plist::from_bytes(&plist_bytes).map_err(|_| {
            "No verifiable app-owned Cerbos launch agent was found; nothing was changed."
                .to_string()
        })?;

        let dict = parsed.as_dictionary().ok_or_else(|| {
            "No verifiable app-owned Cerbos launch agent was found; nothing was changed."
                .to_string()
        })?;

        let label = dict.get("Label").and_then(Value::as_string);
        if label != Some(MACOS_CERBOS_LABEL) {
            return Err(
                "No verifiable app-owned Cerbos launch agent was found; nothing was changed."
                    .to_string(),
            );
        }

        let token = dict
            .get("EnvironmentVariables")
            .and_then(Value::as_dictionary)
            .and_then(|env| env.get(MACOS_CERBOS_TOKEN_ENV))
            .and_then(Value::as_string)
            .ok_or_else(|| {
                "No verifiable app-owned Cerbos launch agent was found; nothing was changed."
                    .to_string()
            })?;

        if Uuid::parse_str(token).is_err() {
            return Err(
                "No verifiable app-owned Cerbos launch agent was found; nothing was changed."
                    .to_string(),
            );
        }

        Ok(plist_bytes)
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
            if meta.uid() != self.uid {
                return false;
            }
        }
        true
    }

    fn matches_loaded_path(&self, output: &str) -> bool {
        let expected = format!("path = {}", self.plist_path().display());
        output.lines().any(|line| line.trim() == expected)
    }

    fn parse_launchd_running(output: &str) -> Option<bool> {
        for line in output.lines() {
            let trimmed = line.trim();
            if trimmed == "state = running" {
                return Some(true);
            }
            if trimmed.starts_with("state = ") {
                return Some(false);
            }
        }
        None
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

fn build_plist_xml(
    binary_path: &str,
    canonical_policy_path: &str,
    token: &str,
) -> Result<Vec<u8>, String> {
    let mut env = Dictionary::new();
    env.insert(
        MACOS_CERBOS_TOKEN_ENV.to_string(),
        Value::String(token.to_string()),
    );

    let args = vec![
        Value::String(binary_path.to_string()),
        Value::String("server".to_string()),
        Value::String(format!(
            "--set=storage.disk.directory={canonical_policy_path}"
        )),
    ];

    let mut root = Dictionary::new();
    root.insert(
        "Label".to_string(),
        Value::String(MACOS_CERBOS_LABEL.to_string()),
    );
    root.insert("ProgramArguments".to_string(), Value::Array(args));
    root.insert("RunAtLoad".to_string(), Value::Boolean(true));
    root.insert("EnvironmentVariables".to_string(), Value::Dictionary(env));

    let mut buf = Vec::new();
    Value::Dictionary(root)
        .to_writer_xml(&mut buf)
        .map_err(|_| "Could not serialize Cerbos LaunchAgent plist.".to_string())?;
    Ok(buf)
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
        .map_err(|_| "Could not create application support state directory.".to_string())?;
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

pub struct MacOsBackend {
    runner: Arc<dyn CommandRunner>,
    cerbos: MacOsCerbosAdapter,
}

impl MacOsBackend {
    pub fn new() -> Self {
        let runner: Arc<dyn CommandRunner> = Arc::new(SystemCommandRunner);
        let cerbos = MacOsCerbosAdapter::system(Arc::clone(&runner));
        Self { runner, cerbos }
    }

    pub fn with_runner(runner: Arc<dyn CommandRunner>) -> Self {
        let cerbos = MacOsCerbosAdapter::system(Arc::clone(&runner));
        Self { runner, cerbos }
    }

    pub fn with_runner_and_cerbos(
        runner: Arc<dyn CommandRunner>,
        cerbos: MacOsCerbosAdapter,
    ) -> Self {
        Self { runner, cerbos }
    }

    pub fn cerbos_adapter(&self) -> &MacOsCerbosAdapter {
        &self.cerbos
    }
}

impl Default for MacOsBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformBackend for MacOsBackend {
    fn os(&self) -> OsPlatform {
        OsPlatform::Macos
    }

    fn refresh(&self) -> PlatformRefresh {
        let Some(brew_path) = locate_brew(self.runner.as_ref(), MACOS_BREW_FALLBACK_PATHS) else {
            return PlatformRefresh {
                manager_path: None,
                prefix: None,
                services: Vec::new(),
                cerbos_status: None,
                message: "Homebrew was not found.".to_string(),
                error: Some(
                    "Homebrew was not found. Install Homebrew or open https://brew.sh/ to set it up."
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
        let out = self.runner.run(
            OSASCRIPT_PATH,
            &[
                "-e",
                "tell application \"Terminal\" to activate",
                "-e",
                HOMEBREW_INSTALL_APPLESCRIPT_CMD,
            ],
        );

        if out.succeeded() {
            Ok("Requested the official Homebrew installer in Terminal. Follow its interactive prompts there; the app does not receive your password. Installation has not been verified. Refresh after it finishes.".to_string())
        } else {
            Err("Could not launch the installer in Terminal. Check macOS System Settings > Privacy & Security > Automation permissions for Terminal, or follow the official instructions at https://brew.sh/.".to_string())
        }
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
                "{} The cask was not installed; check Homebrew's tap configuration for partial changes.",
                tap_out.failure_message("Homebrew could not configure cerbos/tap")
            ));
        }

        let cask_out = self
            .runner
            .run(manager_path, &["install", "--cask", "cerbos/tap/cerbos"]);
        if !cask_out.succeeded() {
            return Err(format!(
                "{} The cerbos/tap tap remains configured.",
                cask_out.failure_message("Homebrew could not install cerbos/tap/cerbos")
            ));
        }

        Ok("Homebrew configured the cerbos/tap tap and installed the official cerbos/tap/cerbos cask. The tap remains configured.".to_string())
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

    fn create_fake_cerbos_prefix(root: &Path) -> PathBuf {
        let prefix = root.join("homebrew");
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

    fn test_uid_for_dir(dir: &Path) -> u32 {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            fs::metadata(dir).unwrap().uid()
        }
        #[cfg(not(unix))]
        {
            501
        }
    }

    #[test]
    fn consent_required_for_cerbos_install_and_start() {
        let tmp = TempDir::new().unwrap();
        let prefix = create_fake_cerbos_prefix(tmp.path());
        let policy_dir = tmp.path().join("policies");
        fs::create_dir_all(&policy_dir).unwrap();
        let uid = test_uid_for_dir(tmp.path());

        let runner = Arc::new(MockRunner::new(|_, _| ok_output("")));
        let adapter = MacOsCerbosAdapter::new(
            tmp.path().to_path_buf(),
            uid,
            runner.clone() as Arc<dyn CommandRunner>,
        );
        let backend = MacOsBackend::with_runner_and_cerbos(
            runner.clone() as Arc<dyn CommandRunner>,
            adapter,
        );

        let install_err = backend
            .install_cerbos("/opt/homebrew/bin/brew", false)
            .unwrap_err();
        assert!(install_err.contains("confirmation"));

        let start_err = backend
            .start_cerbos(
                prefix.to_str().unwrap(),
                policy_dir.to_str().unwrap(),
                false,
            )
            .unwrap_err();
        assert!(start_err.contains("confirmation"));
        assert!(runner.recorded_calls().is_empty());
    }

    #[test]
    fn launchd_plist_generation_bootstrap_status_and_bootout_removal() {
        let tmp = TempDir::new().unwrap();
        let prefix = create_fake_cerbos_prefix(tmp.path());
        let policy_dir = tmp.path().join("policies with spaces");
        fs::create_dir_all(&policy_dir).unwrap();
        let uid = test_uid_for_dir(tmp.path());

        let expected_plist_path = tmp
            .path()
            .join("Library/LaunchAgents/dev.localdevservices.cerbos.plist");
        let print_plist_path = expected_plist_path.clone();

        let runner = Arc::new(MockRunner::new(move |exe, args| {
            assert_eq!(exe, "/bin/launchctl");
            match args.first().copied() {
                Some("bootstrap") => ok_output(""),
                Some("print") => ok_output(&format!(
                    "gui/{uid}/dev.localdevservices.cerbos = {{\n\tstate = running\n\tpath = {}\n}}\n",
                    print_plist_path.display()
                )),
                Some("bootout") => ok_output(""),
                _ => fail_output(1),
            }
        }));

        let adapter = MacOsCerbosAdapter::new(
            tmp.path().to_path_buf(),
            uid,
            runner.clone() as Arc<dyn CommandRunner>,
        );

        let initial_status = adapter.status(prefix.to_str().unwrap());
        assert!(initial_status.installed);
        assert_eq!(initial_status.registered, Some(false));
        assert!(!initial_status.login_enabled);

        adapter
            .start(
                prefix.to_str().unwrap(),
                policy_dir.to_str().unwrap(),
                true,
            )
            .expect("start should succeed");

        assert!(expected_plist_path.exists());
        assert!(adapter.receipt_path().exists());

        let plist_bytes = fs::read(&expected_plist_path).unwrap();
        let receipt_bytes = fs::read(adapter.receipt_path()).unwrap();
        assert_eq!(plist_bytes, receipt_bytes);

        let parsed: Value = plist::from_bytes(&plist_bytes).unwrap();
        let dict = parsed.as_dictionary().unwrap();
        assert_eq!(
            dict.get("Label").and_then(Value::as_string),
            Some("dev.localdevservices.cerbos")
        );
        assert_eq!(dict.get("RunAtLoad").and_then(Value::as_boolean), Some(true));

        let prog_args: Vec<&str> = dict
            .get("ProgramArguments")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .filter_map(Value::as_string)
            .collect();
        let canonical_bin = fs::canonicalize(prefix.join("bin/cerbos")).unwrap();
        let canonical_policy = fs::canonicalize(&policy_dir).unwrap();
        assert_eq!(
            prog_args,
            vec![
                canonical_bin.to_str().unwrap(),
                "server",
                &format!(
                    "--set=storage.disk.directory={}",
                    canonical_policy.display()
                )
            ]
        );

        let token = dict
            .get("EnvironmentVariables")
            .and_then(Value::as_dictionary)
            .and_then(|d| d.get("LOCAL_DEV_SERVICES_CERBOS_TOKEN"))
            .and_then(Value::as_string)
            .unwrap();
        assert!(Uuid::parse_str(token).is_ok());

        let active_status = adapter.status(prefix.to_str().unwrap());
        assert_eq!(active_status.registered, Some(true));
        assert_eq!(active_status.running, Some(true));
        assert!(active_status.login_enabled);

        adapter.stop().expect("stop should succeed");
        assert!(!expected_plist_path.exists());
        assert!(!adapter.receipt_path().exists());

        let calls = runner.recorded_calls();
        assert_eq!(
            calls[0].1,
            vec![
                "bootstrap".to_string(),
                format!("gui/{uid}"),
                expected_plist_path.to_str().unwrap().to_string()
            ]
        );
        assert_eq!(
            calls.last().unwrap().1,
            vec![
                "bootout".to_string(),
                format!("gui/{uid}/dev.localdevservices.cerbos")
            ]
        );
    }

    #[test]
    fn foreign_plist_is_never_overwritten_or_stopped() {
        let tmp = TempDir::new().unwrap();
        let prefix = create_fake_cerbos_prefix(tmp.path());
        let policy_dir = tmp.path().join("policies");
        fs::create_dir_all(&policy_dir).unwrap();
        let uid = test_uid_for_dir(tmp.path());

        let agents_dir = tmp.path().join("Library/LaunchAgents");
        fs::create_dir_all(&agents_dir).unwrap();
        let plist_path = agents_dir.join("dev.localdevservices.cerbos.plist");
        let foreign_bytes = b"<plist>foreign-agent</plist>";
        fs::write(&plist_path, foreign_bytes).unwrap();

        let runner = Arc::new(MockRunner::new(|_, _| ok_output("")));
        let adapter = MacOsCerbosAdapter::new(
            tmp.path().to_path_buf(),
            uid,
            runner.clone() as Arc<dyn CommandRunner>,
        );

        assert!(adapter
            .start(prefix.to_str().unwrap(), policy_dir.to_str().unwrap(), true)
            .is_err());
        assert!(adapter.stop().is_err());

        let status = adapter.status(prefix.to_str().unwrap());
        assert_eq!(status.registered, None);
        assert!(!status.login_enabled);

        assert_eq!(fs::read(&plist_path).unwrap(), foreign_bytes);
        assert!(runner.recorded_calls().is_empty());
    }

    #[test]
    fn foreign_loaded_job_in_launchctl_print_is_not_stopped() {
        let tmp = TempDir::new().unwrap();
        let prefix = create_fake_cerbos_prefix(tmp.path());
        let policy_dir = tmp.path().join("policies");
        fs::create_dir_all(&policy_dir).unwrap();
        let uid = test_uid_for_dir(tmp.path());

        let runner = Arc::new(MockRunner::new(|_, args| match args.first().copied() {
            Some("bootstrap") => ok_output(""),
            Some("print") => ok_output("{\n\tpath = /Library/LaunchAgents/foreign.cerbos.plist\n}\n"),
            Some("bootout") => ok_output(""),
            _ => fail_output(1),
        }));

        let adapter = MacOsCerbosAdapter::new(
            tmp.path().to_path_buf(),
            uid,
            runner.clone() as Arc<dyn CommandRunner>,
        );

        adapter
            .start(prefix.to_str().unwrap(), policy_dir.to_str().unwrap(), true)
            .unwrap();

        assert_eq!(adapter.status(prefix.to_str().unwrap()).registered, None);
        assert!(adapter.stop().is_err());

        let calls = runner.recorded_calls();
        assert!(!calls.iter().any(|(_, args)| args.first().map(String::as_str) == Some("bootout")));
        assert!(adapter.plist_path().exists());
        assert!(adapter.receipt_path().exists());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_outside_prefix_rejected() {
        let tmp = TempDir::new().unwrap();
        let prefix = tmp.path().join("homebrew");
        let bin_dir = prefix.join("bin");
        fs::create_dir_all(&bin_dir).unwrap();

        let outside = tmp.path().join("outside-cerbos");
        fs::write(&outside, b"#!/bin/sh\n").unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&outside, fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::os::unix::fs::symlink(&outside, bin_dir.join("cerbos")).unwrap();

        let policy_dir = tmp.path().join("policies");
        fs::create_dir_all(&policy_dir).unwrap();
        let uid = test_uid_for_dir(tmp.path());

        let runner = Arc::new(MockRunner::new(|_, _| ok_output("")));
        let adapter = MacOsCerbosAdapter::new(
            tmp.path().to_path_buf(),
            uid,
            runner.clone() as Arc<dyn CommandRunner>,
        );

        assert!(!adapter.status(prefix.to_str().unwrap()).installed);
        assert!(adapter
            .start(prefix.to_str().unwrap(), policy_dir.to_str().unwrap(), true)
            .is_err());
        assert!(runner.recorded_calls().is_empty());
    }

    #[test]
    fn failed_bootstrap_rolls_back_newly_created_plist_and_receipt() {
        let tmp = TempDir::new().unwrap();
        let prefix = create_fake_cerbos_prefix(tmp.path());
        let policy_dir = tmp.path().join("policies");
        fs::create_dir_all(&policy_dir).unwrap();
        let uid = test_uid_for_dir(tmp.path());

        let runner = Arc::new(MockRunner::new(|_, args| match args.first().copied() {
            Some("bootstrap") => fail_output(5),
            _ => ok_output(""),
        }));

        let adapter = MacOsCerbosAdapter::new(
            tmp.path().to_path_buf(),
            uid,
            runner.clone() as Arc<dyn CommandRunner>,
        );

        let err = adapter
            .start(prefix.to_str().unwrap(), policy_dir.to_str().unwrap(), true)
            .unwrap_err();
        assert!(err.contains("exit 5"));
        assert!(!adapter.plist_path().exists());
        assert!(!adapter.receipt_path().exists());

        let calls = runner.recorded_calls();
        assert!(!calls.iter().any(|(_, args)| args.first().map(String::as_str) == Some("bootout")));
    }

    #[test]
    fn osascript_homebrew_installer_invocation_and_cerbos_cask_install() {
        let runner = Arc::new(MockRunner::new(|exe, args| {
            if exe == "/usr/bin/osascript" {
                return ok_output("");
            }
            if exe == "/opt/homebrew/bin/brew" && args == ["tap", "cerbos/tap"] {
                return ok_output("");
            }
            if exe == "/opt/homebrew/bin/brew" && args == ["install", "--cask", "cerbos/tap/cerbos"]
            {
                return fail_output(1);
            }
            fail_output(1)
        }));

        let backend = MacOsBackend::with_runner(runner.clone() as Arc<dyn CommandRunner>);
        let msg = backend.install_package_manager().unwrap();
        assert!(msg.contains("Terminal"));

        let calls = runner.recorded_calls();
        assert_eq!(calls[0].0, "/usr/bin/osascript");
        assert_eq!(
            calls[0].1,
            vec![
                "-e".to_string(),
                "tell application \"Terminal\" to activate".to_string(),
                "-e".to_string(),
                HOMEBREW_INSTALL_APPLESCRIPT_CMD.to_string(),
            ]
        );

        // Partial failure: tap succeeds, cask fails
        let partial_err = backend
            .install_cerbos("/opt/homebrew/bin/brew", true)
            .unwrap_err();
        assert!(partial_err.contains("The cerbos/tap tap remains configured."));
    }
}
