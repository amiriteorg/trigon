//! A panic's message, place and backtrace, kept in `Library/Logs/Trigon/panic.log` in the app's
//! container. Stderr is lost on an iPad, and a panic stops the canvas, so this file is how one is
//! found afterwards (Xcode › Devices › the app's container, or the simulator's data folder).

use std::io::Write;
use std::path::{Path, PathBuf};

/// The log, under `$HOME` (the app's container on iPadOS).
pub fn path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| Path::new(&h).join("Library/Logs/Trigon/panic.log"))
}

/// Keep every panic's report in [`path`], then do what the previous hook did. Once per process.
pub fn install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if let Some(p) = path() {
                let thread = std::thread::current().name().unwrap_or("unnamed").to_owned();
                // The panic first: resolving the backtrace's symbols can take seconds.
                let _ = append(&p, &report(&info.to_string(), &thread));
                let _ = append(&p, &format!("{}\n", std::backtrace::Backtrace::force_capture()));
            }
            previous(info);
        }));
    });
}

/// One report's first line: when (seconds since 1970), which thread, and the panic.
fn report(panic: &str, thread: &str) -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("--- {secs} thread '{thread}' {panic}\n")
}

/// Appends to the log, keeping it under a megabyte (a newer report replaces an over-full file).
fn append(path: &Path, text: &str) -> std::io::Result<()> {
    const LIMIT: u64 = 1 << 20;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let full = std::fs::metadata(path).is_ok_and(|m| m.len() + text.len() as u64 > LIMIT);
    let mut f = std::fs::OpenOptions::new().create(true).write(true).append(!full).truncate(full).open(path)?;
    f.write_all(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_append_and_stay_small() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-crash-log-{}", std::process::id()));
        let p = dir.join("Logs/panic.log");
        let _ = std::fs::remove_dir_all(&dir);
        append(&p, &report("panicked at a.rs:1:1:\nfirst", "main")).map_err(|e| e.to_string())?;
        append(&p, &report("panicked at b.rs:2:2:\nsecond", "worker")).map_err(|e| e.to_string())?;
        let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
        if !(text.contains("thread 'main' panicked at a.rs:1:1:\nfirst") && text.contains("thread 'worker' panicked at b.rs:2:2:\nsecond")) {
            return Err(format!("both reports, in order: {text}"));
        }
        // Past a megabyte the file starts again with the newest report.
        append(&p, &"x".repeat(1 << 20)).map_err(|e| e.to_string())?;
        let size = std::fs::metadata(&p).map_err(|e| e.to_string())?.len();
        let _ = std::fs::remove_dir_all(&dir);
        if size == 1 << 20 { Ok(()) } else { Err(format!("{size} bytes")) }
    }
}
