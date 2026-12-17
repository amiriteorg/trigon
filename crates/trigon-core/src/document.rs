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
