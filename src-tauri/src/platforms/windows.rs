//! Windows backend implementation (Scoop + user-space process supervisor + Scheduled Tasks login adapter).
//!
//! Operates strictly in non-admin current-user scope:
//! - Discovers Scoop (`scoop.cmd` / `scoop`) under `$SCOOP`, `<home>/scoop`, or `PATH`.
//! - Supervises known local dev services installed under `<prefix>/apps/<app>/current` as
//!   detached user-space background processes, writing PID metadata to `<state_dir>/pids/<service>.json`
//!   and redirecting stdout/stderr to `<state_dir>/logs/<service>.out.log` and `.err.log`.
//! - Manages login-start tasks in current-user Task Scheduler via `schtasks.exe` under `\LocalDevServices\<service>`.
//! - Supervises Cerbos via `WindowsCerbosAdapter` with an exclusive ownership receipt
//!   (`<state_dir>/cerbos-scheduled-task.receipt`) and strict `Task To Run` verification so foreign
//!   Scheduled Tasks are never overwritten, stopped, or deleted.

use std::collections::HashSet;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::backend::{CommandRunner, PlatformBackend, PlatformRefresh, SystemCommandRunner};
use crate::core::validation::{is_cerbos_name, safe_name, safe_query};
use crate::models::{CatalogItem, CerbosStatus, ManagedService, OsPlatform, ServiceAction};

const TASK_FOLDER_PREFIX: &str = "\\LocalDevServices\\";
const CERBOS_TASK_NAME: &str = "\\LocalDevServices\\Cerbos";
const CERBOS_RECEIPT_FILENAME: &str = "cerbos-scheduled-task.receipt";
const CERBOS_REPO_URL: &str = "https://github.com/cerbos/scoop-cerbos.git";
const SCOOP_SEARCH_NOTE: &str = "This package may not provide a background service.";

/// Abstraction over OS process spawning, liveness checks, and termination so that
/// user-space process supervision can be deterministically unit-tested across all host OSes.
pub trait ProcessOps: Send + Sync {
    /// Spawn a detached background process with stdout and stderr redirected to `stdout_log` and `stderr_log`.
    /// Returns the spawned child PID.
    fn spawn_background(
        &self,
        executable: &Path,
        args: &[String],
        working_dir: &Path,
        stdout_log: &Path,
        stderr_log: &Path,
    ) -> Result<u32, String>;

    /// Check whether a process with `pid` is currently alive in user space.
    fn is_pid_alive(&self, pid: u32) -> bool;

    /// Terminate the process tree rooted at `pid`.
    fn stop_pid(&self, pid: u32) -> Result<(), String>;
}

/// Production `ProcessOps` implementation using `std::process::Command`, `tasklist.exe`, and `taskkill.exe` on Windows
/// (with portable Unix fallbacks when compiled/tested on non-Windows hosts).
#[derive(Debug, Default, Clone)]
pub struct SystemProcessOps;

