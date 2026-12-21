use std::backtrace::Backtrace;
use std::fs;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn shared_crash_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("KERTIK_CRASH_DIR") {
        if !override_dir.trim().is_empty() {
            return PathBuf::from(override_dir.trim());
        }
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("kertik-crash-reports");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("kertik-crash-reports")
}

fn redact_home(input: &str) -> String {
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim_end_matches('/');
        if !trimmed.is_empty() {
            return input.replace(trimmed, "~");
        }
    }
    input.to_string()
}

pub fn write_panic_to_dir(dir: &Path, info: &PanicHookInfo<'_>) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "Unknown panic".to_string()
    };
    let loc = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_else(|| "unknown".to_string());
    let thread = std::thread::current()
        .name()
        .unwrap_or("unnamed")
        .to_string();
    let bt = Backtrace::force_capture().to_string();

    let payload = serde_json::json!({
        "app_id": "rust-app-manager",
        "app_name": "Rust App Manager",
        "version": env!("CARGO_PKG_VERSION"),
        "repo": "Kertik-Creative/rust-app-manager",
        "timestamp": format!("{secs}"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "thread": thread,
        "message": redact_home(&msg),
        "location": redact_home(&loc),
        "backtrace": redact_home(&bt),
        "reviewed": false,
    });
    let file = dir.join(format!("rust-app-manager-{secs}.json"));
    let json = serde_json::to_string_pretty(&payload)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    fs::write(&file, json)?;
    Ok(file)
}

pub fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let dir = shared_crash_dir();
        if let Ok(path) = write_panic_to_dir(&dir, info) {
            eprintln!("[crash-reporter] Saved crash report to {}", path.display());
        }
        default_hook(info);
    }));
}
