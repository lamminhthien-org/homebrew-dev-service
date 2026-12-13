//! Service configuration candidate inspector and PID listening socket detector.

use std::fs;
use std::path::{Path, PathBuf};

use crate::core::validation::parse_prefix;
use crate::models::OsPlatform;

const UNKNOWN_PACKAGE_MESSAGE: &str = "Service details are unknown for this package.";

/// Joins a prefix string and relative path cleanly while preserving the prefix's path separator style
/// (so Windows Scoop paths like `C:\Users\dev\scoop` also format cleanly in cross-platform unit tests).
fn join_prefix_path(prefix: &str, relative: &str) -> String {
    let uses_backslash = prefix.contains('\\') && !prefix.starts_with('/');
    if uses_backslash {
        let trimmed = prefix.trim_end_matches(['\\', '/']);
        let rel = relative.replace('/', "\\");
        format!("{trimmed}\\{rel}")
    } else {
        PathBuf::from(prefix)
            .join(relative)
            .to_string_lossy()
            .into_owned()
    }
}

/// Inspects a managed service by package/formula name, optional manager prefix, target OS, and optional PID.
/// Never reads configuration file contents (preventing secret leakage); only checks candidate file existence.
pub fn inspect_service(
    name: &str,
    prefix: Option<&str>,
    os: OsPlatform,
    pid: Option<u32>,
) -> Vec<String> {
    let formula = name
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();

    let parts: Vec<&str> = formula.split('@').collect();
    let base = parts.first().copied().unwrap_or("");
    let has_valid_version = match parts.as_slice() {
        [_] => true,
        [_, ver] => {
            !ver.is_empty()
                && ver
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == '.')
        }
        _ => false,
    };

    if base.is_empty() || !has_valid_version {
        return vec![UNKNOWN_PACKAGE_MESSAGE.to_string()];
    }

    let mut details: Vec<String>;
    let config_paths: Vec<String>;

    match base {
        "postgresql" | "postgres" => {
            config_paths = match os {
                OsPlatform::Macos | OsPlatform::Linux => {
                    if parts.len() == 2 && base == "postgresql" {
                        vec![format!("var/{formula}/postgresql.conf")]
                    } else {
                        vec![
                            "var/postgres/postgresql.conf".to_string(),
                            "var/postgresql/postgresql.conf".to_string(),
                        ]
                    }
                }
                OsPlatform::Windows => vec![
                    "persist/postgresql/data/postgresql.conf".to_string(),
                    "apps/postgresql/current/data/postgresql.conf".to_string(),
                ],
            };
            details = vec![
                "Common default port: 5432 (not verified; the running port is unknown).".to_string(),
                "Credentials: PostgreSQL roles and authentication are installation-specific. Try `psql -d postgres -c '\\du'` to list roles if you can connect; passwords cannot be recovered from password hashes.".to_string(),
                "Documentation: https://www.postgresql.org/docs/current/runtime-config-connection.html".to_string(),
            ];
        }
        "mysql" => {
            config_paths = match os {
                OsPlatform::Macos | OsPlatform::Linux => vec![
                    "etc/my.cnf".to_string(),
                    "etc/mysql/my.cnf".to_string(),
                    "etc/my.cnf.d/server.cnf".to_string(),
                ],
                OsPlatform::Windows => vec![
                    "persist/mysql/my.ini".to_string(),
                    "apps/mysql/current/my.ini".to_string(),
                ],
            };
            details = vec![
                "Common default port: 3306 (not verified; the running port is unknown).".to_string(),
                "MySQL and MariaDB can conflict if they use the same port or socket.".to_string(),
                "Credentials: accounts and authentication are installation-specific. An authorized administrator can list accounts with `mysql -u root -p -e 'SELECT User, Host FROM mysql.user;'`; stored password hashes cannot be recovered as passwords.".to_string(),
                "Documentation: https://dev.mysql.com/doc/refman/en/option-files.html".to_string(),
            ];
        }
        "mariadb" => {
            config_paths = match os {
                OsPlatform::Macos | OsPlatform::Linux => vec![
                    "etc/my.cnf".to_string(),
                    "etc/mysql/my.cnf".to_string(),
                    "etc/my.cnf.d/server.cnf".to_string(),
                ],
                OsPlatform::Windows => vec![
                    "persist/mariadb/data/my.ini".to_string(),
                    "persist/mariadb/my.ini".to_string(),
                    "apps/mariadb/current/data/my.ini".to_string(),
                ],
            };
            details = vec![
                "Common default port: 3306 (not verified; the running port is unknown).".to_string(),
                "MySQL and MariaDB can conflict if they use the same port or socket.".to_string(),
                "Credentials: accounts and authentication are installation-specific. An authorized administrator can list accounts with `mysql -u root -p -e 'SELECT User, Host FROM mysql.user;'`; stored password hashes cannot be recovered as passwords.".to_string(),
                "Documentation: https://mariadb.com/kb/en/configuring-mariadb-with-option-files/".to_string(),
            ];
        }
        "redis" => {
            config_paths = match os {
                OsPlatform::Macos | OsPlatform::Linux => vec!["etc/redis.conf".to_string()],
                OsPlatform::Windows => vec![
                    "persist/redis/redis.windows.conf".to_string(),
                    "apps/redis/current/redis.windows.conf".to_string(),
                ],
            };
            details = vec![
                "Common default port: 6379 (not verified; the running port is unknown).".to_string(),
                "Credentials: Redis authentication may be disabled or configured with a password or ACLs. If authorized, `redis-cli ACL USERS` lists ACL usernames; check the active configuration or secret manager for credentials.".to_string(),
                "Documentation: https://redis.io/docs/latest/operate/oss_and_stack/management/config/".to_string(),
            ];
        }
        "kafka" => {
            config_paths = match os {
                OsPlatform::Macos | OsPlatform::Linux => vec![
                    "etc/kafka/server.properties".to_string(),
                    "etc/kafka/kraft/server.properties".to_string(),
                ],
                OsPlatform::Windows => vec![
                    "persist/kafka/config/server.properties".to_string(),
                    "persist/kafka/config/kraft/server.properties".to_string(),
                    "apps/kafka/current/config/server.properties".to_string(),
                ],
            };
            details = vec![
                "Common default broker port: 9092 (not verified; configured listeners are unknown)."
                    .to_string(),
                "Documentation: https://kafka.apache.org/documentation/#brokerconfigs".to_string(),
            ];
        }
        "minio" => {
            config_paths = Vec::new();
            details = vec![
                "Common default API port: 9000 (not verified; the running port is unknown)."
                    .to_string(),
                "Configuration location: unknown; deployment arguments and environment may override settings."
                    .to_string(),
                "Homebrew's minio formula is deprecated; check its current availability and supported alternatives."
                    .to_string(),
                "Documentation: https://min.io/docs/minio/linux/reference/minio-mc-admin.html"
                    .to_string(),
            ];
        }
        "cerbos" => {
            config_paths = Vec::new();
            details = vec![
                "Common default ports: 3592 (HTTP) and 3593 (gRPC), not verified; running ports are unknown."
                    .to_string(),
                "Configuration location: unknown; it depends on how Cerbos is launched."
                    .to_string(),
                "Documentation: https://docs.cerbos.dev/cerbos/latest/configuration/".to_string(),
            ];
        }
        _ => {
            return vec![UNKNOWN_PACKAGE_MESSAGE.to_string()];
        }
    }

    if !config_paths.is_empty() {
        match prefix.and_then(parse_prefix) {
            Some(clean_prefix) => {
                for rel in &config_paths {
                    let full_display = join_prefix_path(&clean_prefix, rel);
                    let fs_path = Path::new(&clean_prefix).join(rel);
                    let exists_as_file = fs::metadata(&fs_path)
                        .map(|m| m.is_file())
                        .unwrap_or(false);
                    if exists_as_file {
                        details.push(format!("Configuration candidate found: {full_display}"));
                    } else {
                        details.push(format!(
                            "Configuration candidate not found or inaccessible: {full_display}"
                        ));
                    }
                }
                details.push(
                    "Candidates may not be active; includes, arguments, environment, or other files can override settings. File contents were not read."
                        .to_string(),
                );
            }
            None => {
                details.push(format!(
                    "Configuration candidates unavailable: {} prefix is unknown.",
                    os.package_manager_name()
                ));
            }
        }
    }

    details.push(listening_sockets_line(pid));
    details
}