impl ProcessOps for SystemProcessOps {
    fn spawn_background(
        &self,
        executable: &Path,
        args: &[String],
        working_dir: &Path,
        stdout_log: &Path,
        stderr_log: &Path,
    ) -> Result<u32, String> {
        if let Some(parent) = stdout_log.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create log directory {}: {e}", parent.display()))?;
        }
        if let Some(parent) = stderr_log.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create log directory {}: {e}", parent.display()))?;
        }

        let out_file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(stdout_log)
            .map_err(|e| format!("Failed to open stdout log {}: {e}", stdout_log.display()))?;
        let err_file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(stderr_log)
            .map_err(|e| format!("Failed to open stderr log {}: {e}", stderr_log.display()))?;

        let is_bat = executable
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("bat") || ext.eq_ignore_ascii_case("cmd"))
            .unwrap_or(false);

        let mut cmd = if is_bat {
            let mut c = Command::new("cmd.exe");
            c.arg("/C").arg(executable);
            c.args(args);
            c
        } else {
            let mut c = Command::new(executable);
            c.args(args);
            c
        };

        cmd.current_dir(working_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::from(out_file))
            .stderr(Stdio::from(err_file));

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
        }

        let child = cmd.spawn().map_err(|e| {
            format!(
                "Failed to spawn background service {}: {e}",
                executable.display()
            )
        })?;
        Ok(child.id())
    }

    fn is_pid_alive(&self, pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let filter = format!("PID eq {pid}");
            let output = Command::new("tasklist.exe")
                .args(["/FI", &filter, "/NH", "/FO", "CSV"])
                .stdin(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            match output {
                Ok(out) if out.status.success() => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let needle = format!("\"{pid}\"");
                    stdout.contains(&needle)
                }
                _ => false,
            }
        }
        #[cfg(not(windows))]
        {
            Command::new("kill")
                .args(["-0", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        }
    }

    fn stop_pid(&self, pid: u32) -> Result<(), String> {
        if pid == 0 {
            return Ok(());
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let pid_str = pid.to_string();
            let output = Command::new("taskkill.exe")
                .args(["/PID", &pid_str, "/T", "/F"])
                .stdin(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|e| format!("Failed to invoke taskkill.exe for PID {pid}: {e}"))?;
            if output.status.success() || !self.is_pid_alive(pid) {
                Ok(())
            } else {
                Err(format!(
                    "Failed to terminate process {pid} via taskkill.exe (exit code {:?}).",
                    output.status.code()
                ))
            }
        }
        #[cfg(not(windows))]
        {
            let status = Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|e| format!("Failed to signal process {pid}: {e}"))?;
            if status.success() || !self.is_pid_alive(pid) {
                Ok(())
            } else {
                Err(format!("Failed to stop process {pid}."))
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PidRecord {
    pid: u32,
    service: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CerbosTaskReceipt {
    pub task_name: String,
    pub token: String,
    pub binary: String,
    pub policy_dir: String,
    pub task_command: String,
}

#[derive(Debug, Clone)]
struct ResolvedServiceCommand {
    service_name: String,
    display_name: String,
    executable: PathBuf,
    args: Vec<String>,
    working_dir: PathBuf,
}

impl ResolvedServiceCommand {
    /// Format the `/TR` command string used by `schtasks.exe` for login-start registration.
    fn scheduled_task_command(&self) -> String {
        let is_bat = self
            .executable
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("bat") || ext.eq_ignore_ascii_case("cmd"))
            .unwrap_or(false);

        let mut parts = Vec::new();
        if is_bat {
            parts.push("cmd.exe".to_string());
            parts.push("/C".to_string());
        }
        parts.push(quote_windows_arg(&self.executable.to_string_lossy()));
        for arg in &self.args {
            parts.push(quote_windows_arg(arg));
        }
        parts.join(" ")
    }
}

/// Known user-space Scoop service descriptors.
const KNOWN_SCOOP_SERVICES: &[(&str, &str)] = &[
    ("postgresql", "PostgreSQL"),
    ("mysql", "MySQL"),
    ("mariadb", "MariaDB"),
    ("redis", "Redis"),
    ("kafka", "Kafka"),
    ("minio", "MinIO"),
];

pub struct WindowsBackend {
    runner: Arc<dyn CommandRunner>,
    process_ops: Arc<dyn ProcessOps>,
    state_dir: PathBuf,
    scoop_env_override: Option<PathBuf>,
    home_dir_override: Option<PathBuf>,
}

impl WindowsBackend {
    pub fn new() -> Self {
        let state_dir = default_state_dir();
        Self {
            runner: Arc::new(SystemCommandRunner),
            process_ops: Arc::new(SystemProcessOps),
            state_dir,
            scoop_env_override: None,
            home_dir_override: None,
        }
    }

    pub fn with_deps(
        runner: Arc<dyn CommandRunner>,
        process_ops: Arc<dyn ProcessOps>,
        state_dir: PathBuf,
        scoop_prefix_override: Option<PathBuf>,
    ) -> Self {
        Self {
            runner,
            process_ops,
            state_dir,
            scoop_env_override: scoop_prefix_override,
            home_dir_override: None,
        }
    }

    pub fn with_home_override(mut self, home_dir: PathBuf) -> Self {
        self.home_dir_override = Some(home_dir);
        self
    }

    fn logs_dir(&self) -> PathBuf {
        self.state_dir.join("logs")
    }

    fn pids_dir(&self) -> PathBuf {
        self.state_dir.join("pids")
    }

    fn service_out_log(&self, service: &str) -> PathBuf {
        self.logs_dir().join(format!("{service}.out.log"))
    }

    fn service_err_log(&self, service: &str) -> PathBuf {
        self.logs_dir().join(format!("{service}.err.log"))
    }

    fn service_pid_path(&self, service: &str) -> PathBuf {
        self.pids_dir().join(format!("{service}.json"))
    }

    fn cerbos_adapter(&self) -> WindowsCerbosAdapter {
        WindowsCerbosAdapter::new(Arc::clone(&self.runner), self.state_dir.clone())
    }

    /// Discover Scoop executable path and root prefix directory.
    ///
    /// Search order:
    /// 1. Injected override or `SCOOP` environment variable (`<SCOOP>/shims/scoop.cmd` or `scoop`)
    /// 2. `<home>/scoop/shims/scoop.cmd` (or `scoop`)
    /// 3. `PATH` lookup for `scoop.cmd` or `scoop`
    pub fn locate_scoop(&self) -> Option<(String, PathBuf)> {
        let mut candidate_prefixes: Vec<PathBuf> = Vec::new();

        if let Some(ref override_prefix) = self.scoop_env_override {
            candidate_prefixes.push(override_prefix.clone());
        } else if let Ok(scoop_env) = env::var("SCOOP") {
            let trimmed = scoop_env.trim();
            if !trimmed.is_empty() {
                candidate_prefixes.push(PathBuf::from(trimmed));
            }
        }

        let home = self.home_dir_override.clone().or_else(dirs::home_dir);
        if let Some(home_dir) = home {
            let default_scoop = home_dir.join("scoop");
            if !candidate_prefixes.contains(&default_scoop) {
                candidate_prefixes.push(default_scoop);
            }
        }

        for prefix in candidate_prefixes {
            if let Some(shim) = find_scoop_shim_in_prefix(&prefix) {
                if prefix.join("apps").is_dir() || self.verify_scoop_executable(&shim) {
                    return Some((shim.to_string_lossy().into_owned(), prefix));
                }
            }
        }

        // Fall back to PATH search if no explicit override was forced.
        if self.scoop_env_override.is_none() {
            if let Some((exe, prefix)) = self.find_scoop_on_path() {
                return Some((exe, prefix));
            }
        }

        None
    }

    fn verify_scoop_executable(&self, executable: &Path) -> bool {
        let exe_str = executable.to_string_lossy();
        let out = self.runner.run(&exe_str, &["--version"]);
        out.succeeded()
    }

    fn find_scoop_on_path(&self) -> Option<(String, PathBuf)> {
        let path_var = env::var_os("PATH")?;
        for dir in env::split_paths(&path_var) {
            for candidate_name in ["scoop.cmd", "scoop.ps1", "scoop"] {
                let candidate = dir.join(candidate_name);
                if candidate.is_file() {
                    // Standard layout: `<prefix>/shims/scoop.cmd`
                    let inferred_prefix = dir
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| dir.clone());
                    if inferred_prefix.join("apps").is_dir()
                        || self.verify_scoop_executable(&candidate)
                    {
                        return Some((candidate.to_string_lossy().into_owned(), inferred_prefix));
                    }
                }
            }
        }
        None
    }

    fn current_username(&self) -> Option<String> {
        env::var("USERNAME")
            .ok()
            .or_else(|| env::var("USER").ok())
            .filter(|s| !s.trim().is_empty())
    }

    /// Resolve prefix from `manager_path` (e.g. `<prefix>/shims/scoop.cmd` -> `<prefix>`)
    /// or fall back to `locate_scoop()`.
    fn resolve_prefix_from_manager(&self, manager_path: &str) -> Option<PathBuf> {
        let mgr = Path::new(manager_path);
        if let Some(shims_dir) = mgr.parent() {
            if shims_dir
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case("shims"))
                .unwrap_or(false)
            {
                if let Some(prefix) = shims_dir.parent() {
                    return Some(prefix.to_path_buf());
                }
            }
        }
        self.locate_scoop().map(|(_, prefix)| prefix)
    }

    /// Discover installed known services inside `<prefix>/apps/<service>/current`.
    fn discover_services(&self, prefix: &Path) -> Vec<ManagedService> {
        let mut services = Vec::new();
        let current_user = self.current_username();

        for &(service_id, display_name) in KNOWN_SCOOP_SERVICES {
            if self.resolve_service_command(prefix, service_id, display_name).is_none() {
                continue;
            }

            let pid = self.read_live_pid(service_id);
            let running = pid.is_some();
            let registered = self.is_service_task_registered(service_id);

            let status = match (running, registered) {
                (true, _) => "started".to_string(),
                (false, true) => "registered".to_string(),
                (false, false) => "stopped".to_string(),
            };

            let out_log = self.service_out_log(service_id);
            let err_log = self.service_err_log(service_id);

            services.push(ManagedService {
                id: service_id.to_string(),
                name: service_id.to_string(),
                status,
                running: Some(running),
                registered: Some(registered),
                pid,
                user: if running { current_user.clone() } else { None },
                log_path: Some(out_log.to_string_lossy().into_owned()),
                error_log_path: Some(err_log.to_string_lossy().into_owned()),
            });
        }

        services
    }

    /// Resolve a known Scoop service binary & arguments under `<prefix>/apps/<app>/current`,
    /// verifying that the binary resolves safely inside `<prefix>`.
    fn resolve_service_command(
        &self,
        prefix: &Path,
        service_id: &str,
        display_name: &str,
    ) -> Option<ResolvedServiceCommand> {
        let app_current = prefix.join("apps").join(service_id).join("current");
        if !app_current.is_dir() {
            return None;
        }

        let (rel_exe, args): (&str, Vec<String>) = match service_id {
            "postgresql" => {
                let data_dir = prefix.join("persist").join("postgresql").join("data");
                (
                    "bin/postgres.exe",
                    vec!["-D".to_string(), data_dir.to_string_lossy().into_owned()],
                )
            }
            "mysql" => ("bin/mysqld.exe", Vec::new()),
            "mariadb" => ("bin/mariadbd.exe", Vec::new()),
            "redis" => {
                let conf = prefix
                    .join("persist")
                    .join("redis")
                    .join("redis.windows.conf");
                let alt_conf = app_current.join("redis.windows.conf");
                let args = if conf.is_file() {
                    vec![conf.to_string_lossy().into_owned()]
                } else if alt_conf.is_file() {
                    vec![alt_conf.to_string_lossy().into_owned()]
                } else {
                    Vec::new()
                };
                ("redis-server.exe", args)
            }
            "kafka" => {
                let persist_props = prefix
                    .join("persist")
                    .join("kafka")
                    .join("config")
                    .join("server.properties");
                let app_props = app_current.join("config").join("server.properties");
                let props = if persist_props.is_file() {
                    persist_props
                } else {
                    app_props
                };
                (
                    "bin/windows/kafka-server-start.bat",
                    vec![props.to_string_lossy().into_owned()],
                )
            }
            "minio" => {
                let data_dir = prefix.join("persist").join("minio").join("data");
                (
                    "minio.exe",
                    vec![
                        "server".to_string(),
                        data_dir.to_string_lossy().into_owned(),
                    ],
                )
            }
            _ => return None,
        };

        let exe_path = join_relative_path(&app_current, rel_exe);
        if !exe_path.is_file() {
            return None;
        }

        // Verify canonical path stays within canonical Scoop prefix so symlinks cannot escape prefix.
        let canonical_prefix = fs::canonicalize(prefix).ok()?;
        let canonical_exe = fs::canonicalize(&exe_path).ok()?;
        if !canonical_exe.starts_with(&canonical_prefix) {
            return None;
        }

        let canonical_workdir = fs::canonicalize(&app_current).unwrap_or(app_current);

        Some(ResolvedServiceCommand {
            service_name: service_id.to_string(),
            display_name: display_name.to_string(),
            executable: canonical_exe,
            args,
            working_dir: canonical_workdir,
        })
    }

    fn read_pid_record(&self, service: &str) -> Option<PidRecord> {
        let path = self.service_pid_path(service);
        let raw = fs::read_to_string(path).ok()?;
        let record: PidRecord = serde_json::from_str(&raw).ok()?;
        if record.service != service || record.pid == 0 {
            return None;
        }
        Some(record)
    }

    fn read_live_pid(&self, service: &str) -> Option<u32> {
        let record = self.read_pid_record(service)?;
        if self.process_ops.is_pid_alive(record.pid) {
            Some(record.pid)
        } else {
            let _ = fs::remove_file(self.service_pid_path(service));
            None
        }
    }

    fn write_pid_record(&self, service: &str, pid: u32) -> Result<(), String> {
        let dir = self.pids_dir();
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create PID state directory {}: {e}", dir.display()))?;
        let record = PidRecord {
            pid,
            service: service.to_string(),
        };
        let payload = serde_json::to_string_pretty(&record)
            .map_err(|e| format!("Failed to serialize PID file: {e}"))?;
        fs::write(self.service_pid_path(service), payload)
            .map_err(|e| format!("Failed to write PID file for {service}: {e}"))
    }

    fn remove_pid_record(&self, service: &str) {
        let _ = fs::remove_file(self.service_pid_path(service));
    }

    fn ensure_service_runtime_dirs(&self, prefix: &Path, service_id: &str) -> Result<(), String> {
        match service_id {
            "minio" => {
                let data_dir = prefix.join("persist").join("minio").join("data");
                fs::create_dir_all(&data_dir).map_err(|e| {
                    format!(
                        "Failed to prepare MinIO data directory {}: {e}",
                        data_dir.display()
                    )
                })?;
            }
            "postgresql" => {
                let data_dir = prefix.join("persist").join("postgresql").join("data");
                if let Some(parent) = data_dir.parent() {
                    let _ = fs::create_dir_all(parent);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn start_service_process(
        &self,
        prefix: &Path,
        cmd: &ResolvedServiceCommand,
    ) -> Result<u32, String> {
        if let Some(existing_pid) = self.read_live_pid(&cmd.service_name) {
            return Ok(existing_pid);
        }

        self.ensure_service_runtime_dirs(prefix, &cmd.service_name)?;

        let out_log = self.service_out_log(&cmd.service_name);
        let err_log = self.service_err_log(&cmd.service_name);

        let pid = self.process_ops.spawn_background(
            &cmd.executable,
            &cmd.args,
            &cmd.working_dir,
            &out_log,
            &err_log,
        )?;

        self.write_pid_record(&cmd.service_name, pid)?;
        Ok(pid)
    }

    fn stop_service_process(&self, service_id: &str) -> Result<bool, String> {
        if let Some(record) = self.read_pid_record(service_id) {
            if self.process_ops.is_pid_alive(record.pid) {
                self.process_ops.stop_pid(record.pid)?;
            }
            self.remove_pid_record(service_id);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn service_task_name(service_id: &str) -> String {
        format!("{TASK_FOLDER_PREFIX}{service_id}")
    }

    fn is_service_task_registered(&self, service_id: &str) -> bool {
        if !safe_name(service_id) {
            return false;
        }
        let task_name = Self::service_task_name(service_id);
        let out = self
            .runner
            .run("schtasks.exe", &["/Query", "/TN", &task_name, "/FO", "LIST"]);
        out.succeeded()
    }

    fn register_service_login_task(&self, cmd: &ResolvedServiceCommand) -> Result<(), String> {
        let task_name = Self::service_task_name(&cmd.service_name);
        let tr = cmd.scheduled_task_command();
        let out = self.runner.run(
            "schtasks.exe",
            &[
                "/Create",
                "/F",
                "/SC",
                "ONLOGON",
                "/TN",
                &task_name,
                "/TR",
                &tr,
            ],
        );
        if out.succeeded() {
            Ok(())
        } else {
            Err(out.failure_message(&format!(
                "Failed to register Scheduled Task {task_name} for {}",
                cmd.display_name
            )))
        }
    }

    fn unregister_service_login_task(&self, service_id: &str) -> Result<(), String> {
        if !self.is_service_task_registered(service_id) {
            return Ok(());
        }
        let task_name = Self::service_task_name(service_id);
        let out = self
            .runner
            .run("schtasks.exe", &["/Delete", "/F", "/TN", &task_name]);
        if out.succeeded() {
            Ok(())
        } else {
            Err(out.failure_message(&format!(
                "Failed to remove Scheduled Task {task_name} for {service_id}"
            )))
        }
    }
}

impl Default for WindowsBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformBackend for WindowsBackend {
    fn os(&self) -> OsPlatform {
        OsPlatform::Windows
    }

    fn refresh(&self) -> PlatformRefresh {
        let Some((manager_path, prefix)) = self.locate_scoop() else {
            return PlatformRefresh {
                manager_path: None,
                prefix: None,
                services: Vec::new(),
                cerbos_status: None,
                message: "Scoop was not found. Install Scoop to manage local development services on Windows.".to_string(),
                error: None,
            };
        };

        let services = self.discover_services(&prefix);
        let cerbos_status = Some(self.cerbos_adapter().status(&prefix));
        let prefix_str = prefix.to_string_lossy().into_owned();
        let count = services.len();
        let message = if count == 0 {
            "Scoop detected. No managed background services are installed yet.".to_string()
        } else {
            format!("Loaded {count} Scoop background service(s).")
        };

        PlatformRefresh {
            manager_path: Some(manager_path),
            prefix: Some(prefix_str),
            services,
            cerbos_status,
            message,
            error: None,
        }
    }

    fn install_package_manager(&self) -> Result<String, String> {
        let ps_command = "Set-ExecutionPolicy -ExecutionPolicy RemoteSigned -Scope CurrentUser; Invoke-RestMethod -Uri https://get.scoop.sh | Invoke-Expression";
        let out = self.runner.run(
            "cmd.exe",
            &[
                "/C",
                "start",
                "Scoop Installer",
                "powershell.exe",
                "-NoExit",
                "-Command",
                ps_command,
            ],
        );
        if out.succeeded() {
            Ok(
                "Opened PowerShell to run the official user-space Scoop installer. Refresh once installation completes."
                    .to_string(),
            )
        } else {
            Err(out.failure_message("Failed to launch PowerShell Scoop installer"))
        }
    }

    fn perform_service_action(
        &self,
        manager_path: &str,
        service: &ManagedService,
        action: ServiceAction,
    ) -> Result<String, String> {
        let service_id = service.name.trim();
        if !safe_name(service_id) {
            return Err(format!("Unsafe service name '{service_id}'."));
        }
        if is_cerbos_name(service_id) {
            return Err("Cerbos must be managed through the dedicated Cerbos controls.".to_string());
        }

        let prefix = self
            .resolve_prefix_from_manager(manager_path)
            .ok_or_else(|| "Scoop prefix could not be determined.".to_string())?;

        let display_name = KNOWN_SCOOP_SERVICES
            .iter()
            .find(|&&(id, _)| id == service_id)
            .map(|&(_, label)| label)
            .unwrap_or(service_id);

        match action {
            ServiceAction::Run => {
                let cmd = self
                    .resolve_service_command(&prefix, service_id, display_name)
                    .ok_or_else(|| {
                        format!("Service '{service_id}' is not installed under Scoop.")
                    })?;
                let pid = self.start_service_process(&prefix, &cmd)?;
                Ok(format!(
                    "Started {display_name} (PID {pid}) for this session without login registration."
                ))
            }
            ServiceAction::Start | ServiceAction::EnableAtLogin => {
                let cmd = self
                    .resolve_service_command(&prefix, service_id, display_name)
                    .ok_or_else(|| {
                        format!("Service '{service_id}' is not installed under Scoop.")
                    })?;
                let pid = self.start_service_process(&prefix, &cmd)?;
                self.register_service_login_task(&cmd)?;
                Ok(format!(
                    "Started {display_name} (PID {pid}) and enabled login start in Task Scheduler."
                ))
            }
            ServiceAction::Restart => {
                let cmd = self
                    .resolve_service_command(&prefix, service_id, display_name)
                    .ok_or_else(|| {
                        format!("Service '{service_id}' is not installed under Scoop.")
                    })?;
                let _ = self.stop_service_process(service_id)?;
                let pid = self.start_service_process(&prefix, &cmd)?;
                self.register_service_login_task(&cmd)?;
                Ok(format!(
                    "Restarted {display_name} (PID {pid}) and updated login start in Task Scheduler."
                ))
            }
            ServiceAction::Stop => {
                let _ = self.stop_service_process(service_id)?;
                self.unregister_service_login_task(service_id)?;
                Ok(format!(
                    "Stopped {display_name} and removed its login Scheduled Task."
                ))
            }
            ServiceAction::DisableAtLogin => {
                self.unregister_service_login_task(service_id)?;
                Ok(format!(
                    "Disabled login start for {display_name} in Task Scheduler."
                ))
            }
            ServiceAction::Uninstall => {
                let _ = self.stop_service_process(service_id)?;
                self.unregister_service_login_task(service_id)?;
                let out = self.runner.run(manager_path, &["uninstall", service_id]);
                if out.succeeded() {
                    Ok(format!("Uninstalled {display_name} via Scoop."))
                } else {
                    Err(out.failure_message(&format!("Failed to uninstall {display_name}")))
                }
            }
        }
    }

    fn install_package(&self, manager_path: &str, formula: &str) -> Result<String, String> {
        let trimmed = formula.trim();
        if !safe_name(trimmed) {
            return Err(format!("Rejected unsafe package name '{trimmed}'."));
        }
        if is_cerbos_name(trimmed) {
            return Err(
                "Cerbos requires explicit third-party bucket confirmation; use the Cerbos installer."
                    .to_string(),
            );
        }

        let scoop_pkg = map_formula_to_scoop_package(trimmed);
        if !safe_name(&scoop_pkg) {
            return Err(format!("Mapped Scoop package name '{scoop_pkg}' is invalid."));
        }

        let out = self.runner.run(manager_path, &["install", &scoop_pkg]);
        if out.succeeded() {
            Ok(format!("Installed {scoop_pkg} via Scoop."))
        } else {
            Err(out.failure_message(&format!("Failed to install {scoop_pkg} via Scoop")))
        }
    }

    fn search_packages(&self, manager_path: &str, query: &str) -> Result<Vec<CatalogItem>, String> {
        let trimmed = query.trim();
        if !safe_query(trimmed) {
            return Err("Search query must contain 2 to 64 safe characters.".to_string());
        }

        let out = self.runner.run(manager_path, &["search", trimmed]);
        if !out.succeeded() {
            // Scoop search may return exit code 1 when zero matches are found on older Scoop versions;
            // check whether stdout explicitly indicates no matches before treating as hard failure.
            let combined_lower = out.stdout.to_ascii_lowercase();
            if !out.launch_error
                && (combined_lower.contains("no matches found")
                    || combined_lower.contains("couldn't find"))
            {
                return Ok(Vec::new());
            }
            return Err(out.failure_message("Scoop search failed"));
        }

        Ok(parse_scoop_search_output(&out.stdout))
    }

    fn install_cerbos(&self, manager_path: &str, confirmed: bool) -> Result<String, String> {
        if !confirmed {
            return Err(
                "Installing Cerbos from its third-party Scoop bucket requires explicit confirmation."
                    .to_string(),
            );
        }

        // Ensure git is available or bucket add succeeds; if the bucket already exists, Scoop may
        // exit non-zero on `bucket add`, so we still proceed to `scoop install cerbos/cerbos` (or `cerbos`)
        // and report a clear failure if installation itself fails.
        let bucket_out = self
            .runner
            .run(manager_path, &["bucket", "add", "cerbos", CERBOS_REPO_URL]);

        let install_out = self.runner.run(manager_path, &["install", "cerbos"]);
        if install_out.succeeded() {
            return Ok("Installed Cerbos from the official Cerbos Scoop bucket.".to_string());
        }

        // Fallback to qualified `cerbos/cerbos` if bucket was just added
        let qualified_out = self.runner.run(manager_path, &["install", "cerbos/cerbos"]);
        if qualified_out.succeeded() {
            return Ok("Installed Cerbos from the official Cerbos Scoop bucket.".to_string());
        }

        if !bucket_out.succeeded() {
            Err(bucket_out.failure_message("Failed to add the Cerbos Scoop bucket and install Cerbos"))
        } else {
            Err(install_out.failure_message("Failed to install Cerbos via Scoop"))
        }
    }

    fn start_cerbos(
        &self,
        prefix: &str,
        policy_directory: &str,
        confirmed: bool,
    ) -> Result<String, String> {
        if !confirmed {
            return Err("Starting Cerbos requires explicit confirmation.".to_string());
        }
        self.cerbos_adapter()
            .start(Path::new(prefix), Path::new(policy_directory))
    }

    fn stop_cerbos(&self) -> Result<String, String> {
        self.cerbos_adapter().stop()
    }
}

/// Dedicated Windows Cerbos login-task supervisor using Task Scheduler (`schtasks.exe`)
/// and an exclusive ownership receipt file.
pub struct WindowsCerbosAdapter {
    runner: Arc<dyn CommandRunner>,
    state_dir: PathBuf,
}

impl WindowsCerbosAdapter {
    pub fn new(runner: Arc<dyn CommandRunner>, state_dir: PathBuf) -> Self {
        Self { runner, state_dir }
    }

    pub fn receipt_path(&self) -> PathBuf {
        self.state_dir.join(CERBOS_RECEIPT_FILENAME)
    }

    /// Resolve `cerbos.exe` inside the Scoop prefix (`apps/cerbos/current/cerbos.exe`,
    /// `shims/cerbos.exe`, or `bin/cerbos.exe`) and verify canonical containment within `<prefix>`.
    pub fn resolve_cerbos_binary(&self, prefix: &Path) -> Result<PathBuf, String> {
        let canonical_prefix = fs::canonicalize(prefix)
            .map_err(|_| format!("Scoop prefix '{}' could not be resolved.", prefix.display()))?;

        let candidates = [
            prefix.join("apps").join("cerbos").join("current").join("cerbos.exe"),
            prefix.join("shims").join("cerbos.exe"),
            prefix.join("bin").join("cerbos.exe"),
        ];

        let mut saw_outside_symlink = false;
        for candidate in &candidates {
            if candidate.exists() || candidate.symlink_metadata().is_ok() {
                let canonical_bin = fs::canonicalize(candidate).map_err(|_| {
                    format!(
                        "Cerbos binary candidate '{}' could not be resolved.",
                        candidate.display()
                    )
                })?;
                if !canonical_bin.starts_with(&canonical_prefix) {
                    saw_outside_symlink = true;
                    continue;
                }
                if canonical_bin.is_file() {
                    return Ok(canonical_bin);
                }
            }
        }

        if saw_outside_symlink {
            Err("Refusing to run Cerbos: resolved binary escapes the Scoop prefix.".to_string())
        } else {
            Err("Cerbos executable was not found inside the Scoop prefix.".to_string())
        }
    }

    fn read_verified_receipt(&self) -> Result<Option<CerbosTaskReceipt>, String> {
        let path = self.receipt_path();
        if !path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read Cerbos ownership receipt: {e}"))?;
        let receipt: CerbosTaskReceipt = serde_json::from_str(&raw)
            .map_err(|_| "Cerbos ownership receipt is malformed.".to_string())?;
        if receipt.task_name != CERBOS_TASK_NAME {
            return Err("Cerbos ownership receipt has an unexpected task name.".to_string());
        }
        if Uuid::parse_str(&receipt.token).is_err() {
            return Err("Cerbos ownership receipt contains an invalid UUID token.".to_string());
        }
        if receipt.task_command.trim().is_empty() {
            return Err("Cerbos ownership receipt is missing task_command.".to_string());
        }
        Ok(Some(receipt))
    }

    fn query_scheduled_task(&self) -> Option<ParsedScheduledTask> {
        let out = self.runner.run(
            "schtasks.exe",
            &["/Query", "/TN", CERBOS_TASK_NAME, "/V", "/FO", "LIST"],
        );
        if !out.succeeded() {
            return None;
        }
        Some(parse_schtasks_verbose_list(&out.stdout))
    }

    pub fn status(&self, prefix: &Path) -> CerbosStatus {
        let installed = self.resolve_cerbos_binary(prefix).is_ok();
        let receipt_res = self.read_verified_receipt();
        let task_info = self.query_scheduled_task();

        match (receipt_res, task_info) {
            (Err(err), _) => CerbosStatus {
                installed,
                registered: None,
                running: None,
                login_enabled: false,
                detail: err,
            },
            (Ok(None), None) => CerbosStatus {
                installed,
                registered: Some(false),
                running: Some(false),
                login_enabled: false,
                detail: if installed {
                    "Cerbos is installed but not registered as a Scheduled Task.".to_string()
                } else {
                    "Cerbos is not installed.".to_string()
                },
            },
            (Ok(None), Some(_)) => CerbosStatus {
                installed,
                registered: Some(true),
                running: None,
                login_enabled: false,
                detail: format!(
                    "Scheduled Task {CERBOS_TASK_NAME} exists without an app ownership receipt and will not be modified."
                ),
            },
            (Ok(Some(receipt)), Some(task)) => {
                if !task_commands_match(&task.task_to_run, &receipt.task_command) {
                    return CerbosStatus {
                        installed,
                        registered: Some(true),
                        running: None,
                        login_enabled: false,
                        detail: format!(
                            "Scheduled Task {CERBOS_TASK_NAME} does not match the app ownership receipt and is protected from modification."
                        ),
                    };
                }
                let is_running = task
                    .status
                    .as_deref()
                    .map(|s| s.eq_ignore_ascii_case("running"))
                    .unwrap_or(false);
                CerbosStatus {
                    installed,
                    registered: Some(true),
                    running: Some(is_running),
                    login_enabled: true,
                    detail: if is_running {
                        format!("Cerbos is running via Scheduled Task {CERBOS_TASK_NAME}.")
                    } else {
                        format!("Cerbos Scheduled Task {CERBOS_TASK_NAME} is registered for login.")
                    },
                }
            }
            (Ok(Some(_)), None) => CerbosStatus {
                installed,
                registered: Some(false),
                running: Some(false),
                login_enabled: false,
                detail: "Cerbos ownership receipt exists, but the Scheduled Task is missing."
                    .to_string(),
            },
        }
    }

    pub fn start(&self, prefix: &Path, policy_directory: &Path) -> Result<String, String> {
        let cerbos_bin = self.resolve_cerbos_binary(prefix)?;

        if !policy_directory.exists() || !policy_directory.is_dir() {
            return Err("Selected Cerbos policy directory does not exist or is not a folder.".to_string());
        }
        let canonical_policy = fs::canonicalize(policy_directory)
            .map_err(|e| format!("Failed to resolve Cerbos policy directory: {e}"))?;
        if !canonical_policy.is_dir() {
            return Err("Selected Cerbos policy directory is not a valid directory.".to_string());
        }

        // Refuse if a task already exists before creating receipt (protects foreign tasks).
        if self.query_scheduled_task().is_some() {
            if self.receipt_path().exists() {
                return Err(
                    "Cerbos Scheduled Task is already registered. Stop Cerbos first before reconfiguring."
                        .to_string(),
                );
            }
            return Err(format!(
                "Refusing to overwrite existing Scheduled Task {CERBOS_TASK_NAME} that is not owned by Local Dev Services."
            ));
        }

        fs::create_dir_all(&self.state_dir).map_err(|e| {
            format!(
                "Failed to create state directory {}: {e}",
                self.state_dir.display()
            )
        })?;

        let bin_str = strip_windows_verbatim_prefix(&cerbos_bin.to_string_lossy());
        let policy_str = strip_windows_verbatim_prefix(&canonical_policy.to_string_lossy());
        let storage_arg = format!("--set=storage.disk.directory={policy_str}");
        let task_command = format!(
            "{} server {}",
            quote_windows_arg(&bin_str),
            quote_windows_arg(&storage_arg)
        );

        let token = Uuid::new_v4().to_string();
        let receipt = CerbosTaskReceipt {
            task_name: CERBOS_TASK_NAME.to_string(),
            token,
            binary: bin_str,
            policy_dir: policy_str,
            task_command: task_command.clone(),
        };
        let receipt_json = serde_json::to_string_pretty(&receipt)
            .map_err(|e| format!("Failed to serialize Cerbos receipt: {e}"))?;

        let receipt_path = self.receipt_path();
        let mut receipt_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&receipt_path)
            .map_err(|_| {
                "Cerbos ownership receipt already exists; stop the existing Cerbos service before starting a new one."
                    .to_string()
            })?;

        if let Err(e) = receipt_file.write_all(receipt_json.as_bytes()) {
            let _ = fs::remove_file(&receipt_path);
            return Err(format!("Failed to write Cerbos ownership receipt: {e}"));
        }
        drop(receipt_file);

        // Register Scheduled Task WITHOUT `/F` so an existing foreign task is never overwritten.
        let create_out = self.runner.run(
            "schtasks.exe",
            &[
                "/Create",
                "/SC",
                "ONLOGON",
                "/TN",
                CERBOS_TASK_NAME,
                "/TR",
                &task_command,
            ],
        );
        if !create_out.succeeded() {
            let _ = fs::remove_file(&receipt_path);
            return Err(create_out.failure_message("Failed to register Cerbos Scheduled Task"));
        }

        let run_out = self
            .runner
            .run("schtasks.exe", &["/Run", "/TN", CERBOS_TASK_NAME]);
        if !run_out.succeeded() {
            // Roll back both the newly created Scheduled Task and our receipt.
            let _ = self
                .runner
                .run("schtasks.exe", &["/Delete", "/F", "/TN", CERBOS_TASK_NAME]);
            let _ = fs::remove_file(&receipt_path);
            return Err(run_out.failure_message("Failed to trigger Cerbos Scheduled Task"));
        }

        Ok("Registered and started Cerbos via Windows Task Scheduler.".to_string())
    }

    pub fn stop(&self) -> Result<String, String> {
        let receipt = self
            .read_verified_receipt()?
            .ok_or_else(|| {
                "Refusing to stop Cerbos: no Local Dev Services ownership receipt was found."
                    .to_string()
            })?;

        let Some(task) = self.query_scheduled_task() else {
            // Task is already gone; clean up stale receipt.
            let _ = fs::remove_file(self.receipt_path());
            return Ok("Cerbos Scheduled Task was already absent; cleaned up ownership receipt.".to_string());
        };

        if !task_commands_match(&task.task_to_run, &receipt.task_command) {
            return Err(format!(
                "Refusing to stop or delete Scheduled Task {CERBOS_TASK_NAME}: 'Task To Run' does not match the ownership receipt."
            ));
        }

        // End running instance (ignore non-zero if task was already idle, as long as delete succeeds)
        let _ = self
            .runner
            .run("schtasks.exe", &["/End", "/TN", CERBOS_TASK_NAME]);

        let delete_out = self
            .runner
            .run("schtasks.exe", &["/Delete", "/F", "/TN", CERBOS_TASK_NAME]);
        if !delete_out.succeeded() {
            return Err(delete_out.failure_message("Failed to delete Cerbos Scheduled Task"));
        }

        fs::remove_file(self.receipt_path())
            .map_err(|e| format!("Deleted Cerbos task, but failed to remove receipt: {e}"))?;

        Ok("Stopped Cerbos and removed its Scheduled Task.".to_string())
    }
}

#[derive(Debug, Clone, Default)]
struct ParsedScheduledTask {
    task_to_run: Option<String>,
    status: Option<String>,
}

fn parse_schtasks_verbose_list(stdout: &str) -> ParsedScheduledTask {
    let mut parsed = ParsedScheduledTask::default();
    for raw_line in stdout.lines() {
        let line = raw_line.trim();
        if let Some((key, value)) = line.split_once(':') {
            let key_norm = key.trim().to_ascii_lowercase();
            let val_trimmed = value.trim().to_string();
            if key_norm == "task to run" && parsed.task_to_run.is_none() {
                parsed.task_to_run = Some(val_trimmed);
            } else if key_norm == "status" && parsed.status.is_none() {
                parsed.status = Some(val_trimmed);
            }
        }
    }
    parsed
}

fn task_commands_match(actual: &Option<String>, expected: &str) -> bool {
    let Some(actual_cmd) = actual else {
        return false;
    };
    normalize_task_command(actual_cmd) == normalize_task_command(expected)
}

fn normalize_task_command(cmd: &str) -> String {
    cmd.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_windows_verbatim_prefix(path: &str) -> String {
    if let Some(stripped) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{stripped}")
    } else if let Some(stripped) = path.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        path.to_string()
    }
}

fn quote_windows_arg(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_string();
    }
    if arg.contains([' ', '\t', '"']) {
        let escaped = arg.replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        arg.to_string()
    }
}

fn join_relative_path(base: &Path, rel: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for segment in rel.split('/') {
        if !segment.is_empty() {
            out.push(segment);
        }
    }
    out
}

fn find_scoop_shim_in_prefix(prefix: &Path) -> Option<PathBuf> {
    let shims = prefix.join("shims");
    for name in ["scoop.cmd", "scoop.ps1", "scoop"] {
        let candidate = shims.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn default_state_dir() -> PathBuf {
    dirs::data_local_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(env::temp_dir)
        .join("LocalDevServices")
}

/// Map cross-platform catalog formula names (such as `postgresql@17`) to Scoop package names.
pub fn map_formula_to_scoop_package(formula: &str) -> String {
    if formula == "postgresql" || formula.starts_with("postgresql@") {
        return "postgresql".to_string();
    }
    if let Some((base, _version)) = formula.split_once('@') {
        if matches!(base, "mysql" | "mariadb" | "redis" | "kafka" | "minio") {
            return base.to_string();
        }
    }
    formula.to_string()
}

/// Parse Scoop's `scoop search <query>` output (both PowerShell table output and legacy bucket listings),
/// filtering strictly with `safe_name`, excluding Cerbos, and deduplicating results.
pub fn parse_scoop_search_output(stdout: &str) -> Vec<CatalogItem> {
    let mut seen = HashSet::new();
    let mut items = Vec::new();

    for raw_line in stdout.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        // Ignore headers, section banners, warnings, and table underlines
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("results from ")
            || lower.starts_with("warn ")
            || lower.starts_with("info ")
            || lower.starts_with("error ")
            || lower.starts_with("no matches")
            || line.ends_with(" bucket:")
            || line.chars().all(|c| c == '-' || c == '=' || c.is_whitespace())
        {
            continue;
        }

        // Ignore table column header `Name   Version   Source   Binaries`
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.is_empty() {
            continue;
        }
        if tokens[0].eq_ignore_ascii_case("name")
            && tokens
                .get(1)
                .map(|t| t.eq_ignore_ascii_case("version") || t.eq_ignore_ascii_case("source"))
                .unwrap_or(true)
        {
            continue;
        }

        // Legacy Scoop format: `'pkg' (1.2.3)` or modern table: `pkg   1.2.3   main`
        let candidate = tokens[0].trim_matches('\'').trim_matches('"');
        if candidate.is_empty() || !safe_name(candidate) || is_cerbos_name(candidate) {
            continue;
        }

        if seen.insert(candidate.to_string()) {
            items.push(CatalogItem {
                id: format!("search-{candidate}"),
                name: candidate.to_string(),
                description: "Scoop package".to_string(),
                formula: candidate.to_string(),
                note: Some(SCOOP_SEARCH_NOTE.to_string()),
            });
        }
    }

    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::backend::CommandOutput;
    use std::collections::{HashMap, VecDeque};
    use std::sync::Mutex;
    use tempfile::TempDir;

    #[derive(Debug, Clone)]
    struct RecordedCall {
        executable: String,
        args: Vec<String>,
    }

    struct MockCommandRunner {
        calls: Mutex<Vec<RecordedCall>>,
        responses: Mutex<VecDeque<Box<dyn Fn(&str, &[&str]) -> Option<CommandOutput> + Send>>>,
        fallback: Box<dyn Fn(&str, &[&str]) -> CommandOutput + Send + Sync>,
    }

    impl MockCommandRunner {
        fn new<F>(fallback: F) -> Self
        where
            F: Fn(&str, &[&str]) -> CommandOutput + Send + Sync + 'static,
        {
            Self {
                calls: Mutex::new(Vec::new()),
                responses: Mutex::new(VecDeque::new()),
                fallback: Box::new(fallback),
            }
        }

        fn calls(&self) -> Vec<RecordedCall> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl CommandRunner for MockCommandRunner {
        fn run(&self, executable: &str, args: &[&str]) -> CommandOutput {
            self.calls.lock().unwrap().push(RecordedCall {
                executable: executable.to_string(),
                args: args.iter().map(|s| (*s).to_string()).collect(),
            });

            let mut queue = self.responses.lock().unwrap();
            if let Some(matcher) = queue.front() {
                if let Some(out) = matcher(executable, args) {
                    queue.pop_front();
                    return out;
                }
            }
            drop(queue);
            (self.fallback)(executable, args)
        }
    }

    #[derive(Default)]
    struct MockProcessOps {
        next_pid: Mutex<u32>,
        alive: Mutex<HashSet<u32>>,
        spawned: Mutex<Vec<(PathBuf, Vec<String>, PathBuf, PathBuf)>>,
        stopped: Mutex<Vec<u32>>,
    }

    impl MockProcessOps {
        fn new() -> Self {
            Self {
                next_pid: Mutex::new(4100),
                alive: Mutex::new(HashSet::new()),
                spawned: Mutex::new(Vec::new()),
                stopped: Mutex::new(Vec::new()),
            }
        }

        fn is_alive(&self, pid: u32) -> bool {
            self.alive.lock().unwrap().contains(&pid)
        }

        fn stopped_pids(&self) -> Vec<u32> {
            self.stopped.lock().unwrap().clone()
        }
    }

    impl ProcessOps for MockProcessOps {
        fn spawn_background(
            &self,
            executable: &Path,
            args: &[String],
            _working_dir: &Path,
            stdout_log: &Path,
            stderr_log: &Path,
        ) -> Result<u32, String> {
            if let Some(p) = stdout_log.parent() {
                let _ = fs::create_dir_all(p);
            }
            let _ = fs::write(stdout_log, b"started\n");
            let _ = fs::write(stderr_log, b"");

            let mut pid_guard = self.next_pid.lock().unwrap();
            let pid = *pid_guard;
            *pid_guard += 1;
            self.alive.lock().unwrap().insert(pid);
            self.spawned.lock().unwrap().push((
                executable.to_path_buf(),
                args.to_vec(),
                stdout_log.to_path_buf(),
                stderr_log.to_path_buf(),
            ));
            Ok(pid)
        }

        fn is_pid_alive(&self, pid: u32) -> bool {
            self.alive.lock().unwrap().contains(&pid)
        }

        fn stop_pid(&self, pid: u32) -> Result<(), String> {
            self.alive.lock().unwrap().remove(&pid);
            self.stopped.lock().unwrap().push(pid);
            Ok(())
        }
    }

    /// Stateful mock Task Scheduler + Scoop command runner for end-to-end Windows lifecycle testing.
    struct StatefulWindowsEnv {
        tasks: Mutex<HashMap<String, (String, String)>>, // task_name -> (task_to_run, status)
        uninstalled: Mutex<Vec<String>>,
        installed: Mutex<Vec<String>>,
        fail_schtasks_run: Mutex<bool>,
    }

    impl StatefulWindowsEnv {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                tasks: Mutex::new(HashMap::new()),
                uninstalled: Mutex::new(Vec::new()),
                installed: Mutex::new(Vec::new()),
                fail_schtasks_run: Mutex::new(false),
            })
        }

        fn runner(self: &Arc<Self>) -> Arc<MockCommandRunner> {
            let env = Arc::clone(self);
            Arc::new(MockCommandRunner::new(move |exe, args| {
                if exe == "schtasks.exe" {
                    return env.handle_schtasks(args);
                }
                if exe.ends_with("scoop.cmd") || exe == "scoop" {
                    return env.handle_scoop(args);
                }
                if exe == "cmd.exe" {
                    return ok_out("launched");
                }
                err_out(1, "unexpected command")
            }))
        }

        fn handle_schtasks(&self, args: &[&str]) -> CommandOutput {
            let sub = args.first().copied().unwrap_or("");
            let tn = find_flag_val(args, "/TN").unwrap_or_default();
            match sub {
                "/Query" => {
                    let tasks = self.tasks.lock().unwrap();
                    if let Some((tr, status)) = tasks.get(&tn) {
                        ok_out(&format!(
                            "Folder: \\LocalDevServices\r\nTaskName:      {tn}\r\nStatus:        {status}\r\nTask To Run:   {tr}\r\n"
                        ))
                    } else {
                        err_out(1, "ERROR: The system cannot find the file specified.")
                    }
                }
                "/Create" => {
                    let force = args.contains(&"/F");
                    let tr = find_flag_val(args, "/TR").unwrap_or_default();
                    let mut tasks = self.tasks.lock().unwrap();
                    if !force && tasks.contains_key(&tn) {
                        return err_out(1, "ERROR: The specified task name already exists.");
                    }
                    tasks.insert(tn, (tr, "Ready".to_string()));
                    ok_out("SUCCESS: The scheduled task has successfully been created.")
                }
                "/Run" => {
                    if *self.fail_schtasks_run.lock().unwrap() {
                        return err_out(1, "ERROR: Unable to start task.");
                    }
                    let mut tasks = self.tasks.lock().unwrap();
                    if let Some(entry) = tasks.get_mut(&tn) {
                        entry.1 = "Running".to_string();
                        ok_out("SUCCESS: Attempted to run the scheduled task.")
                    } else {
                        err_out(1, "ERROR: Task not found.")
                    }
                }
                "/End" => {
                    let mut tasks = self.tasks.lock().unwrap();
                    if let Some(entry) = tasks.get_mut(&tn) {
                        entry.1 = "Ready".to_string();
                        ok_out("SUCCESS: The scheduled task has been terminated.")
                    } else {
                        err_out(1, "ERROR: Task not found.")
                    }
                }
                "/Delete" => {
                    let mut tasks = self.tasks.lock().unwrap();
                    if tasks.remove(&tn).is_some() {
                        ok_out("SUCCESS: The scheduled task was successfully deleted.")
                    } else {
                        err_out(1, "ERROR: Task not found.")
                    }
                }
                _ => err_out(1, "unknown schtasks subcommand"),
            }
        }

        fn handle_scoop(&self, args: &[&str]) -> CommandOutput {
            match args.first().copied().unwrap_or("") {
                "--version" => ok_out("Current Scoop version:\nv0.4.1"),
                "uninstall" => {
                    if let Some(pkg) = args.get(1) {
                        self.uninstalled.lock().unwrap().push((*pkg).to_string());
                    }
                    ok_out("Uninstalled.")
                }
                "install" => {
                    if let Some(pkg) = args.get(1) {
                        self.installed.lock().unwrap().push((*pkg).to_string());
                    }
                    ok_out("Installed.")
                }
                "bucket" => ok_out("Bucket added."),
                _ => ok_out(""),
            }
        }
    }

    fn find_flag_val(args: &[&str], flag: &str) -> Option<String> {
        args.windows(2)
            .find(|w| w[0].eq_ignore_ascii_case(flag))
            .map(|w| w[1].to_string())
    }

    fn ok_out(stdout: &str) -> CommandOutput {
        CommandOutput {
            stdout: stdout.to_string(),
            stderr: String::new(),
            exit_code: Some(0),
            launch_error: false,
        }
    }

    fn err_out(code: i32, stderr: &str) -> CommandOutput {
        CommandOutput {
            stdout: String::new(),
            stderr: stderr.to_string(),
            exit_code: Some(code),
            launch_error: false,
        }
    }

    fn setup_scoop_tree() -> (TempDir, PathBuf, PathBuf) {
        let tmp = TempDir::new().unwrap();
        let prefix = tmp.path().join("scoop");
        let state_dir = tmp.path().join("state");
        fs::create_dir_all(prefix.join("shims")).unwrap();
        fs::create_dir_all(prefix.join("apps")).unwrap();
        fs::write(prefix.join("shims").join("scoop.cmd"), b"@echo off\r\n").unwrap();
        (tmp, prefix, state_dir)
    }

    fn create_fake_scoop_service(prefix: &Path, service: &str, rel_exe: &str) -> PathBuf {
        let app_current = prefix.join("apps").join(service).join("current");
        let exe_path = join_relative_path(&app_current, rel_exe);
        fs::create_dir_all(exe_path.parent().unwrap()).unwrap();
        fs::write(&exe_path, b"fake-binary").unwrap();
        exe_path
    }

    #[test]
    fn parses_scoop_search_output_and_filters_unsafe_and_cerbos_names() {
        let sample = r#"
Results from local buckets...

Name           Version  Source  Binaries
----           -------  ------  --------
redis          7.2.4    main
postgresql     16.2     main
cerbos         0.35.0   cerbos
cerbos/cerbos  0.35.0   cerbos
redis          7.2.4    extras
../evil        1.0.0    main
bad;rm         1.0.0    main
'minio'        (2024.1)
"#;

        let items = parse_scoop_search_output(sample);
        let names: Vec<&str> = items.iter().map(|i| i.formula.as_str()).collect();
        assert_eq!(names, vec!["redis", "postgresql", "minio"]);
        assert_eq!(items[0].description, "Scoop package");
        assert_eq!(
            items[0].note.as_deref(),
            Some("This package may not provide a background service.")
        );
    }

    #[test]
    fn discovers_installed_scoop_services_from_prefix() {
        let (_tmp, prefix, state_dir) = setup_scoop_tree();
        create_fake_scoop_service(&prefix, "postgresql", "bin/postgres.exe");
        create_fake_scoop_service(&prefix, "redis", "redis-server.exe");
        create_fake_scoop_service(&prefix, "kafka", "bin/windows/kafka-server-start.bat");

        let env = StatefulWindowsEnv::new();
        let runner = env.runner();
        let proc_ops = Arc::new(MockProcessOps::new());
        let backend = WindowsBackend::with_deps(runner, proc_ops, state_dir, Some(prefix.clone()));

        let refresh = backend.refresh();
        assert!(refresh.manager_path.as_deref().unwrap().ends_with("scoop.cmd"));
        assert_eq!(
            refresh.prefix.as_deref(),
            Some(prefix.to_string_lossy().as_ref())
        );

        let ids: Vec<&str> = refresh.services.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["postgresql", "redis", "kafka"]);
        for svc in &refresh.services {
            assert_eq!(svc.running, Some(false));
            assert_eq!(svc.registered, Some(false));
            assert_eq!(svc.status, "stopped");
            assert!(svc.log_path.as_deref().unwrap().ends_with(&format!("{}.out.log", svc.id)));
            assert!(svc
                .error_log_path
                .as_deref()
                .unwrap()
                .ends_with(&format!("{}.err.log", svc.id)));
        }
    }

    #[test]
    fn service_lifecycle_run_start_stop_enable_disable_uninstall() {
        let (_tmp, prefix, state_dir) = setup_scoop_tree();
        create_fake_scoop_service(&prefix, "redis", "redis-server.exe");

        let env = StatefulWindowsEnv::new();
        let runner = env.runner();
        let proc_ops = Arc::new(MockProcessOps::new());
        let backend = WindowsBackend::with_deps(
            runner.clone(),
            proc_ops.clone(),
            state_dir,
            Some(prefix.clone()),
        );

        let snap0 = backend.refresh();
        let manager_path = snap0.manager_path.unwrap();
        let svc = snap0.services.into_iter().find(|s| s.name == "redis").unwrap();

        // 1. Run: starts background process WITHOUT registering Scheduled Task
        backend
            .perform_service_action(&manager_path, &svc, ServiceAction::Run)
            .unwrap();
        let snap_run = backend.refresh();
        let redis_run = snap_run.services.iter().find(|s| s.name == "redis").unwrap();
        assert_eq!(redis_run.running, Some(true));
        assert_eq!(redis_run.registered, Some(false));
        let pid1 = redis_run.pid.expect("expected live pid");
        assert!(proc_ops.is_alive(pid1));

        // 2. EnableAtLogin: keeps running process and registers Scheduled Task
        backend
            .perform_service_action(&manager_path, redis_run, ServiceAction::EnableAtLogin)
            .unwrap();
        let snap_enabled = backend.refresh();
        let redis_enabled = snap_enabled.services.iter().find(|s| s.name == "redis").unwrap();
        assert_eq!(redis_enabled.running, Some(true));
        assert_eq!(redis_enabled.registered, Some(true));
        assert_eq!(redis_enabled.pid, Some(pid1));

        // 3. DisableAtLogin: deletes Scheduled Task while keeping service running!
        backend
            .perform_service_action(&manager_path, redis_enabled, ServiceAction::DisableAtLogin)
            .unwrap();
        let snap_disabled = backend.refresh();
        let redis_disabled = snap_disabled.services.iter().find(|s| s.name == "redis").unwrap();
        assert_eq!(redis_disabled.running, Some(true));
        assert_eq!(redis_disabled.registered, Some(false));
        assert!(proc_ops.is_alive(pid1));

        // 4. Start: ensures running and registers login task
        backend
            .perform_service_action(&manager_path, redis_disabled, ServiceAction::Start)
            .unwrap();
        let snap_started = backend.refresh();
        let redis_started = snap_started.services.iter().find(|s| s.name == "redis").unwrap();
        assert_eq!(redis_started.running, Some(true));
        assert_eq!(redis_started.registered, Some(true));

        // 5. Stop: terminates process AND removes Scheduled Task
        backend
            .perform_service_action(&manager_path, redis_started, ServiceAction::Stop)
            .unwrap();
        assert!(!proc_ops.is_alive(pid1));
        assert_eq!(proc_ops.stopped_pids(), vec![pid1]);
        let snap_stopped = backend.refresh();
        let redis_stopped = snap_stopped.services.iter().find(|s| s.name == "redis").unwrap();
        assert_eq!(redis_stopped.running, Some(false));
        assert_eq!(redis_stopped.registered, Some(false));
        assert_eq!(redis_stopped.status, "stopped");

        // 6. Uninstall: stops/cleans up and invokes `scoop uninstall redis`
        backend
            .perform_service_action(&manager_path, redis_stopped, ServiceAction::Uninstall)
            .unwrap();
        assert_eq!(*env.uninstalled.lock().unwrap(), vec!["redis".to_string()]);
    }

    #[test]
    fn install_package_maps_postgresql_version_and_blocks_cerbos() {
        let (_tmp, prefix, state_dir) = setup_scoop_tree();
        let env = StatefulWindowsEnv::new();
        let runner = env.runner();
        let proc_ops = Arc::new(MockProcessOps::new());
        let backend = WindowsBackend::with_deps(runner, proc_ops, state_dir, Some(prefix.clone()));
        let mgr = prefix.join("shims").join("scoop.cmd").to_string_lossy().into_owned();

        backend.install_package(&mgr, "postgresql@17").unwrap();
        assert_eq!(*env.installed.lock().unwrap(), vec!["postgresql".to_string()]);

        assert!(backend.install_package(&mgr, "cerbos").is_err());
        assert!(backend.install_package(&mgr, "cerbos/cerbos").is_err());
        assert!(backend.install_package(&mgr, "../bad").is_err());
    }

    #[test]
    fn install_package_manager_invokes_interactive_powershell_window() {
        let (_tmp, prefix, state_dir) = setup_scoop_tree();
        let env = StatefulWindowsEnv::new();
        let runner = env.runner();
        let proc_ops = Arc::new(MockProcessOps::new());
        let backend = WindowsBackend::with_deps(runner.clone(), proc_ops, state_dir, Some(prefix));

        backend.install_package_manager().unwrap();
        let calls = runner.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].executable, "cmd.exe");
        assert!(calls[0].args.contains(&"powershell.exe".to_string()));
        assert!(calls[0]
            .args
            .iter()
            .any(|a| a.contains("https://get.scoop.sh")));
    }

    #[test]
    fn cerbos_requires_consent_for_install_and_start() {
        let (tmp, prefix, state_dir) = setup_scoop_tree();
        let policy_dir = tmp.path().join("policies");
        fs::create_dir_all(&policy_dir).unwrap();
        create_fake_scoop_service(&prefix, "cerbos", "cerbos.exe");

        let env = StatefulWindowsEnv::new();
        let backend = WindowsBackend::with_deps(
            env.runner(),
            Arc::new(MockProcessOps::new()),
            state_dir,
            Some(prefix.clone()),
        );
        let mgr = prefix.join("shims").join("scoop.cmd").to_string_lossy().into_owned();

        assert!(backend.install_cerbos(&mgr, false).is_err());
        assert!(backend
            .start_cerbos(
                &prefix.to_string_lossy(),
                &policy_dir.to_string_lossy(),
                false
            )
            .is_err());

        backend.install_cerbos(&mgr, true).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn cerbos_rejects_symlink_escaping_scoop_prefix() {
        use std::os::unix::fs::symlink;

        let (tmp, prefix, state_dir) = setup_scoop_tree();
        let outside_bin = tmp.path().join("outside-cerbos.exe");
        fs::write(&outside_bin, b"outside").unwrap();

        let cerbos_dir = prefix.join("apps").join("cerbos").join("current");
        fs::create_dir_all(&cerbos_dir).unwrap();
        symlink(&outside_bin, cerbos_dir.join("cerbos.exe")).unwrap();

        let policy_dir = tmp.path().join("policies");
        fs::create_dir_all(&policy_dir).unwrap();

        let env = StatefulWindowsEnv::new();
        let backend = WindowsBackend::with_deps(
            env.runner(),
            Arc::new(MockProcessOps::new()),
            state_dir,
            Some(prefix.clone()),
        );

        let err = backend
            .start_cerbos(
                &prefix.to_string_lossy(),
                &policy_dir.to_string_lossy(),
                true,
            )
            .unwrap_err();
        assert!(
            err.contains("escapes the Scoop prefix"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn cerbos_scheduled_task_lifecycle_ownership_verification_and_foreign_protection() {
        let (tmp, prefix, state_dir) = setup_scoop_tree();
        create_fake_scoop_service(&prefix, "cerbos", "cerbos.exe");
        let policy_dir = tmp.path().join("my policies");
        fs::create_dir_all(&policy_dir).unwrap();

        let env = StatefulWindowsEnv::new();
        let runner = env.runner();
        let backend = WindowsBackend::with_deps(
            runner.clone(),
            Arc::new(MockProcessOps::new()),
            state_dir.clone(),
            Some(prefix.clone()),
        );

        // Start Cerbos: creates receipt, registers task WITHOUT `/F`, runs task
        backend
            .start_cerbos(
                &prefix.to_string_lossy(),
                &policy_dir.to_string_lossy(),
                true,
            )
            .unwrap();

        let receipt_path = state_dir.join(CERBOS_RECEIPT_FILENAME);
        assert!(receipt_path.is_file());

        // Verify `/Create` did NOT pass `/F`
        let create_call = runner
            .calls()
            .into_iter()
            .find(|c| c.executable == "schtasks.exe" && c.args.first().map(String::as_str) == Some("/Create"))
            .expect("expected schtasks /Create");
        assert!(!create_call.args.contains(&"/F".to_string()));

        // Refresh reports running + login_enabled
        let status = backend.refresh().cerbos_status.unwrap();
        assert!(status.installed);
        assert_eq!(status.registered, Some(true));
        assert_eq!(status.running, Some(true));
        assert!(status.login_enabled);

        // Tamper with Scheduled Task's `Task To Run` to simulate a foreign task replacing it
        let original_tr = env
            .tasks
            .lock()
            .unwrap()
            .get(CERBOS_TASK_NAME)
            .unwrap()
            .0
            .clone();
        env.tasks.lock().unwrap().insert(
            CERBOS_TASK_NAME.to_string(),
            ("C:\\Foreign\\cerbos.exe server".to_string(), "Running".to_string()),
        );

        // Stop must REFUSE to stop or delete the foreign task and leave receipt intact
        let foreign_err = backend.stop_cerbos().unwrap_err();
        assert!(foreign_err.contains("does not match the ownership receipt"));
        assert!(env.tasks.lock().unwrap().contains_key(CERBOS_TASK_NAME));

        // Restore genuine `Task To Run` and verify Stop ends task, deletes task, and deletes receipt
        env.tasks
            .lock()
            .unwrap()
            .insert(CERBOS_TASK_NAME.to_string(), (original_tr, "Running".to_string()));

        backend.stop_cerbos().unwrap();
        assert!(!env.tasks.lock().unwrap().contains_key(CERBOS_TASK_NAME));
        assert!(!receipt_path.exists());
    }

    #[test]
    fn cerbos_protects_preexisting_foreign_task_and_rolls_back_on_run_failure() {
        let (tmp, prefix, state_dir) = setup_scoop_tree();
        create_fake_scoop_service(&prefix, "cerbos", "cerbos.exe");
        let policy_dir = tmp.path().join("policies");
        fs::create_dir_all(&policy_dir).unwrap();

        let env = StatefulWindowsEnv::new();
        let backend = WindowsBackend::with_deps(
            env.runner(),
            Arc::new(MockProcessOps::new()),
            state_dir.clone(),
            Some(prefix.clone()),
        );

        // 1. Pre-populate a foreign task with `\LocalDevServices\Cerbos`
        env.tasks.lock().unwrap().insert(
            CERBOS_TASK_NAME.to_string(),
            ("C:\\OtherApp\\cerbos.exe".to_string(), "Running".to_string()),
        );

        let err = backend
            .start_cerbos(
                &prefix.to_string_lossy(),
                &policy_dir.to_string_lossy(),
                true,
            )
            .unwrap_err();
        assert!(err.contains("not owned by Local Dev Services"));
        assert!(!state_dir.join(CERBOS_RECEIPT_FILENAME).exists());
        assert_eq!(
            env.tasks.lock().unwrap().get(CERBOS_TASK_NAME).unwrap().0,
            "C:\\OtherApp\\cerbos.exe"
        );

        // 2. Remove foreign task, inject `/Run` failure, and verify full rollback of task & receipt
        env.tasks.lock().unwrap().remove(CERBOS_TASK_NAME);
        *env.fail_schtasks_run.lock().unwrap() = true;

        let run_err = backend
            .start_cerbos(
                &prefix.to_string_lossy(),
                &policy_dir.to_string_lossy(),
                true,
            )
            .unwrap_err();
        assert!(run_err.contains("Failed to trigger Cerbos Scheduled Task"));
        assert!(!state_dir.join(CERBOS_RECEIPT_FILENAME).exists());
        assert!(!env.tasks.lock().unwrap().contains_key(CERBOS_TASK_NAME));
    }
}
