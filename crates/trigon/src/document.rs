//! The CLI and MCP share Trigon's file format with the native assembly reader.
pub use trigon_core::document::{EXTENSION, TrigonFiles, register};
use trigon_render::executor::Looks;
use trigon_studio::Studio;

/// Tests that change the process's looks take turns.
#[cfg(test)]
pub(crate) static LOOKS_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The looks being edited, starting from none: an editor's first change makes an empty studio.
pub fn edit<R>(looks: &Looks, f: impl FnOnce(&mut Studio) -> R) -> Option<R> {
    let mut l = looks.write().ok()?;
    Some(f(l.get_or_insert_with(Studio::default)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use solidcraft_engine::Session;
    use std::sync::Arc;
    use trigon_studio::{Document, Target};

    trait Got<T> {
        fn got(self) -> Result<T, String>;
    }
    impl<T, E: std::fmt::Display> Got<T> for Result<T, E> {
        fn got(self) -> Result<T, String> {
            self.map_err(|e| e.to_string())
        }
    }

    /// Saving as `.trigon` keeps the looks with the design; opening it again brings both back,
    /// and opening a plain design clears them.
    #[test]
    fn a_trigon_document_saves_and_opens_with_its_looks() -> Result<(), String> {
        let _turn = LOOKS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let looks = register();
        assert!(Arc::ptr_eq(&looks, &register()), "one set of looks per process");
        edit(&looks, |s| {
            s.materials = trigon_studio::material::library().into_iter().filter(|m| m.id == "gold").collect();
            s.assign(Target::Body { body: "Cube".into() }, "gold");
        });
        let dir = std::env::temp_dir().join(format!("trigon-document-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let path = dir.join("cube.trigon").to_string_lossy().into_owned();
        let mut s = Session::default();
        s.execute("solid.box", &json!({"length": 10, "width": 10, "height": 10, "body_name": "Cube"})).got()?;
        s.execute("file.save_as", &json!({"path": path})).got()?;
        let bytes = std::fs::read(&path).got()?;
        let doc = Document::from_bytes(&bytes).got()?;
        assert_eq!(doc.studio.material_for("Cube", 0).map(|m| m.id.as_str()), Some("gold"));

        let plain = dir.join("cube.solidcraft").to_string_lossy().into_owned();
        s.execute("file.save_as", &json!({"path": plain})).got()?;
        let mut other = Session::default();
        other.execute("doc.open", &json!({"path": plain})).got()?;
        assert!(looks.read().got()?.is_none(), "a plain design has no looks");
        other.execute("doc.open", &json!({"path": path})).got()?;
        let gold = looks.read().got()?.as_ref().and_then(|s| s.material_for("Cube", 0).map(|m| m.id.clone()));
        assert_eq!(gold.as_deref(), Some("gold"), "the looks came back");
        assert_eq!(other.doc.features.len(), s.doc.features.len());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
