//! Shared Homebrew CLI helpers reused by macOS and Linux backends.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde_json::{Map, Value};

use crate::core::backend::{CommandOutput, CommandRunner};
use crate::core::validation::{is_cerbos_name, parse_prefix, safe_name, safe_query};
use crate::models::{CatalogItem, ManagedService, ServiceAction};

/// Searches `PATH` entries joined with `/brew` followed by `fallback_paths` for a working Homebrew binary.
/// Verifies each candidate begins with `/`, exists as a regular file, and returns a valid prefix from `brew --prefix`.
pub fn locate_brew(runner: &dyn CommandRunner, fallback_paths: &[&str]) -> Option<String> {
    let mut candidates: Vec<String> = std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .filter(|entry| !entry.is_empty())
        .map(|entry| format!("{}/brew", entry.trim_end_matches('/')))
        .collect();

    for &fb in fallback_paths {
        candidates.push(fb.to_string());
    }

    let mut seen = HashSet::new();
    for path in candidates {
        if !path.starts_with('/') || !seen.insert(path.clone()) {
            continue;
        }
        if !Path::new(&path).is_file() {
            continue;
        }
        let out = runner.run(&path, &["--prefix"]);
        if out.succeeded() && parse_prefix(&out.stdout).is_some() {
            return Some(path);
        }
    }

    None
}

/// Builds Homebrew CLI arguments for a single `ServiceAction` on `service_name`.
pub fn service_arguments(action: ServiceAction, service_name: &str) -> Vec<String> {
    match action {
        ServiceAction::Uninstall => vec![
            "uninstall".to_string(),
            "--formula".to_string(),
            service_name.to_string(),
        ],
        ServiceAction::Run => vec![
            "services".to_string(),
            "run".to_string(),
            service_name.to_string(),
        ],
        ServiceAction::Start => vec![
            "services".to_string(),
            "start".to_string(),
            service_name.to_string(),
        ],
        ServiceAction::Stop => vec![
            "services".to_string(),
            "stop".to_string(),
            service_name.to_string(),
        ],
        ServiceAction::Restart | ServiceAction::EnableAtLogin => vec![
            "services".to_string(),
            "restart".to_string(),
            service_name.to_string(),
        ],
        ServiceAction::DisableAtLogin => vec![
            "services".to_string(),
            "stop".to_string(),
            service_name.to_string(),
        ],
    }
}

/// Computes the sequence of Homebrew CLI commands needed to enable or disable login startup.
/// Returns `None` when disabling login start while `running` state is unknown (`None`),
/// preventing accidental stoppage or unintended startup of an indeterminate service.
pub fn login_arguments(
    enabled: bool,
    running: Option<bool>,
    service_name: &str,
) -> Option<Vec<Vec<String>>> {
    if enabled {
        return Some(vec![vec![
            "services".to_string(),
            "restart".to_string(),
            service_name.to_string(),
        ]]);
    }

    match running {
        Some(true) => Some(vec![
            vec![
                "services".to_string(),
                "stop".to_string(),
                service_name.to_string(),
            ],
            vec![
                "services".to_string(),
                "run".to_string(),
                service_name.to_string(),
            ],
        ]),
        Some(false) => Some(vec![vec![
            "services".to_string(),
            "stop".to_string(),
            service_name.to_string(),
        ]]),
        None => None,
    }
}

/// Parses a JSON array of objects OR a single JSON object wrapped in a `Vec`.
/// Returns `None` if `text` is invalid JSON or any element is not a JSON object.
pub fn parse_json_rows(text: &str) -> Option<Vec<Map<String, Value>>> {
    let parsed: Value = serde_json::from_str(text).ok()?;
    match parsed {
        Value::Array(items) => {
            let mut rows = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::Object(map) => rows.push(map),
                    _ => return None,
                }
            }
            Some(rows)
        }
        Value::Object(map) => Some(vec![map]),
        _ => None,
    }
}

fn extract_str<'a>(
    extra: &'a Map<String, Value>,
    row: &'a Map<String, Value>,
    key: &str,
) -> Option<String> {
    extra
        .get(key)
        .and_then(Value::as_str)
        .or_else(|| row.get(key).and_then(Value::as_str))
        .map(ToString::to_string)
}

