//! Trigon's own document (`.trigon`) in SolidCraft's file commands: opening one opens the design
//! inside it and takes up its looks (materials, scenes) for the renderer; saving under `.trigon`
//! writes the design with the looks as they are. Opening a plain design or starting a new one
//! clears the looks.

use std::sync::Arc;

use solidcraft_engine::host_document::{self, HostDocument, Unwrapped};
use trigon_render::executor::Looks;
use trigon_studio::{Document, Studio};

/// Trigon's file extension.
pub const EXTENSION: &str = "trigon";

/// The `.trigon` format, sharing its looks with the render host.
pub struct TrigonFiles {
    looks: Looks,
}

impl HostDocument for TrigonFiles {
    fn extension(&self) -> &str {
        EXTENSION
    }

    fn unwrap(&self, file: Vec<u8>) -> Result<Unwrapped, String> {
        let doc = Document::from_bytes(&file).map_err(|e| e.to_string())?;
        let looks = self.looks.clone();
        let studio = doc.studio;
        Ok(Unwrapped {
            design: doc.design,
            adopt: Box::new(move || {
                if let Ok(mut l) = looks.write() {
                    *l = Some(studio);
                }
            }),
        })
    }

    fn wrap(&self, design: Vec<u8>) -> Result<Vec<u8>, String> {
        let studio = self.looks.read().map_err(|e| e.to_string())?.clone().unwrap_or_default();
        Document { design, studio }.to_bytes().map_err(|e| e.to_string())
    }

    fn reset(&self) {
        if let Ok(mut l) = self.looks.write() {
            *l = None;
        }
    }
}

/// Make `.trigon` files open and save in this process. The format is the process's (SolidCraft's
/// file commands are), so there is one open document's looks: returned for the render host and
/// the looks editor.
pub fn register() -> Looks {
    static LOOKS: std::sync::OnceLock<Looks> = std::sync::OnceLock::new();
    LOOKS
        .get_or_init(|| {
            let looks = Looks::default();
            host_document::register(Arc::new(TrigonFiles { looks: looks.clone() }));
            looks
        })
        .clone()
}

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
    use trigon_studio::Target;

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
