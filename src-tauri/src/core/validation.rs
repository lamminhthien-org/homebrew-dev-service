//! Package/service name validation and prefix symlink containment checks.

use std::fs;
use std::path::{Path, PathBuf};

/// Checks if a string represents an absolute path on either Unix (`/foo`) or Windows (`C:\foo`, `C:/foo`, `\\server\share`).
/// Works identically regardless of the host OS so cross-platform path validation tests succeed everywhere.
pub fn is_abs_path_str(p: &str) -> bool {
    if p.is_empty() {
        return false;
    }
    if p.starts_with('/') {
        return true;
    }
    let bytes = p.as_bytes();
    // Windows drive letter path: e.g. `C:\` or `C:/`
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }
    // Windows UNC path: e.g. `\\server\share`
    if bytes.len() >= 2 && bytes[0] == b'\\' && bytes[1] == b'\\' {
        return true;
    }
    Path::new(p).is_absolute()
}

/// Validates a formula, bucket/package, or service identifier.
/// Splits `name` by `'/'` keeping empty parts. Must have 1..=3 parts.
/// Every part must be non-empty, not `"."` or `".."`, start with an ASCII alphanumeric character,
/// and contain only ASCII characters in `a-zA-Z0-9@._+-`.
pub fn safe_name(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    let parts: Vec<&str> = name.split('/').collect();
    if parts.is_empty() || parts.len() > 3 {
        return false;
    }
    parts.into_iter().all(|part| {
        if part.is_empty() || part == "." || part == ".." {
            return false;
        }
        let mut chars = part.chars();
        let Some(first) = chars.next() else {
            return false;
        };
        if !first.is_ascii_alphanumeric() {
            return false;
        }
        part.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '@' | '.' | '_' | '+' | '-')
        })
    })
}

/// Validates a package search query: length 2..=80, no `'/'`, and satisfies `safe_name`.
pub fn safe_query(query: &str) -> bool {
    query.len() >= 2 && query.len() <= 80 && !query.contains('/') && safe_name(query)
}

/// Trims whitespace from `text`, rejects empty strings or strings containing `\n`, `\r`, or `\0`,
/// and ensures the resulting path is an absolute path (`is_abs_path_str`).
pub fn parse_prefix(text: &str) -> Option<String> {
    let val = text.trim();
    if val.is_empty() || val.contains('\n') || val.contains('\r') || val.contains('\0') {
        return None;
    }
    if !is_abs_path_str(val) {
        return None;
    }
    Some(val.to_string())
}

/// Returns `true` if the last `'/'`-separated segment lowercased equals `"cerbos"`.
pub fn is_cerbos_name(s: &str) -> bool {
    s.rsplit('/')
        .next()
        .map(|seg| seg.eq_ignore_ascii_case("cerbos"))
        .unwrap_or(false)
}

fn is_filesystem_root(path: &Path) -> bool {
    path.parent().is_none() || path == Path::new("/")
}