fn extract_bool(extra: &Map<String, Value>, row: &Map<String, Value>, key: &str) -> Option<bool> {
    extra
        .get(key)
        .and_then(Value::as_bool)
        .or_else(|| row.get(key).and_then(Value::as_bool))
}

fn extract_u32(extra: &Map<String, Value>, row: &Map<String, Value>, key: &str) -> Option<u32> {
    extra
        .get(key)
        .and_then(Value::as_u64)
        .or_else(|| row.get(key).and_then(Value::as_u64))
        .and_then(|v| u32::try_from(v).ok())
}

/// Merges a `brew services list --json` row with an optional `brew services info --json` object (`extra`).
/// Excludes root-owned services (`user == Some("root")`).
pub fn build_managed_service(
    name: &str,
    row: &Map<String, Value>,
    extra: &Map<String, Value>,
) -> Option<ManagedService> {
    let user = extract_str(extra, row, "user");
    if user.as_deref() == Some("root") {
        return None;
    }

    let running = extract_bool(extra, row, "running");
    let registered = extract_bool(extra, row, "registered");
    let pid = extract_u32(extra, row, "pid");
    let raw_status =
        extract_str(extra, row, "status").unwrap_or_else(|| "unknown".to_string());

    let mut notes: Vec<&str> = Vec::new();
    if running.is_none() {
        notes.push("running unknown");
    }
    if registered.is_none() {
        notes.push("registration unknown");
    }
    if running == Some(true) {
        notes.push("readiness not checked");
    }

    let status = if notes.is_empty() {
        raw_status
    } else {
        format!("{} ({})", raw_status, notes.join("; "))
    };

    let log_path = extract_str(extra, row, "log_path");
    let error_log_path = extract_str(extra, row, "error_log_path");

    Some(ManagedService {
        id: name.to_string(),
        name: name.to_string(),
        status,
        running,
        registered,
        pid,
        user,
        log_path,
        error_log_path,
    })
}

/// Parses `brew search --formula` output tokens into deduplicated `CatalogItem`s filtered by `safe_name`.
pub fn parse_search_results(stdout: &str) -> Vec<CatalogItem> {
    let mut seen = HashSet::new();
    let mut results = Vec::new();

    for token in stdout.split_whitespace() {
        if safe_name(token) && seen.insert(token.to_string()) {
            results.push(CatalogItem {
                id: token.to_string(),
                name: token.to_string(),
                description: "Homebrew formula".to_string(),
                formula: token.to_string(),
                note: Some("This formula may not provide a Homebrew service.".to_string()),
            });
        }
    }

    results
}

/// Queries `brew --prefix`, `brew services list --json`, and `brew services info --all --json`
/// (falling back to 50-item batches if `--all` fails). Returns `(prefix, Result<(services, message), error>)`.
pub fn refresh_brew_services(
    runner: &dyn CommandRunner,
    brew_path: &str,
) -> (Option<String>, Result<(Vec<ManagedService>, String), String>) {
    let prefix_out = runner.run(brew_path, &["--prefix"]);
    let prefix = if prefix_out.succeeded() {
        parse_prefix(&prefix_out.stdout)
    } else {
        None
    };

    let list_out = runner.run(brew_path, &["services", "list", "--json"]);
    if !list_out.succeeded() {
        return (
            prefix,
            Err(list_out.failure_message("Could not load Homebrew services")),
        );
    }

    let Some(rows) = parse_json_rows(&list_out.stdout) else {
        return (
            prefix,
            Err("Homebrew returned an unrecognized services list.".to_string()),
        );
    };

    let names: Vec<String> = rows
        .iter()
        .filter_map(|r| r.get("name").and_then(Value::as_str))
        .filter(|name| safe_name(name))
        .map(ToString::to_string)
        .collect();

    let mut info_rows: Option<Vec<Map<String, Value>>> = if names.is_empty() {
        Some(Vec::new())
    } else {
        let info_out = runner.run(brew_path, &["services", "info", "--all", "--json"]);
        if info_out.succeeded() {
            parse_json_rows(&info_out.stdout)
        } else {
            None
        }
    };

    let used_fallback = info_rows.is_none() && !names.is_empty();
    if used_fallback {
        let mut fallback = Vec::new();
        for chunk in names.chunks(50) {
            let mut args = vec!["services", "info", "--json"];
            args.extend(chunk.iter().map(String::as_str));
            let batch_out = runner.run(brew_path, &args);
            if batch_out.succeeded() {
                if let Some(batch_rows) = parse_json_rows(&batch_out.stdout) {
                    fallback.extend(batch_rows);
                }
            }
        }
        info_rows = Some(fallback);
    }

    let mut details: HashMap<String, Map<String, Value>> = HashMap::new();
    for info_row in info_rows.unwrap_or_default() {
        if let Some(name) = info_row
            .get("name")
            .and_then(Value::as_str)
            .map(ToString::to_string)
        {
            details.insert(name, info_row);
        }
    }

    let empty_map = Map::new();
    let mut seen = HashSet::new();
    let mut services: Vec<ManagedService> = rows
        .iter()
        .filter_map(|row| {
            let name = row.get("name").and_then(Value::as_str)?;
            if !safe_name(name) || !seen.insert(name.to_string()) {
                return None;
            }
            let extra = details.get(name).unwrap_or(&empty_map);
            build_managed_service(name, row, extra)
        })
        .collect();

    services.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });

    let fallback_note = if used_fallback {
        " Bulk service details unavailable; using per-batch details or list data where available."
    } else {
        ""
    };

    let message = format!(
        "Refreshed current-user Homebrew services. Root services and readiness are not checked.{fallback_note}"
    );

    (prefix, Ok((services, message)))
}

