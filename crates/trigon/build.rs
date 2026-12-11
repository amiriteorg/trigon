//! Trigon's own icons (`assets/icons/trigon/<id>.svg`), embedded as `(id, svg)` pairs for
//! `setup::ICONS`: adding a drawing there is all it takes.

use std::fmt::Write as _;
use std::path::Path;

fn main() -> std::io::Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons/trigon");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut icons: Vec<_> = std::fs::read_dir(&dir)
        .map(|entries| entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "svg")).collect())
        .unwrap_or_default();
    icons.sort();
    let mut out = String::from("&[\n");
    for path in &icons {
        println!("cargo:rerun-if-changed={}", path.display());
        let Some(id) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        let _ = writeln!(out, "    ({id:?}, include_str!({:?})),", path.display().to_string());
    }
    out.push(']');
    let target = Path::new(&std::env::var("OUT_DIR").unwrap_or_default()).join("icons.rs");
    std::fs::write(target, out)
}
