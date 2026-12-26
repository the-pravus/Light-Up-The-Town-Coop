//! Structured rotating file logger for `lutt-qol`.
//!
//! Log filename comes from `bridge::host_bridge().log_file_name()` so each
//! edition writes to its own folder and log without cross-talk.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::bridge::host_bridge;
use crate::runtime::win32::{local_timestamp_string, OutputDebugStringA};

const MAX_LOG_BYTES: u64 = 4 * 1024 * 1024;
const MAX_ROTATIONS: usize = 3;

struct LoggerState {
    path: PathBuf,
    file: Option<File>,
    written_bytes: u64,
}

static LOGGER: OnceLock<Mutex<LoggerState>> = OnceLock::new();
static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

/// Initialize the rotating logger inside `data_dir` using the active host bridge's filename.
pub fn init(data_dir: &Path) -> PathBuf {
    let log_path = data_dir.join(host_bridge().log_file_name());
    let _ = LOG_PATH.set(log_path.clone());

    LOGGER.get_or_init(|| {
        let _ = fs::create_dir_all(data_dir);
        rotate_if_needed(&log_path);
        let (file, written_bytes) = open_log_file(&log_path);
        Mutex::new(LoggerState {
            path: log_path.clone(),
            file,
            written_bytes,
        })
    });

    log_path
}

pub fn current_log_path() -> Option<PathBuf> {
    LOG_PATH.get().cloned()
}

fn open_log_file(path: &Path) -> (Option<File>, u64) {
    let existing_len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let file = OpenOptions::new().create(true).append(true).open(path).ok();
    (file, existing_len)
}

fn rotated_path(base: &Path, index: usize) -> PathBuf {
    let mut os = base.as_os_str().to_os_string();
    os.push(format!(".{index}"));
    PathBuf::from(os)
}

fn rotate_if_needed(path: &Path) {
    let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if size >= MAX_LOG_BYTES {
        rotate_files(path);
    }
}

fn rotate_files(path: &Path) {
    let _ = fs::remove_file(rotated_path(path, MAX_ROTATIONS));
    for idx in (1..MAX_ROTATIONS).rev() {
        let src = rotated_path(path, idx);
        let dst = rotated_path(path, idx + 1);
        if src.exists() {
            let _ = fs::rename(&src, &dst);
        }
    }
    if path.exists() {
        let _ = fs::rename(path, rotated_path(path, 1));
    }
}

pub fn write_line(level: &str, tag: &str, msg: &str) {
    let ts = local_timestamp_string();
    let line = format!("[{ts}] [{level}] [{tag}] {msg}\n");

    if let Some(lock) = LOGGER.get() {
        if let Ok(mut state) = lock.lock() {
            if state.written_bytes + (line.len() as u64) >= MAX_LOG_BYTES {
                state.file = None;
                rotate_files(&state.path);
                let (file, written) = open_log_file(&state.path);
                state.file = file;
                state.written_bytes = written;
            }
            if let Some(ref mut f) = state.file {
                if f.write_all(line.as_bytes()).is_ok() {
                    let _ = f.flush();
                    state.written_bytes += line.len() as u64;
                }
            }
        }
        if level == "ERROR" || level == "WARN" {
            let mut cstr = line.into_bytes();
            cstr.push(0);
            unsafe { OutputDebugStringA(cstr.as_ptr() as *const i8) };
        }
        return;
    }

    host_bridge().log_line(level, tag, msg);
}

pub fn info(tag: &str, msg: &str) {
    write_line("INFO", tag, msg);
}

pub fn warn(tag: &str, msg: &str) {
    write_line("WARN", tag, msg);
}

pub fn error(tag: &str, msg: &str) {
    write_line("ERROR", tag, msg);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_shifts_numbered_backups() {
        let dir = std::env::temp_dir().join(format!(
            "lutt_qol_log_rot_test_{}",
            unsafe { crate::runtime::win32::GetCurrentProcessId() }
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let base = dir.join("lutt_patch.log");
        fs::write(&base, b"gen1").unwrap();
        rotate_files(&base);
        assert!(!base.exists());
        assert_eq!(fs::read(rotated_path(&base, 1)).unwrap(), b"gen1");
        fs::write(&base, b"gen2").unwrap();
        rotate_files(&base);
        assert_eq!(fs::read(rotated_path(&base, 1)).unwrap(), b"gen2");
        assert_eq!(fs::read(rotated_path(&base, 2)).unwrap(), b"gen1");
        let _ = fs::remove_dir_all(&dir);
    }
}