/// Executes a `ServiceAction` against `service` using `brew_path`, enforcing safety checks and
/// login-registration state preconditions (`EnableAtLogin` / `DisableAtLogin`).
pub fn perform_brew_service_action(
    runner: &dyn CommandRunner,
    brew_path: &str,
    service: &ManagedService,
    action: ServiceAction,
) -> Result<String, String> {
    if !safe_name(&service.name) {
        return Err("Invalid service name.".to_string());
    }

    let commands: Vec<Vec<String>> =
        if matches!(action, ServiceAction::EnableAtLogin | ServiceAction::DisableAtLogin) {
            let enabling = action == ServiceAction::EnableAtLogin;
            let Some(registered) = service.registered else {
                return Err("Login registration is unknown. Refresh before changing it.".to_string());
            };
            if registered == enabling {
                return Err(
                    "Login registration has changed. Refresh before trying again.".to_string(),
                );
            }
            let Some(planned) = login_arguments(enabling, service.running, &service.name) else {
                return Err(
                    "The running state is unknown. Refresh before disabling login start."
                        .to_string(),
                );
            };
            planned
        } else {
            vec![service_arguments(action, &service.name)]
        };

    let mut last_out = CommandOutput {
        stdout: String::new(),
        stderr: String::new(),
        exit_code: None,
        launch_error: true,
    };
    let mut completed_commands = 0usize;

    for cmd in &commands {
        let arg_refs: Vec<&str> = cmd.iter().map(String::as_str).collect();
        last_out = runner.run(brew_path, &arg_refs);
        if !last_out.succeeded() {
            break;
        }
        completed_commands += 1;
    }

    if last_out.succeeded() {
        let description = match action {
            ServiceAction::EnableAtLogin => "enabled login start for",
            ServiceAction::DisableAtLogin => "disabled login start for",
            ServiceAction::Run => "run for",
            ServiceAction::Start => "start for",
            ServiceAction::Stop => "stop for",
            ServiceAction::Restart => "restart for",
            ServiceAction::Uninstall => "uninstall for",
        };
        Ok(format!("Homebrew {description} {}.", service.name))
    } else {
        let description = match action {
            ServiceAction::EnableAtLogin => "enable login start for".to_string(),
            ServiceAction::DisableAtLogin => "disable login start for".to_string(),
            other => other.label().to_string(),
        };
        let partial_failure =
            if action == ServiceAction::DisableAtLogin && completed_commands > 0 {
                " The service was unregistered but could not be started without login registration."
            } else {
                ""
            };
        Err(format!(
            "{}{}",
            last_out.failure_message(&format!("Homebrew could not {description} {}", service.name)),
            partial_failure
        ))
    }
}

