//! Cross-platform Temporal dev server controller.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

use crate::core::validation::resolve_binary_in_prefix;
use crate::models::TemporalStatus;

pub const TEMPORAL_ARGS: &[&str] = &[
    "server",
    "start-dev",
    "--ip",
    "127.0.0.1",
    "--port",
    "7233",
    "--ui-ip",
    "127.0.0.1",
    "--ui-port",
    "8233",
];

pub const WEB_UI_ADDRESS: &str = "http://127.0.0.1:8233";

const TEMPORAL_RELATIVE_CANDIDATES: &[&str] = &[
    "bin/temporal",
    "bin/temporal.exe",
    "apps/temporal/current/temporal.exe",
    "shims/temporal.exe",
];

pub struct TemporalController {
    child: Mutex<Option<Child>>,
}

impl Default for TemporalController {
    fn default() -> Self {
        Self::new()
    }
}

impl TemporalController {
    pub fn new() -> Self {
        Self {
            child: Mutex::new(None),
        }
    }

    /// Resolves a safe, prefix-contained executable Temporal CLI binary.
    pub fn binary_path(prefix: &str) -> Result<PathBuf, String> {
        resolve_binary_in_prefix(prefix, TEMPORAL_RELATIVE_CANDIDATES).map_err(|_| {
            "An executable Temporal CLI was not found inside the package manager prefix."
                .to_string()
        })
    }

    fn check_running_locked(guard: &mut Option<Child>) -> bool {
        if let Some(child) = guard.as_mut() {
            match child.try_wait() {
                Ok(None) => true,
                Ok(Some(_)) | Err(_) => {
                    *guard = None;
                    false
                }
            }
        } else {
            false
        }
    }

    /// Inspects whether Temporal is installed in `prefix` and whether the app-managed child process is running.
    pub fn status(&self, prefix: Option<&str>) -> TemporalStatus {
        let installed = prefix
            .and_then(|p| Self::binary_path(p).ok())
            .is_some();

        let running = match self.child.lock() {
            Ok(mut guard) => Self::check_running_locked(&mut guard),
            Err(poisoned) => {
                let mut guard = poisoned.into_inner();
                Self::check_running_locked(&mut guard)
            }
        };

        TemporalStatus {
            installed,
            running,
            web_ui_address: WEB_UI_ADDRESS.to_string(),
        }
    }

    /// Starts the app-session Temporal dev server bound strictly to `127.0.0.1:7233` and `127.0.0.1:8233`.
    pub fn start(&self, prefix: &str) -> Result<(), String> {
        let mut guard = match self.child.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };

        if Self::check_running_locked(&mut guard) {
            return Err("The Temporal dev server is already running.".to_string());
        }

        let exe = Self::binary_path(prefix)?;
        let mut cmd = Command::new(exe);
        cmd.args(TEMPORAL_ARGS)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let spawned = cmd
            .spawn()
            .map_err(|_| "Could not launch the Temporal dev server.".to_string())?;

        *guard = Some(spawned);
        Ok(())
    }

    /// Stops the running Temporal dev server child process if active.
    /// Returns `true` if a running process was stopped.
    pub fn stop(&self) -> bool {
        let mut guard = match self.child.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };

        Self::stop_locked(&mut guard)
    }

    fn stop_locked(guard: &mut Option<Child>) -> bool {
        let Some(mut child) = guard.take() else {
            return false;
        };

        let was_running = matches!(child.try_wait(), Ok(None));
        if was_running {
            let _ = child.kill();
        }
        let _ = child.wait();
        was_running
    }
}

impl Drop for TemporalController {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.child.lock() {
            Self::stop_locked(&mut guard);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;

    #[test]
    fn constants_bind_strictly_to_loopback_ports() {
        assert_eq!(
            TEMPORAL_ARGS,
            &[
                "server",
                "start-dev",
                "--ip",
                "127.0.0.1",
                "--port",
                "7233",
                "--ui-ip",
                "127.0.0.1",
                "--ui-port",
                "8233"
            ]
        );
        assert_eq!(WEB_UI_ADDRESS, "http://127.0.0.1:8233");
    }

    #[cfg(unix)]
    #[test]
    fn controller_starts_detects_and_stops_prefix_contained_executable() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("tempdir");
        let bin_dir = dir.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin");

        let exe = bin_dir.join("temporal");
        {
            let mut f = File::create(&exe).expect("create script");
            writeln!(f, "#!/bin/sh\nexec /bin/sleep 60").expect("write script");
        }
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).expect("chmod");

        let prefix = dir.path().to_str().unwrap();
        let controller = TemporalController::new();

        let initial = controller.status(Some(prefix));
        assert!(initial.installed);
        assert!(!initial.running);
        assert_eq!(initial.web_ui_address, WEB_UI_ADDRESS);

        controller.start(prefix).expect("start temporal");
        assert!(controller.status(Some(prefix)).running);

        // Starting again while running returns an error
        assert!(controller.start(prefix).is_err());

        // Stopping returns true once, then false
        assert!(controller.stop());
        assert!(!controller.status(Some(prefix)).running);
        assert!(!controller.stop());
    }

    #[cfg(unix)]
    #[test]
    fn controller_rejects_symlink_pointing_outside_prefix() {
        let dir = tempfile::tempdir().expect("tempdir");
        let bin_dir = dir.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin");

        let link = bin_dir.join("temporal");
        std::os::unix::fs::symlink("/bin/ls", &link).expect("symlink outside");

        let prefix = dir.path().to_str().unwrap();
        assert!(TemporalController::binary_path(prefix).is_err());
        let controller = TemporalController::new();
        assert!(!controller.status(Some(prefix)).installed);
        assert!(controller.start(prefix).is_err());
    }
}
