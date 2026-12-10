//! SolidCraft's preferences kept between launches of the native host.
//!
//! The eframe window keeps them in eframe's storage; the iPad app has none, so they go to
//! `Library/Application Support/Trigon/prefs.json` in the app's container, written when they
//! change (checked every few seconds) and when the app moves to the background.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use solidcraft_ui_egui::SolveApp;

/// How often a change is looked for: `SolveApp::prefs` builds the JSON each time.
const CHECK_EVERY: Duration = Duration::from_secs(2);

pub struct PrefsFile {
    path: Option<PathBuf>,
    saved: String,
    checked: Instant,
}

impl PrefsFile {
    /// The app's file (under `$HOME`, the container on iPadOS).
    pub fn for_app() -> Self {
        let path = std::env::var_os("HOME").map(|h| Path::new(&h).join("Library/Application Support/Trigon/prefs.json"));
        Self::at(path)
    }

    pub fn at(path: Option<PathBuf>) -> Self {
        Self { path, saved: String::new(), checked: Instant::now() }
    }

    /// Apply the saved preferences, if any, over the defaults `app` was configured with.
    pub fn load(&mut self, app: &mut SolveApp) {
        if let Some(text) = self.path.as_deref().and_then(|p| std::fs::read_to_string(p).ok()) {
            app.load_prefs(&text);
        }
        self.saved = app.prefs();
    }

    /// Write the preferences if they changed; `now` skips the throttle (going to background).
    /// Returns when to check again if the throttle deferred this one: the host must draw a frame
    /// then, or a change made just before the app went idle is never written.
    pub fn save_if_changed(&mut self, app: &SolveApp, now: bool) -> Option<Instant> {
        let due = self.checked + CHECK_EVERY;
        if !now && Instant::now() < due {
            return Some(due);
        }
        self.checked = Instant::now();
        let current = app.prefs();
        if current == self.saved {
            return None;
        }
        let path = self.path.as_deref()?;
        match write(path, &current) {
            Ok(()) => self.saved = current,
            Err(e) => log::error!("Trigon: preferences not saved to {}: {e}", path.display()),
        }
        None
    }
}

/// Atomically: a half-written file must not lose every preference.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_preference_is_written_and_read_back_by_the_next_launch() {
        let dir = std::env::temp_dir().join(format!("trigon-prefs-{}", std::process::id()));
        let path = dir.join("nested/prefs.json");
        let _ = std::fs::remove_dir_all(&dir);

        let mut first = SolveApp::new(Default::default(), Default::default());
        let mut file = PrefsFile::at(Some(path.clone()));
        file.load(&mut first);
        file.save_if_changed(&first, true);
        assert!(!path.exists(), "nothing changed, nothing written");

        first.preferences.touch_layout = !first.preferences.touch_layout;
        let wanted = first.preferences.touch_layout;
        let again = file.save_if_changed(&first, false);
        assert!(!path.exists(), "throttled until the next check");
        assert!(again.is_some_and(|at| at > Instant::now()), "a deferred check asks for a later frame");
        file.save_if_changed(&first, true);
        assert!(path.exists());

        let mut second = SolveApp::new(Default::default(), Default::default());
        PrefsFile::at(Some(path)).load(&mut second);
        assert_eq!(second.preferences.touch_layout, wanted);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