/// Validates `formula` (`safe_name` and not Cerbos) and runs `brew install --formula <formula>`.
pub fn install_brew_formula(
    runner: &dyn CommandRunner,
    brew_path: &str,
    formula: &str,
) -> Result<String, String> {
    if !safe_name(formula) {
        return Err("Invalid formula name.".to_string());
    }
    if is_cerbos_name(formula) {
        return Err(
            "Cerbos requires explicit confirmation of the official cerbos/tap/cerbos source."
                .to_string(),
        );
    }

    let out = runner.run(brew_path, &["install", "--formula", formula]);
    if out.succeeded() {
        Ok(format!("Homebrew installed {formula}."))
    } else {
        Err(out.failure_message(&format!("Homebrew could not install {formula}")))
    }
}

/// Validates `query` (`safe_query`) and runs `brew search --formula <query>`,
/// treating `"No formulae or casks found for"` as an empty result list rather than an error.
pub fn search_brew_formulae(
    runner: &dyn CommandRunner,
    brew_path: &str,
    query: &str,
) -> Result<Vec<CatalogItem>, String> {
    let trimmed = query.trim();
    if !safe_query(trimmed) {
        return Err(
            "Enter 2 to 80 characters using letters, numbers, and formula characters (@, ., _, +, -) only."
                .to_string(),
        );
    }

    let out = runner.run(brew_path, &["search", "--formula", trimmed]);
    if out.succeeded()
        || out.stderr.contains("No formulae or casks found for")
        || out.stdout.contains("No formulae or casks found for")
    {
        Ok(parse_search_results(&out.stdout))
    } else {
        Err(out.failure_message("Homebrew formula search failed"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::sync::Mutex;

    struct MockRunner {
        calls: Mutex<Vec<(String, Vec<String>)>>,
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
            self.calls.lock().unwrap().clone()
        }
    }

    impl CommandRunner for MockRunner {
        fn run(&self, executable: &str, args: &[&str]) -> CommandOutput {
            self.calls.lock().unwrap().push((
                executable.to_string(),
                args.iter().map(|s| (*s).to_string()).collect(),
            ));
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

    fn err_output(code: i32, stderr: &str) -> CommandOutput {
        CommandOutput {
            stdout: String::new(),
            stderr: stderr.to_string(),
            exit_code: Some(code),
            launch_error: false,
        }
    }

    #[test]
    fn locate_brew_finds_working_fallback_binary() {
        let dir = tempfile::tempdir().expect("tempdir");
        let fake_brew = dir.path().join("brew");
        File::create(&fake_brew).expect("create fake brew");
        let fake_brew_str = fake_brew.to_str().unwrap().to_string();
        let expected_exec = fake_brew_str.clone();

        let runner = MockRunner::new(move |exe, args| {
            if exe == expected_exec && args == ["--prefix"] {
                ok_output("/opt/homebrew\n")
            } else {
                err_output(1, "failed")
            }
        });

        let found = locate_brew(&runner, &[&fake_brew_str]);
        assert_eq!(found, Some(fake_brew_str));
    }

    #[test]
    fn service_and_login_arguments_follow_homebrew_semantics() {
        assert_eq!(
            service_arguments(ServiceAction::Uninstall, "homebrew/core/postgresql@17"),
            vec!["uninstall", "--formula", "homebrew/core/postgresql@17"]
        );
        assert_eq!(
            service_arguments(ServiceAction::Run, "redis"),
            vec!["services", "run", "redis"]
        );
        assert_eq!(
            service_arguments(ServiceAction::Start, "redis"),
            vec!["services", "start", "redis"]
        );
        assert_eq!(
            service_arguments(ServiceAction::Stop, "redis"),
            vec!["services", "stop", "redis"]
        );
        assert_eq!(
            service_arguments(ServiceAction::Restart, "redis"),
            vec!["services", "restart", "redis"]
        );
        assert_eq!(
            service_arguments(ServiceAction::EnableAtLogin, "redis"),
            vec!["services", "restart", "redis"]
        );
        assert_eq!(
            service_arguments(ServiceAction::DisableAtLogin, "redis"),
            vec!["services", "stop", "redis"]
        );

        assert_eq!(
            login_arguments(true, Some(false), "redis"),
            Some(vec![vec![
                "services".to_string(),
                "restart".to_string(),
                "redis".to_string()
            ]])
        );
        assert_eq!(
            login_arguments(false, Some(true), "redis"),
            Some(vec![
                vec![
                    "services".to_string(),
                    "stop".to_string(),
                    "redis".to_string()
                ],
                vec![
                    "services".to_string(),
                    "run".to_string(),
                    "redis".to_string()
                ]
            ])
        );
        assert_eq!(
            login_arguments(false, Some(false), "redis"),
            Some(vec![vec![
                "services".to_string(),
                "stop".to_string(),
                "redis".to_string()
            ]])
        );
        assert_eq!(login_arguments(false, None, "redis"), None);
    }

    #[test]
    fn parse_json_rows_handles_array_single_object_and_invalid_json() {
        assert_eq!(parse_json_rows(r#"[{"name":"redis"}]"#).unwrap().len(), 1);
        assert_eq!(parse_json_rows(r#"{"name":"redis"}"#).unwrap().len(), 1);
        assert!(parse_json_rows("not json").is_none());
        assert!(parse_json_rows(r#""just a string""#).is_none());
        assert!(parse_json_rows(r#"[1, 2, 3]"#).is_none());
    }

    #[test]
    fn build_managed_service_merges_fields_and_excludes_root() {
        let row = &parse_json_rows(
            r#"[{"name":"redis","status":"started","user":"alice","log_path":"/old/out"}]"#,
        )
        .unwrap()[0];
        let extra = &parse_json_rows(
            r#"[{"name":"redis","status":"started","running":true,"registered":false,"pid":4242,"user":"alice","log_path":"/new/out","error_log_path":"/new/err"}]"#,
        )
        .unwrap()[0];

        let svc = build_managed_service("redis", row, extra).expect("service");
        assert_eq!(svc.running, Some(true));
        assert_eq!(svc.registered, Some(false));
        assert_eq!(svc.pid, Some(4242));
        assert_eq!(svc.user.as_deref(), Some("alice"));
        assert_eq!(svc.log_path.as_deref(), Some("/new/out"));
        assert_eq!(svc.error_log_path.as_deref(), Some("/new/err"));
        assert!(svc.status.contains("readiness not checked"));

        // Unknown running & registered notes
        let empty = Map::new();
        let minimal = &parse_json_rows(r#"[{"name":"redis","status":"started"}]"#).unwrap()[0];
        let unknown_svc = build_managed_service("redis", minimal, &empty).expect("service");
        assert!(unknown_svc.status.contains("running unknown"));
        assert!(unknown_svc.status.contains("registration unknown"));

        // Root service excluded from either row or extra
        let root_row = &parse_json_rows(r#"[{"name":"redis","user":"root"}]"#).unwrap()[0];
        assert!(build_managed_service("redis", root_row, &empty).is_none());
        assert!(build_managed_service("redis", &empty, root_row).is_none());
    }

    #[test]
    fn parse_search_results_deduplicates_and_filters_unsafe_tokens() {
        let results = parse_search_results(
            "redis\nredis@6.2 redis ✔\nhomebrew/core/postgresql@17\n--help ../unsafe bad;cmd",
        );
        let formulae: Vec<&str> = results.iter().map(|i| i.formula.as_str()).collect();
        assert_eq!(
            formulae,
            vec!["redis", "redis@6.2", "homebrew/core/postgresql@17"]
        );
        assert!(results
            .iter()
            .all(|i| i.note.as_deref().unwrap().contains("may not provide")));
    }

    #[test]
    fn refresh_brew_services_uses_batch_fallback_when_info_all_fails() {
        let runner = MockRunner::new(|_, args| match args {
            ["--prefix"] => ok_output("/opt/homebrew\n"),
            ["services", "list", "--json"] => ok_output(
                r#"[{"name":"redis","status":"started","user":"alice"},{"name":"mysql","status":"none","user":"alice"},{"name":"rootonly","status":"started","user":"root"}]"#,
            ),
            ["services", "info", "--all", "--json"] => err_output(1, "unsupported"),
            ["services", "info", "--json", "redis", "mysql", "rootonly"] => ok_output(
                r#"[{"name":"redis","status":"started","running":true,"registered":true,"pid":101,"user":"alice"},{"name":"mysql","status":"none","running":false,"registered":false,"user":"alice"}]"#,
            ),
            _ => err_output(1, "unexpected"),
        });

        let (prefix, res) = refresh_brew_services(&runner, "/opt/homebrew/bin/brew");
        assert_eq!(prefix.as_deref(), Some("/opt/homebrew"));
        let (services, msg) = res.expect("refresh ok");
        assert!(msg.contains("Bulk service details unavailable"));
        assert_eq!(services.len(), 2);
        // Sorted alphabetically: mysql, then redis
        assert_eq!(services[0].name, "mysql");
        assert_eq!(services[1].name, "redis");
        assert_eq!(services[1].pid, Some(101));
    }

    #[test]
    fn perform_brew_service_action_handles_disable_at_login_partial_failure() {
        let svc = ManagedService {
            id: "redis".to_string(),
            name: "redis".to_string(),
            status: "started".to_string(),
            running: Some(true),
            registered: Some(true),
            pid: Some(99),
            user: Some("alice".to_string()),
            log_path: None,
            error_log_path: None,
        };

        // First command (`services stop redis`) succeeds, second (`services run redis`) fails
        let runner = MockRunner::new(|_, args| match args {
            ["services", "stop", "redis"] => ok_output("Stopped"),
            ["services", "run", "redis"] => err_output(1, "boom"),
            _ => err_output(1, "unexpected"),
        });

        let err = perform_brew_service_action(
            &runner,
            "/opt/homebrew/bin/brew",
            &svc,
            ServiceAction::DisableAtLogin,
        )
        .expect_err("should fail on second step");

        assert!(err.contains(
            " The service was unregistered but could not be started without login registration."
        ));
        assert!(!err.contains("boom")); // raw stderr withheld
        assert_eq!(runner.recorded_calls().len(), 2);
    }

    #[test]
    fn perform_brew_service_action_validates_preconditions() {
        let runner = MockRunner::new(|_, _| ok_output(""));

        let mut svc = ManagedService {
            id: "redis".to_string(),
            name: "redis".to_string(),
            status: "unknown".to_string(),
            running: None,
            registered: None,
            pid: None,
            user: None,
            log_path: None,
            error_log_path: None,
        };

        // Unknown registration rejected
        assert!(perform_brew_service_action(
            &runner,
            "/opt/homebrew/bin/brew",
            &svc,
            ServiceAction::EnableAtLogin
        )
        .unwrap_err()
        .contains("Login registration is unknown"));

        // Already matching registration rejected
        svc.registered = Some(true);
        assert!(perform_brew_service_action(
            &runner,
            "/opt/homebrew/bin/brew",
            &svc,
            ServiceAction::EnableAtLogin
        )
        .unwrap_err()
        .contains("Login registration has changed"));

        // Unknown running state rejected on DisableAtLogin
        assert!(perform_brew_service_action(
            &runner,
            "/opt/homebrew/bin/brew",
            &svc,
            ServiceAction::DisableAtLogin
        )
        .unwrap_err()
        .contains("The running state is unknown"));
    }

    #[test]
    fn install_and_search_brew_formulae_enforce_safety_and_handle_empty_search() {
        let runner = MockRunner::new(|_, args| match args {
            ["install", "--formula", "redis"] => ok_output("Installed"),
            ["search", "--formula", "zzzzzz"] => {
                err_output(1, "Error: No formulae or casks found for \"zzzzzz\".")
            }
            ["search", "--formula", "redis"] => ok_output("redis\nredis@6.2\n"),
            _ => err_output(1, "failed"),
        });

        // Cerbos rejected on standard formula install path
        assert!(install_brew_formula(&runner, "/opt/homebrew/bin/brew", "cerbos").is_err());
        assert!(
            install_brew_formula(&runner, "/opt/homebrew/bin/brew", "cerbos/tap/cerbos").is_err()
        );
        // Unsafe name rejected
        assert!(install_brew_formula(&runner, "/opt/homebrew/bin/brew", "--evil").is_err());

        // Valid formula succeeds
        assert!(install_brew_formula(&runner, "/opt/homebrew/bin/brew", "redis").is_ok());

        // No matches returns empty Vec, not Err
        let empty =
            search_brew_formulae(&runner, "/opt/homebrew/bin/brew", "zzzzzz").expect("empty ok");
        assert!(empty.is_empty());

        // Valid search returns parsed items
        let found =
            search_brew_formulae(&runner, "/opt/homebrew/bin/brew", "redis").expect("found ok");
        assert_eq!(found.len(), 2);

        // Short / invalid query rejected
        assert!(search_brew_formulae(&runner, "/opt/homebrew/bin/brew", "a").is_err());
        assert!(search_brew_formulae(&runner, "/opt/homebrew/bin/brew", "tap/name").is_err());
    }
}
