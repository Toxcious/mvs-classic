//! Validate an external Lab folder without opening the store or starting a match.
//! Use the actual loader so revisions match the in-game picker.
use super::Catalog;
use serde_json::{Value, json};
use std::path::Path;

pub fn report(root: &Path) -> Value {
    check(root).unwrap_or_else(|why| json!({"schema":1,"ok":false,"packages":[],"error":why}))
}

fn check(root: &Path) -> Result<Value, String> {
    let catalog = Catalog::strict(root)?;
    if catalog.rows.is_empty() {
        return Err(format!("{}: no fighter.toml manifests", root.display()));
    }
    let mut packages = Vec::new();
    for row in &catalog.rows {
        let entry = row.load(true)?;
        let mut warnings = Vec::new();
        if let (Some(moves), Some(rig)) = (&entry.debug_moves, &entry.rig) {
            for name in moves.keys().filter(|name| !rig.has_clip(name)) {
                warnings.push(json!({"code": "missing_move_clip", "move": name}));
            }
        }
        packages.push(json!({
            "id": entry.id,
            "name": entry.name,
            "manifest": entry.file.strip_prefix(root).ok().and_then(Path::to_str).map(|p|p.replace('\\',"/")),
            "revision": entry.revision(),
            "play_digest": entry.play.iter().map(|x|format!("{x:02x}")).collect::<String>(),
            "visual_digest":entry.visual.iter().map(|x|format!("{x:02x}")).collect::<String>(),
            "track_bytes": entry.definition.track_bytes(),
            "presentation": entry.presentation.as_deref().map(super::presentation::Presentation::summary),
            "needs_contacts": entry.definition.needs_contacts(),
            "moves": entry.debug_moves.as_ref().map_or(0, |moves| moves.len()),
            "rig": entry.rig.as_ref().map(super::rig::Rig::summary),
            "warnings": warnings,
        }));
    }
    Ok(json!({"schema":1,"ok":true,"packages":packages,"error":null}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn reports_validated_examples_without_a_store() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters");
        let result = report(&root);
        assert_eq!(result["schema"], 1);
        assert_eq!(result["ok"], true, "{result}");
        assert!(result["error"].is_null());
        let rows = result["packages"].as_array().unwrap();
        let squall = rows.iter().find(|r| r["id"] == "mod.example.squall").unwrap();
        assert_eq!(squall["manifest"], "squall/fighter.toml");
        assert_eq!(squall["revision"].as_str().unwrap().len(), 12);
        assert_eq!(squall["moves"], 3);
        assert_eq!(squall["warnings"], json!([]));
        assert_eq!(squall["rig"]["format"], "glb");
        assert!(squall["rig"]["vertices"].as_u64().unwrap() > 0);
        assert!(rows.iter().any(|r| r["id"] == "mod.example.spark" && r["rig"].is_null()));
    }

    #[test]
    fn rejects_empty_or_incomplete_folders() {
        let dir = std::env::temp_dir().join(format!("mvs-fighters-preflight-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let empty = report(&dir);
        let file = dir.join("fighter.toml");
        fs::create_dir(dir.join("moves")).unwrap();
        fs::write(&file, include_bytes!("../../../../examples/lab-fighters/rivet/fighter.toml")).unwrap();
        let incomplete = report(&dir);
        let source = include_bytes!("../../../../examples/lab-fighters/rivet/moves/main.toml");
        fs::write(dir.join("moves/main.toml"), std::str::from_utf8(source).unwrap().replace("Piston", "Renamed"))
            .unwrap();
        let glb = include_bytes!("../../../../examples/lab-fighters/rivet/fighter.glb");
        fs::write(file.with_extension("glb"), glb).unwrap();
        let missing_wave = report(&dir);
        let wave = include_bytes!("../../../../examples/lab-fighters/rivet/fighter.wav");
        fs::write(file.with_extension("wav"), wave).unwrap();
        let fallback = report(&dir);
        fs::remove_file(file.with_extension("wav")).unwrap();
        fs::remove_file(file.with_extension("glb")).unwrap();
        fs::remove_file(dir.join("moves/main.toml")).unwrap();
        fs::remove_dir(dir.join("moves")).unwrap();
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
        assert_eq!(fallback["ok"], true, "{fallback}");
        assert_eq!(fallback["packages"][0]["warnings"], json!([{"code": "missing_move_clip", "move": "Renamed"}]));
        for (result, problem) in [
            (empty, "no fighter.toml manifests"),
            (incomplete, "expected at least one"),
            (missing_wave, "expected a regular .wav file"),
        ] {
            assert_eq!(result["ok"], false);
            assert_eq!(result["packages"], json!([]));
            assert!(result["error"].as_str().unwrap().contains(problem), "{result}");
        }
    }
}
