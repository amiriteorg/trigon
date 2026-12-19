//! `trigon-cli run`: build a design from a command script without a window, check that every
//! timeline feature built, and keep the result as a Trigon document.
//!
//! A script is `{"commands": [{"command": ID, "params": {...}}, ...]}`, the shape the MCP
//! `batch` tool and the engine's own scripts take. Exports are steps of the script
//! (`file.export_step`, `sheet.export_dxf`, `file.export_urdf`, …), so one file can build a part,
//! check it and write everything a shop or a simulator needs from it. A design kept in a
//! repository is then its script: running it again rebuilds every derived file.

use serde_json::{Value, json};
use solidcraft_engine::Session;

/// What `run` was asked to do.
#[derive(Clone, Debug, Default)]
pub struct Run {
    /// The command script to run.
    pub script: String,
    /// A design or Trigon document to start from, instead of an empty design.
    pub base: Option<String>,
    /// Where to keep the result: a `.trigon` document, or any design file the engine saves.
    pub save: Option<String>,
    /// Where to write every step's reply, as `{"results": [...]}`.
    pub results: Option<String>,
    /// Write `save` and `results` even when a timeline feature fails.
    pub allow_errors: bool,
    /// Don't keep the file `save` replaces as `<save>.bak`. The engine keeps one on every save,
    /// as the app does; a design rebuilt from a script has the script as its source, and a
    /// pipeline that writes into a repository would otherwise leave a backup beside every file.
    pub no_backup: bool,
    /// Save without the model cache (the evaluated bodies kept so opening needn't rebuild).
    /// The cache records how long each feature took to build and which build computed it, so
    /// two runs of one script save different bytes; without it the file is the script's result
    /// alone, byte for byte, and opening it rebuilds the timeline.
    pub no_cache: bool,
}

impl Run {
    /// The arguments after `trigon-cli run`.
    pub fn from_args(args: &[String]) -> Result<Self, String> {
        let mut run = Run::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut value = |name: &str| it.next().cloned().ok_or_else(|| format!("{name} needs a value"));
            match a.as_str() {
                "--in" => run.base = Some(value("--in")?),
                "--save" => run.save = Some(value("--save")?),
                "--results" => run.results = Some(value("--results")?),
                "--allow-errors" => run.allow_errors = true,
                "--no-backup" => run.no_backup = true,
                "--no-cache" => run.no_cache = true,
                s if s.starts_with('-') => return Err(format!("run: unknown option `{s}`")),
                s if run.script.is_empty() => run.script = s.to_owned(),
                s => return Err(format!("run: one script at a time, not also `{s}`")),
            }
        }
        if run.script.is_empty() {
            return Err("run needs a command script (script.json)".into());
        }
        Ok(run)
    }
}

/// The outcome of [`execute`]: the session after the script, every step's reply, and each
/// timeline feature that failed (`name: error`).
pub struct Outcome {
    pub session: Session,
    pub results: Vec<Value>,
    pub failed_features: Vec<String>,
}

/// Runs `run.script` on an empty design, or on `run.base`. A step that fails stops the run and
/// is an error naming the step; the steps before it have still run.
///
/// Trigon documents are registered with the engine first, so a script can insert `.trigon`
/// parts (`component.insert_design`), open one, or save one, as the app does.
pub fn execute(run: &Run) -> Result<Outcome, String> {
    crate::document::register();
    let bytes = solidcraft_engine::io::vfs::read(&run.script, solidcraft_engine::io::MAX_DESIGN_BYTES).map_err(|e| format!("{}: {e}", run.script))?;
    let script: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{}: not a command script: {e}", run.script))?;
    if script.get("commands").and_then(Value::as_array).is_none() {
        return Err(format!("{}: a command script is {{\"commands\": [...]}}", run.script));
    }
    let mut session = Session::default();
    if let Some(base) = &run.base {
        session.execute("doc.open", &json!({ "path": base })).map_err(|e| format!("{base}: {e}"))?;
    }
    let kept = session.run_script_kept(&script, None, &mut |_, _| {}).map_err(|e| format!("{}: {e}", run.script))?;
    if let Some(f) = kept.failure {
        return Err(format!("{}: {}", run.script, f.into_error()));
    }
    let failed_features = session.model.results.iter().filter_map(|r| r.error.as_ref().map(|e| format!("{}: {e}", r.name))).collect();
    Ok(Outcome { session, results: kept.results, failed_features })
}