/// Canonicalizes `prefix`, verifies it is not the filesystem root (`/`), and searches
/// `relative_candidates` in order for an existing regular executable file whose canonical path
/// remains strictly inside the canonical prefix (rejecting symlinks pointing outside `prefix`).
pub fn resolve_binary_in_prefix(
    prefix: &str,
    relative_candidates: &[&str],
) -> Result<PathBuf, String> {
    let Some(clean_prefix) = parse_prefix(prefix) else {
        return Err("The package manager prefix is invalid.".to_string());
    };

    let canonical_root = fs::canonicalize(&clean_prefix)
        .map_err(|_| "The package manager prefix does not exist or cannot be accessed.".to_string())?;

    if !canonical_root.is_dir() || is_filesystem_root(&canonical_root) {
        return Err("The package manager prefix cannot be the filesystem root.".to_string());
    }

    for rel in relative_candidates {
        if rel.is_empty() || rel.contains('\0') || is_abs_path_str(rel) {
            continue;
        }
        let candidate = canonical_root.join(rel);
        let Ok(resolved) = fs::canonicalize(&candidate) else {
            continue;
        };
        // Reject symlinks or traversals that resolve outside canonical_root or equal canonical_root itself.
        if resolved == canonical_root || !resolved.starts_with(&canonical_root) {
            continue;
        }
        let Ok(metadata) = fs::metadata(&resolved) else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                continue;
            }
        }
        return Ok(resolved);
    }

    Err("An executable binary was not found inside the package manager prefix.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    #[test]
    fn safe_name_accepts_valid_formulae_and_taps() {
        assert!(safe_name("redis"));
        assert!(safe_name("postgresql@17"));
        assert!(safe_name("homebrew/core/postgresql@17"));
        assert!(safe_name("cerbos/tap/cerbos"));
        assert!(safe_name("a1_2.3+4-5@6"));
        assert!(safe_name("extras/redis"));
    }

    #[test]
    fn safe_name_rejects_unsafe_or_malformed_inputs() {
        assert!(!safe_name(""));
        assert!(!safe_name("/redis"));
        assert!(!safe_name("redis/"));
        assert!(!safe_name("homebrew//redis"));
        assert!(!safe_name("a/b/c/d"));
        assert!(!safe_name("."));
        assert!(!safe_name(".."));
        assert!(!safe_name("../redis"));
        assert!(!safe_name("homebrew/../redis"));
        assert!(!safe_name("-flag"));
        assert!(!safe_name("--help"));
        assert!(!safe_name(".hidden"));
        assert!(!safe_name("@at"));
        assert!(!safe_name("bad;command"));
        assert!(!safe_name("bad space"));
        assert!(!safe_name("nonascii✔"));
    }

    #[test]
    fn safe_query_enforces_length_and_no_slashes() {
        assert!(safe_query("pg"));
        assert!(safe_query("postgresql@17"));
        assert!(safe_query(&"a".repeat(80)));

        assert!(!safe_query("a"));
        assert!(!safe_query(&"a".repeat(81)));
        assert!(!safe_query("homebrew/core"));
        assert!(!safe_query("--flag"));
        assert!(!safe_query("re dis"));
    }

    #[test]
    fn is_abs_path_str_handles_unix_and_windows_paths() {
        assert!(is_abs_path_str("/opt/homebrew"));
        assert!(is_abs_path_str("/home/linuxbrew/.linuxbrew"));
        assert!(is_abs_path_str(r"C:\Users\dev\scoop"));
        assert!(is_abs_path_str("D:/scoop"));
        assert!(is_abs_path_str(r"\\server\share\scoop"));

        assert!(!is_abs_path_str(""));
        assert!(!is_abs_path_str("relative/path"));
        assert!(!is_abs_path_str("./opt/homebrew"));
        assert!(!is_abs_path_str("C:relative"));
    }

    #[test]
    fn parse_prefix_trims_and_rejects_invalid_strings() {
        assert_eq!(
            parse_prefix("  /opt/homebrew \n"),
            Some("/opt/homebrew".to_string())
        );
        assert_eq!(
            parse_prefix("  C:\\Users\\alice\\scoop\r\n"),
            Some("C:\\Users\\alice\\scoop".to_string())
        );
        assert_eq!(parse_prefix(""), None);
        assert_eq!(parse_prefix("   "), None);
        assert_eq!(parse_prefix("relative/prefix"), None);
        assert_eq!(parse_prefix("/opt/home\nbrew"), None);
        assert_eq!(parse_prefix("/opt/home\rbrew"), None);
        assert_eq!(parse_prefix("/opt/home\0brew"), None);
    }

    #[test]
    fn is_cerbos_name_detects_plain_and_tapped_identifiers() {
        assert!(is_cerbos_name("cerbos"));
        assert!(is_cerbos_name("Cerbos"));
        assert!(is_cerbos_name("cerbos/tap/cerbos"));
        assert!(is_cerbos_name("CERBOS/TAP/CERBOS"));
        assert!(is_cerbos_name("custom/cerbos"));

        assert!(!is_cerbos_name(""));
        assert!(!is_cerbos_name("redis"));
        assert!(!is_cerbos_name("cerbos-cli"));
        assert!(!is_cerbos_name("cerbos/tap/other"));
    }

    #[test]
    fn resolve_binary_in_prefix_validates_containment_and_permissions() {
        let dir = tempfile::tempdir().expect("tempdir");
        let bin_dir = dir.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin");

        let exe_path = bin_dir.join("temporal");
        let mut file = File::create(&exe_path).expect("create binary");
        writeln!(file, "#!/bin/sh\nexit 0").expect("write");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Non-executable file should be rejected on Unix
            fs::set_permissions(&exe_path, fs::Permissions::from_mode(0o644)).expect("chmod 644");
            assert!(resolve_binary_in_prefix(
                dir.path().to_str().unwrap(),
                &["bin/temporal"]
            )
            .is_err());

            // Executable file inside prefix succeeds
            fs::set_permissions(&exe_path, fs::Permissions::from_mode(0o755)).expect("chmod 755");
        }

        let resolved = resolve_binary_in_prefix(
            dir.path().to_str().unwrap(),
            &["bin/missing", "bin/temporal"],
        )
        .expect("should resolve inside prefix");
        assert_eq!(resolved, fs::canonicalize(&exe_path).unwrap());

        // Root prefix `/` must be rejected
        assert!(resolve_binary_in_prefix("/", &["bin/ls", "bin/sh"]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn resolve_binary_in_prefix_rejects_symlink_outside_prefix() {
        let prefix_dir = tempfile::tempdir().expect("prefix tempdir");
        let outside_dir = tempfile::tempdir().expect("outside tempdir");

        let outside_exe = outside_dir.path().join("outside-bin");
        File::create(&outside_exe).expect("create outside");
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&outside_exe, fs::Permissions::from_mode(0o755)).expect("chmod");
        }

        let bin_dir = prefix_dir.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin");
        let link_path = bin_dir.join("temporal");
        std::os::unix::fs::symlink(&outside_exe, &link_path).expect("symlink");

        let res = resolve_binary_in_prefix(
            prefix_dir.path().to_str().unwrap(),
            &["bin/temporal"],
        );
        assert!(res.is_err());
    }
}