/// Reports TCP listening ports observed for `pid` using the cross-platform `listeners` crate.
pub fn listening_sockets_line(pid: Option<u32>) -> String {
    let Some(target_pid) = pid.filter(|&p| p > 0) else {
        return "Listening sockets observed: unknown (no process ID reported).".to_string();
    };

    let Ok(all_listeners) = listeners::get_all() else {
        return "Listening sockets observed: unknown (none found or insufficient permission)."
            .to_string();
    };

    let mut ports: Vec<u16> = all_listeners
        .into_iter()
        .filter(|l| l.process.pid == target_pid)
        .map(|l| l.socket.port())
        .filter(|&port| port > 0)
        .collect();

    ports.sort_unstable();
    ports.dedup();

    if ports.is_empty() {
        "Listening sockets observed: unknown (none found or insufficient permission).".to_string()
    } else {
        let joined = ports
            .into_iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        format!("Listening sockets observed for reported PID (TCP ports): {joined}.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn reports_existing_config_without_reading_secrets() {
        let dir = tempfile::tempdir().expect("tempdir");
        let etc = dir.path().join("etc");
        fs::create_dir_all(&etc).expect("create etc");
        fs::write(
            etc.join("redis.conf"),
            "requirepass ultra-secret-password\nport 6399\n",
        )
        .expect("write secret config");

        let lines = inspect_service(
            "redis",
            Some(dir.path().to_str().unwrap()),
            OsPlatform::Macos,
            None,
        );

        assert!(lines
            .iter()
            .any(|l| l.contains("Configuration candidate found:") && l.contains("redis.conf")));
        assert!(lines
            .iter()
            .any(|l| l.contains("6379") && l.contains("not verified")));
        assert!(lines
            .iter()
            .any(|l| l.contains("File contents were not read.")));
        assert!(lines
            .last()
            .unwrap()
            .contains("Listening sockets observed: unknown (no process ID reported)."));

        let joined = lines.join("\n");
        assert!(!joined.contains("ultra-secret-password"));
        assert!(!joined.contains("6399"));
    }

    #[test]
    fn versioned_postgresql_uses_versioned_data_dir_on_homebrew_and_scoop_paths_on_windows() {
        let mac_lines = inspect_service(
            "homebrew/core/postgresql@17",
            Some("/opt/homebrew"),
            OsPlatform::Macos,
            None,
        );
        assert!(mac_lines
            .iter()
            .any(|l| l.contains("/opt/homebrew/var/postgresql@17/postgresql.conf")));

        let win_lines = inspect_service(
            "postgresql",
            Some(r"C:\Users\dev\scoop"),
            OsPlatform::Windows,
            None,
        );
        assert!(win_lines
            .iter()
            .any(|l| l.contains(r"C:\Users\dev\scoop\persist\postgresql\data\postgresql.conf")));
        assert!(win_lines
            .iter()
            .any(|l| l.contains(r"C:\Users\dev\scoop\apps\postgresql\current\data\postgresql.conf")));
    }

    #[test]
    fn database_services_include_credential_cli_guidance_and_docs() {
        let pg = inspect_service("postgresql@17", Some("/opt/homebrew"), OsPlatform::Linux, None);
        let mysql = inspect_service("mysql", Some("/opt/homebrew"), OsPlatform::Macos, None);
        let mariadb = inspect_service("mariadb", Some(r"C:\scoop"), OsPlatform::Windows, None);
        let redis = inspect_service("redis", Some(r"C:\scoop"), OsPlatform::Windows, None);
        let kafka = inspect_service("kafka", Some(r"C:\scoop"), OsPlatform::Windows, None);
        let minio = inspect_service("minio", Some("/opt/homebrew"), OsPlatform::Macos, None);
        let cerbos = inspect_service("cerbos", Some("/opt/homebrew"), OsPlatform::Macos, None);

        assert!(pg.iter().any(|l| l.contains(r"psql -d postgres -c '\du'")));
        assert!(mysql
            .iter()
            .any(|l| l.contains("mysql -u root -p -e 'SELECT User, Host FROM mysql.user;'")));
        assert!(mariadb
            .iter()
            .any(|l| l.contains("mysql -u root -p -e 'SELECT User, Host FROM mysql.user;'")));
        assert!(redis.iter().any(|l| l.contains("redis-cli ACL USERS")));
        assert!(kafka.iter().any(|l| l.contains("9092")));
        assert!(minio.iter().any(|l| l.contains("9000")));
        assert!(cerbos.iter().any(|l| l.contains("3592") && l.contains("3593")));
    }

    #[test]
    fn rejects_invalid_versions_and_unknown_packages() {
        assert_eq!(
            inspect_service(
                "postgresql@../../etc",
                Some("/opt/homebrew"),
                OsPlatform::Macos,
                None
            ),
            vec!["Service details are unknown for this package.".to_string()]
        );
        assert_eq!(
            inspect_service("postgresql@", Some("/opt/homebrew"), OsPlatform::Macos, None),
            vec!["Service details are unknown for this package.".to_string()]
        );
        assert_eq!(
            inspect_service("unknownpkg", Some("/opt/homebrew"), OsPlatform::Macos, None),
            vec!["Service details are unknown for this package.".to_string()]
        );
    }

    #[test]
    fn handles_missing_prefix_gracefully() {
        let lines = inspect_service("redis", None, OsPlatform::Windows, Some(0));
        assert!(lines
            .iter()
            .any(|l| l.contains("Scoop prefix is unknown.")));
        assert_eq!(
            lines.last().unwrap(),
            "Listening sockets observed: unknown (no process ID reported)."
        );
    }

    #[test]
    fn listening_sockets_line_handles_none_zero_and_active_listener() {
        assert_eq!(
            listening_sockets_line(None),
            "Listening sockets observed: unknown (no process ID reported)."
        );
        assert_eq!(
            listening_sockets_line(Some(0)),
            "Listening sockets observed: unknown (no process ID reported)."
        );

        // Bind a local ephemeral TCP listener in the current test process and check detection.
        // Note: sandboxed test environments may restrict OS socket enumeration; if `listeners::get_all()`
        // can see our own PID, verify the exact format and bound port!
        if let Ok(listener) = TcpListener::bind("127.0.0.1:0") {
            let bound_port = listener.local_addr().unwrap().port();
            let my_pid = std::process::id();
            let line = listening_sockets_line(Some(my_pid));
            if line.contains("TCP ports") {
                assert!(
                    line.contains(&bound_port.to_string()),
                    "expected bound port {bound_port} in '{line}'"
                );
                assert!(line.ends_with('.'));
            } else {
                assert_eq!(
                    line,
                    "Listening sockets observed: unknown (none found or insufficient permission)."
                );
            }
        }
    }
}