/// Keeps `session` at `path`, in the format of its extension: a `.trigon` path is a Trigon
/// document with the looks the design was opened with; links to other designs are kept relative
/// to where the file is written. `cache` keeps the model cache in the file, as the app does.
pub fn save(session: &mut Session, path: &str, cache: bool) -> Result<(), String> {
    session.execute("file.save_as", &json!({ "path": path, "cache": cache })).map(|_| ()).map_err(|e| format!("{path}: {e}"))
}

/// `trigon-cli run SCRIPT [--in DESIGN] [--save FILE] [--results FILE] [--allow-errors] [--no-backup] [--no-cache]`.
pub fn main(args: &[String]) -> Result<(), String> {
    let run = Run::from_args(args)?;
    let started = std::time::Instant::now();
    let mut outcome = execute(&run)?;
    if !outcome.failed_features.is_empty() && !run.allow_errors {
        return Err(format!(
            "{}: {} timeline feature(s) failed, so nothing was written (--allow-errors writes anyway):\n  {}",
            run.script,
            outcome.failed_features.len(),
            outcome.failed_features.join("\n  ")
        ));
    }
    if let Some(path) = &run.results {
        let text = serde_json::to_string_pretty(&json!({ "results": outcome.results })).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| format!("{path}: {e}"))?;
    }
    if let Some(path) = &run.save {
        save(&mut outcome.session, path, !run.no_cache)?;
        if run.no_backup {
            let backup = solidcraft_engine::io::backup_path(std::path::Path::new(path));
            match std::fs::remove_file(&backup) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", backup.display())),
                _ => {}
            }
        }
    }
    let summary = json!({
        "script": run.script,
        "steps": outcome.results.len(),
        "failed_features": outcome.failed_features,
        "saved": run.save,
        "results": run.results,
        "ms": (started.elapsed().as_secs_f64() * 1e3).round(),
    });
    println!("{}", serde_json::to_string_pretty(&summary).unwrap_or_default());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> Result<std::path::PathBuf, String> {
        let dir = std::env::temp_dir().join(format!("trigon-run-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(dir)
    }

    fn write_script(dir: &std::path::Path, commands: Value) -> Result<String, String> {
        let path = dir.join("script.json");
        std::fs::write(&path, json!({ "commands": commands }).to_string()).map_err(|e| e.to_string())?;
        Ok(path.display().to_string())
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    /// A script builds its part, the document it saves opens again with the same body, and every
    /// step's reply is kept.
    #[test]
    fn a_script_builds_and_saves_a_trigon_document() -> Result<(), String> {
        solidcraft_engine_app::install();
        let dir = temp("save")?;
        let script = write_script(&dir, json!([{"command": "solid.box", "params": {"length": 20, "width": 10, "height": 5, "body_name": "Plate"}}]))?;
        let out = dir.join("plate.trigon").display().to_string();
        let results = dir.join("results.json").display().to_string();
        main(&args(&[&script, "--save", &out, "--results", &results]))?;
        let (mut reopened, _) = crate::batch::load_document(&out)?;
        let m = reopened.execute("inspect.measure", &json!({})).map_err(|e| e.to_string())?;
        let volume = m.pointer("/bodies/0/volume_mm3").and_then(Value::as_f64).unwrap_or_default();
        assert!((volume - 1000.0).abs() < 1e-6, "{m}");
        let kept: Value = serde_json::from_slice(&std::fs::read(&results).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        assert_eq!(kept["results"].as_array().map(Vec::len), Some(1));
        Ok(())
    }

    /// Saving over a document keeps the old one as `.bak`, as the app does, unless `--no-backup`.
    #[test]
    fn no_backup_leaves_no_backup_beside_a_rebuilt_document() -> Result<(), String> {
        solidcraft_engine_app::install();
        let dir = temp("backup")?;
        let script = write_script(&dir, json!([{"command": "solid.box", "params": {"length": 20, "width": 10, "height": 5}}]))?;
        let out = dir.join("plate.trigon");
        let backup = dir.join("plate.trigon.bak");
        let path = out.display().to_string();
        main(&args(&[&script, "--save", &path]))?;
        main(&args(&[&script, "--save", &path]))?;
        assert!(backup.exists(), "the default keeps a backup");
        main(&args(&[&script, "--save", &path, "--no-backup"]))?;
        assert!(out.exists() && !backup.exists());
        main(&args(&[&script, "--save", &path, "--no-backup"]))?;
        assert!(out.exists() && !backup.exists());
        Ok(())
    }

    /// The same script saved twice without the model cache is the same file, byte for byte: what
    /// a repository keeps changes only when the design does.
    #[test]
    fn no_cache_saves_the_same_bytes_every_run() -> Result<(), String> {
        // A `.trigon` save writes the process's looks, which other tests change.
        let _turn = crate::document::LOOKS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        solidcraft_engine_app::install();
        let dir = temp("no-cache")?;
        let script = write_script(
            &dir,
            json!([
                {"command": "solid.box", "params": {"length": 20, "width": 10, "height": 5, "body_name": "Plate"}},
                {"command": "solid.cylinder", "params": {"diameter": 4, "height": 5, "operation": "cut", "targets": ["Plate"]}}
            ]),
        )?;
        let out = dir.join("plate.trigon");
        let path = out.display().to_string();
        let mut saves = Vec::new();
        for _ in 0..2 {
            main(&args(&[&script, "--save", &path, "--no-backup", "--no-cache"]))?;
            saves.push(std::fs::read(&out).map_err(|e| e.to_string())?);
        }
        assert!(saves[0] == saves[1], "two runs of one script saved different bytes");
        let (mut reopened, _) = crate::batch::load_document(&path)?;
        let m = reopened.execute("inspect.measure", &json!({})).map_err(|e| e.to_string())?;
        let volume = m.pointer("/bodies/0/volume_mm3").and_then(Value::as_f64).unwrap_or_default();
        assert!(volume > 900.0 && volume < 1000.0 - 1.0, "the cut is in the saved part: {m}");
        Ok(())
    }

    /// A part kept as a Trigon document goes into an assembly script, as the app inserts one.
    #[test]
    fn a_script_inserts_a_trigon_part() -> Result<(), String> {
        solidcraft_engine_app::install();
        let dir = temp("insert")?;
        let part = dir.join("part.trigon").display().to_string();
        let make = write_script(&dir, json!([{"command": "solid.box", "params": {"length": 20, "width": 10, "height": 5, "body_name": "Plate"}}]))?;
        main(&args(&[&make, "--save", &part]))?;
        let place = dir.join("place.json");
        let commands = json!({"commands": [
            {"command": "component.insert_design", "params": {"path": part, "name": "A", "translate": [0, 0, 0]}},
            {"command": "component.insert_design", "params": {"path": part, "name": "B", "translate": [0, 0, 30], "reuse": true}}
        ]});
        std::fs::write(&place, commands.to_string()).map_err(|e| e.to_string())?;
        let assembly = dir.join("assembly.trigon").display().to_string();
        main(&args(&[&place.display().to_string(), "--save", &assembly]))?;
        let (mut reopened, _) = crate::batch::load_document(&assembly)?;
        let m = reopened.execute("inspect.measure", &json!({})).map_err(|e| e.to_string())?;
        let volume = m.pointer("/total/volume_mm3").and_then(Value::as_f64).unwrap_or_default();
        assert!((volume - 2000.0).abs() < 1e-6, "{m}");
        Ok(())
    }

    /// A step that fails names itself and writes nothing.
    #[test]
    fn a_failing_step_is_named_and_nothing_is_written() -> Result<(), String> {
        solidcraft_engine_app::install();
        let dir = temp("fail")?;
        let script = write_script(
            &dir,
            json!([{"command": "solid.box", "params": {"length": 20, "width": 10, "height": 5}}, {"command": "no.such_command", "params": {}}]),
        )?;
        let out = dir.join("never.trigon");
        let err = main(&args(&[&script, "--save", &out.display().to_string()])).err().unwrap_or_default();
        assert!(err.contains("step 2 (no.such_command)"), "{err}");
        assert!(!out.exists());
        Ok(())
    }

    /// Mistakes in the options are errors, not guesses.
    #[test]
    fn options_are_checked() -> Result<(), String> {
        assert!(Run::from_args(&[]).is_err());
        assert!(Run::from_args(&args(&["a.json", "b.json"])).is_err());
        assert!(Run::from_args(&args(&["a.json", "--bogus"])).is_err());
        assert!(Run::from_args(&args(&["a.json", "--save"])).is_err());
        let r = Run::from_args(&args(&["a.json", "--in", "d.trigon", "--allow-errors", "--no-backup", "--no-cache"]))?;
        assert_eq!((r.script.as_str(), r.base.as_deref(), r.allow_errors, r.no_backup, r.no_cache), ("a.json", Some("d.trigon"), true, true, true));
        Ok(())
    }
}
