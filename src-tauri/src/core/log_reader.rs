//! Bounded 128 KiB log file reader.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};

use crate::core::validation::is_abs_path_str;
use crate::models::LogEntry;

pub const BYTE_LIMIT: usize = 128 * 1024;

/// Reads up to the trailing `BYTE_LIMIT` (128 KiB) bytes from `log_path` and `error_log_path`.
/// Deduplicates identical non-empty paths into a single `"Output and error"` entry.
pub fn read_logs(log_path: Option<&str>, error_log_path: Option<&str>) -> Vec<LogEntry> {
    let mut paths: Vec<(String, String)> = Vec::new();

    if let Some(p) = log_path {
        if !p.is_empty() {
            paths.push(("Output".to_string(), p.to_string()));
        }
    }

    if let Some(err_p) = error_log_path {
        if !err_p.is_empty() {
            if paths.first().map(|(_, existing)| existing.as_str()) == Some(err_p) {
                paths[0].0 = "Output and error".to_string();
            } else {
                paths.push(("Error".to_string(), err_p.to_string()));
            }
        }
    }

    paths
        .into_iter()
        .map(|(label, path)| read_single_log(label, path))
        .collect()
}

fn read_single_log(label: String, path: String) -> LogEntry {
    let unavailable = |message: &str| LogEntry {
        label: label.clone(),
        path: path.clone(),
        text: message.to_string(),
        truncated: false,
    };

    if !is_abs_path_str(&path) || path.contains('\0') {
        return unavailable("Invalid log path reported.");
    }

    let Ok(metadata) = fs::metadata(&path) else {
        return unavailable("Log file is missing or cannot be read.");
    };

    if !metadata.is_file() {
        return unavailable("The log path is not a regular file.");
    }

    let Ok(mut file) = File::open(&path) else {
        return unavailable("Log file is missing or cannot be read.");
    };

    let size = metadata.len();
    let truncated = size > BYTE_LIMIT as u64;
    let start_offset = size.saturating_sub(BYTE_LIMIT as u64);

    if file.seek(SeekFrom::Start(start_offset)).is_err() {
        return unavailable("The log file could not be read.");
    }

    let mut buffer = Vec::with_capacity(size.min(BYTE_LIMIT as u64) as usize);
    if file
        .take(BYTE_LIMIT as u64)
        .read_to_end(&mut buffer)
        .is_err()
    {
        return unavailable("The log file could not be read.");
    }

    let text = if buffer.is_empty() {
        "The log file is empty.".to_string()
    } else {
        String::from_utf8_lossy(&buffer).into_owned()
    };

    LogEntry {
        label,
        path,
        text,
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn skips_none_and_empty_paths() {
        assert!(read_logs(None, None).is_empty());
        assert!(read_logs(Some(""), Some("")).is_empty());
    }

    #[test]
    fn reads_distinct_and_deduplicated_log_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let out_path = dir.path().join("stdout.log");
        let err_path = dir.path().join("stderr.log");

        fs::write(&out_path, "hello output").expect("write stdout");
        fs::write(&err_path, "error output").expect("write stderr");

        let out_str = out_path.to_str().unwrap();
        let err_str = err_path.to_str().unwrap();

        let entries = read_logs(Some(out_str), Some(err_str));
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].label, "Output");
        assert_eq!(entries[0].text, "hello output");
        assert!(!entries[0].truncated);
        assert_eq!(entries[1].label, "Error");
        assert_eq!(entries[1].text, "error output");
        assert!(!entries[1].truncated);

        // Deduplicated when stdout and stderr point to the same file
        let shared = read_logs(Some(out_str), Some(out_str));
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].label, "Output and error");
        assert_eq!(shared[0].text, "hello output");
    }

    #[test]
    fn handles_empty_log_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let empty_path = dir.path().join("empty.log");
        File::create(&empty_path).expect("create empty");

        let entries = read_logs(Some(empty_path.to_str().unwrap()), None);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].text, "The log file is empty.");
        assert!(!entries[0].truncated);
    }

    #[test]
    fn truncates_large_log_files_to_trailing_128_kib() {
        let dir = tempfile::tempdir().expect("tempdir");
        let large_path = dir.path().join("large.log");
        let mut f = File::create(&large_path).expect("create large");

        let payload = format!("{}TAIL", "a".repeat(BYTE_LIMIT));
        f.write_all(payload.as_bytes()).expect("write large");

        let entries = read_logs(Some(large_path.to_str().unwrap()), None);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].truncated);
        assert_eq!(entries[0].text.len(), BYTE_LIMIT);
        assert!(entries[0].text.ends_with("TAIL"));
    }

    #[test]
    fn reports_invalid_missing_and_directory_paths() {
        let dir = tempfile::tempdir().expect("tempdir");

        // Relative path -> Invalid
        let rel = read_logs(Some("relative/service.log"), None);
        assert_eq!(rel[0].text, "Invalid log path reported.");

        // Null byte -> Invalid
        let nul = read_logs(Some("/tmp/bad\0path.log"), None);
        assert_eq!(nul[0].text, "Invalid log path reported.");

        // Missing file
        let missing = dir.path().join("does-not-exist.log");
        let miss_entries = read_logs(Some(missing.to_str().unwrap()), None);
        assert_eq!(miss_entries[0].text, "Log file is missing or cannot be read.");

        // Directory instead of regular file
        let dir_entries = read_logs(Some(dir.path().to_str().unwrap()), None);
        assert_eq!(dir_entries[0].text, "The log path is not a regular file.");
    }
}
