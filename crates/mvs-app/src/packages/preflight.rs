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
        let entry = row.check_all()?;
        let mut warnings = Vec::new();
        if let Some(variant) = entry.definition.variant() {
            warnings.push(json!({"code": "variant_requires_store_trial", "base": variant.base}));
        }
        if let (Some(moves), Some(rig)) = (&entry.debug_moves, &entry.rig) {
            for name in moves.keys().filter(|name| !rig.has_clip(name)) {
                warnings.push(json!({"code": "missing_move_clip", "move": name}));
            }
        }
        let mut package = json!({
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
        });
        if let Some(variant) = entry.definition.variant() {
            package["variant"] = json!(variant);
        }
        packages.push(package);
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
    fn checks_every_rivet_costume_without_changing_gameplay() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters/rivet");
        let dir = std::env::temp_dir().join(format!("mvs-fighters-costumes-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("moves")).unwrap();
        for file in ["fighter.toml", "moves/main.toml", "fighter.glb", "fighter.wav"] {
            fs::copy(source.join(file), dir.join(file)).unwrap();
        }
        let base = report(&dir);
        let file = dir.join("fighter.toml");
        let mut manifest = fs::read_to_string(&file).unwrap();
        manifest.push_str("\n[[costumes]]\nid='blue'\nname='Blue'\n[[costumes]]\nid='night'\nname='Night'\n");
        fs::write(file, manifest).unwrap();
        let mut model = fs::read(dir.join("fighter.glb")).unwrap();
        fs::write(dir.join("fighter.blue.glb"), &model).unwrap();
        let night = dir.join("fighter.night.glb");
        let missing = report(&dir);
        fs::write(&night, b"invalid").unwrap();
        let broken = report(&dir);
        fs::write(&night, &model).unwrap();
        let complete = report(&dir);
        let revision = Catalog::strict(&dir).unwrap().rows[0].load(true).unwrap().revision();

        // Pad the alternate's JSON by one aligned word. Only its bytes change.
        for at in [8, 12] {
            let length = u32::from_le_bytes(model[at..at + 4].try_into().unwrap());
            model[at..at + 4].copy_from_slice(&(length + 4).to_le_bytes());
        }
        model.splice(20..20, *b"    ");
        fs::write(night, model).unwrap();
        let edited = report(&dir);
        fs::remove_dir_all(dir).unwrap();

        for result in [missing, broken] {
            assert_eq!(result["ok"], false, "{result}");
            assert!(result["error"].as_str().unwrap().contains("fighter.night.glb"), "{result}");
        }
        for result in [&base, &complete, &edited] {
            assert_eq!(result["ok"], true, "{result}");
            assert_eq!(result["packages"][0]["play_digest"], base["packages"][0]["play_digest"]);
        }
        let before = &complete["packages"][0];
        let after = &edited["packages"][0];
        assert_eq!(before["revision"], revision);
        assert_eq!(after["revision"], revision);
        assert_ne!(before["visual_digest"], base["packages"][0]["visual_digest"]);
        assert_ne!(before["visual_digest"], after["visual_digest"]);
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
