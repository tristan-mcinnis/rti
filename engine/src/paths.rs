//! Where things live on each platform, in one place.
//!
//! | | macOS | Windows |
//! | --- | --- | --- |
//! | RTI folder (default) | `~/RTI` | `%USERPROFILE%\RTI` |
//! | Log | `~/Library/Logs/RTI/rti.log` | `%LOCALAPPDATA%\RTI\logs\rti.log` |
//! | Hex meetings | `~/Library/Application Support/hex/meetings` | `%APPDATA%\hex\meetings` |
//! | Saved keys | `~/Library/Application Support/RTI/credentials.json` | `%APPDATA%\RTI\credentials.json` |
//!
//! Linux (CI and development) follows XDG: `~/.local/state/rti/rti.log`,
//! `~/.local/share/hex/meetings`, `~/.config/rti/credentials.json`.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

fn env(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub fn home() -> PathBuf {
    env("HOME").or_else(|| env("USERPROFILE")).unwrap_or_else(|| PathBuf::from("."))
}

/// Roaming app data: macOS Application Support, Windows %APPDATA%.
fn app_data() -> PathBuf {
    if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else if cfg!(windows) {
        env("APPDATA").unwrap_or_else(|| home().join("AppData/Roaming"))
    } else {
        env("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share"))
    }
}

pub fn default_root() -> PathBuf {
    home().join("RTI")
}

/// Hex keeps meetings in its data folder (`dirs::data_dir()/hex/meetings`).
pub fn hex_meetings() -> PathBuf {
    app_data().join("hex").join("meetings")
}

pub fn credentials() -> PathBuf {
    if cfg!(any(target_os = "macos", windows)) {
        app_data().join("RTI").join("credentials.json")
    } else {
        env("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config")).join("rti/credentials.json")
    }
}

/// The one log file. `RTI_LOG` overrides it (tests, CI).
pub fn log_file() -> PathBuf {
    if let Some(p) = env("RTI_LOG") {
        return p;
    }
    if cfg!(target_os = "macos") {
        home().join("Library/Logs/RTI/rti.log")
    } else if cfg!(windows) {
        env("LOCALAPPDATA").unwrap_or_else(|| home().join("AppData/Local")).join("RTI/logs/rti.log")
    } else {
        env("XDG_STATE_HOME").unwrap_or_else(|| home().join(".local/state")).join("rti/rti.log")
    }
}

/// Appends one line: local-agnostic UTC time, then the message. A log that
/// cannot be written never stops the command. Past 5 MB the file starts over
/// (the previous one is kept as `rti.log.1`).
pub fn log(line: &str) {
    let path = log_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 5_000_000) {
        let _ = std::fs::rename(&path, path.with_extension("log.1"));
    }
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} {}", iso_utc(ms), line.replace('\n', " | "));
    }
}

/// Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

/// Milliseconds since the epoch to `2026-11-12T19:00:00Z`.
pub fn iso_utc(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (y, mo, d) = civil(secs.div_euclid(86_400));
    let t = secs.rem_euclid(86_400);
    format!("{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}Z", t / 3600, (t % 3600) / 60, t % 60)
}

/// Reads a text file as the engine expects it: Windows line endings (CRLF,
/// as Git and Notepad write them on Windows) and a UTF-8 byte order mark
/// are normalised away.
pub fn read_text(path: impl AsRef<std::path::Path>) -> std::io::Result<String> {
    let text = std::fs::read_to_string(path)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    Ok(if text.contains('\r') { text.replace("\r\n", "\n") } else { text.to_string() })
}
