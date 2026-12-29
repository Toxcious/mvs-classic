//! A replay names its external stage by ID and revision. It never contains or enables a mod.

use mvs_protocol::agreement::{StageRef, external_map};
use mvs_stage::package::{self, Package};
use mvs_ui::menu::custom_text;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, io::Write, path::Path, sync::Arc};

use super::file::{BASE_FORMAT, FORMAT, Header, STAGE_FORMAT};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageRevision {
    pub id: String,
    pub gameplay: String,
    pub presentation: String,
    pub digest: String,
    pub script_api: String,
}

impl StageRevision {
    fn of(p: &Package) -> Self {
        Self {
            id: p.id.clone(),
            gameplay: p.gameplay.clone(),
            presentation: p.presentation.clone(),
            digest: p.digest.clone(),
            script_api: mvs_script::Interface::Stage.namespace().to_owned(),
        }
    }

    pub(super) fn active(map: &str) -> Option<Self> {
        if external_map(map) { package::find(map).map(Self::of) } else { None }
    }
}

/// Retired layouts and missing user downloads have different remedies. Included maps stay
/// available for playback even when hidden from new games.
pub(super) fn retired(h: &Header) -> bool {
    h.map.as_deref().is_some_and(|map| !external_map(map) && mvs_stage::is_gone_map(map))
}

/// Called by the recorder's writer. An active selection is the only source of an approval.
/// The copied bytes must still be exactly the ones the match played with.
pub(super) fn remember(data: &Path, h: &Header, pinned: Option<&Package>) -> Result<(), String> {
    let Some(required) = &h.stage_package else { return Ok(()) };
    let stage = h
        .map
        .as_deref()
        .and_then(package::find)
        .filter(|p| !p.included() && p.layout.base == h.stage && StageRevision::of(p) == *required)
        .ok_or(custom_text::REPLAY_STAGE_INVALID)?;
    let active = pinned.filter(|p| p.revision == stage.revision);
    let loaded = if active.is_none() { stage.acquire()? } else { None };
    snapshot(data, active.or(loaded.as_deref()).unwrap_or(stage))
}

/// Players can change the folder during the match. Write the immutable files that were
/// approved at startup, including nested JSON and assets, without reopening the install.
fn snapshot(data: &Path, stage: &Package) -> Result<(), String> {
    crate::mod_cache::publish(
        data,
        "stage",
        &stage.id,
        &stage.digest,
        |copy| package::verify_copy(copy, stage),
        |copy| {
            let invalid = custom_text::REPLAY_STAGE_INVALID;
            if stage.files.len() > package::MAX_FILES {
                return Err(invalid.into());
            }
            fs::create_dir(copy).map_err(|e| e.to_string())?;
            let mut dirs = BTreeSet::new();
            let mut remaining = package::MAX_BYTES;
            for (name, bytes) in &stage.files {
                let limit = package::file_limit(name).ok_or(invalid)?;
                if bytes.is_empty() || bytes.len() > limit.min(remaining) {
                    return Err(invalid.into());
                }
                remaining -= bytes.len();
                let mut path = copy.to_owned();
                let mut parts = name.split('/');
                let file = parts.next_back().ok_or(invalid)?;
                for part in parts {
                    path.push(part);
                    if dirs.insert(path.clone()) {
                        if dirs.len() + stage.files.len() > package::MAX_FILES * 2 {
                            return Err(invalid.into());
                        }
                        fs::create_dir(&path).map_err(|e| e.to_string())?;
                    }
                }
                fs::File::create_new(path.join(file))
                    .and_then(|mut f| f.write_all(bytes))
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        },
    )
}

/// Listing checks inventory and cache availability only. Watch rechecks exact revisions and pins
/// the old stage on this one layout, leaving the active menu and multiplayer inventory untouched.
pub(super) fn check(h: &Header, watch: bool, data: Option<&Path>) -> Result<Option<Arc<mvs_stage::Layout>>, String> {
    let map = h.map.as_deref().unwrap_or_default();
    if !external_map(map) {
        return if h.stage_package.is_none() && matches!(h.format, BASE_FORMAT | FORMAT) {
            Ok(None)
        } else {
            Err(custom_text::REPLAY_STAGE_INVALID.into())
        };
    }
    let Some(required) = &h.stage_package else {
        return Err(custom_text::REPLAY_STAGE_INVALID.into());
    };
    let stage = StageRef { map: map.to_owned(), revision: Some(required.digest.clone()), ..Default::default() };
    if !matches!(h.format, STAGE_FORMAT | FORMAT)
        || !stage.valid()
        || map.strip_prefix(package::MAP_PREFIX) != Some(required.id.as_str())
        || !package::valid_id(&required.id)
        || !package::matches_digest(&required.gameplay, &required.presentation, &required.digest)
        || !(1..=64).contains(&required.script_api.len())
        || !required.script_api.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(custom_text::REPLAY_STAGE_INVALID.into());
    }
    required.check(&h.stage, map, watch, data, package::find(map))
}

impl StageRevision {
    fn check(
        &self,
        base: &str,
        map: &str,
        watch: bool,
        data: Option<&Path>,
        active: Option<&Package>,
    ) -> Result<Option<Arc<mvs_stage::Layout>>, String> {
        let id = &self.id;
        if self.script_api != mvs_script::Interface::Stage.namespace() {
            return Err(custom_text::replay_stage_api(id, &self.script_api));
        }
        if let Some(p) = active.filter(|p| self.digest == p.digest) {
            if p.included()
                || p.layout.base != base
                || self.gameplay != p.gameplay
                || self.presentation != p.presentation
            {
                return Err(custom_text::REPLAY_STAGE_INVALID.into());
            }
            if !watch || p.source_current() {
                return Ok(None);
            }
        }
        if let Some(folder) = data.and_then(|data| crate::mod_cache::lookup(data, "stage", id, &self.digest)) {
            if !watch {
                return Ok(None);
            }
            let layout =
                package::replay(&folder, map, &self.digest, base).map_err(|_| custom_text::replay_stage_review(id))?;
            return Ok(Some(layout));
        }
        Err(if let Some(p) = active.filter(|p| self.digest != p.digest) {
            custom_text::replay_stage_changed(id, &self.digest, &p.digest)
        } else if active.is_some() || package::invalid(map) {
            custom_text::replay_stage_review(id)
        } else if package::disabled(map) {
            custom_text::replay_stage_disabled(id)
        } else {
            custom_text::replay_stage_missing(id, &self.digest)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disabled_or_updated_stage_plays_from_the_approved_cache_only() {
        let data = std::env::temp_dir().join(format!("mvs-stage-archive-{}", std::process::id()));
        fs::create_dir(&data).unwrap();
        let source = data.join("mods").join("local");
        package::landing(&source, "historic", "First").unwrap();
        fs::create_dir(source.join("parts")).unwrap();
        fs::rename(source.join("layout.json"), source.join("parts/deck.json")).unwrap();
        fs::write(source.join("layout.json"), r#"{"$include":"parts/deck.json"}"#).unwrap();
        fs::write(source.join("notes.txt"), "not a dependency").unwrap();
        let old = package::load(&source).unwrap();
        let request = StageRevision::of(&old);
        let watch = |active: Option<&Package>| request.check(&old.layout.base, &old.map, true, Some(&data), active);
        assert!(watch(None).is_err(), "an arbitrary folder in mods grants no replay approval");
        assert!(watch(Some(&old)).unwrap().is_none());
        let mut layout = old.layout.clone();
        layout.snowy = !layout.snowy;
        fs::write(source.join("layout.json"), serde_json::to_vec(&layout).unwrap()).unwrap();
        let updated = package::load(&source).unwrap();
        assert_ne!(old.digest, updated.digest);
        assert!(watch(Some(&old)).is_err(), "edits were never approved");
        let mut bad = old.clone();
        bad.files.insert("../outside.json".into(), Arc::from(b"{}".as_slice()));
        assert!(snapshot(&data, &bad).is_err());
        assert!(watch(None).is_err(), "a failed copy grants no replay approval");
        snapshot(&data, &old).unwrap();
        let copy = crate::mod_cache::lookup(&data, "stage", &old.id, &old.digest).unwrap();
        assert!(copy.join("parts/deck.json").is_file());
        assert!(!copy.join("notes.txt").exists());
        assert_eq!(package::load(&copy).unwrap().revision, old.revision);
        for selected in [None, Some(&updated), Some(&old)] {
            let pinned = watch(selected).unwrap().unwrap();
            assert_eq!(package::for_layout(&pinned).unwrap().digest, old.digest);
            assert_eq!(pinned.snowy, old.layout.snowy);
        }
        assert!(package::find(&old.map).is_none());
        assert!(request.check(&old.layout.base, &old.map, true, None, Some(&updated)).is_err());
        fs::write(copy.join("layout.json"), serde_json::to_vec(&layout).unwrap()).unwrap();
        assert!(watch(None).is_err(), "changed archive before Watch");
        fs::remove_dir_all(data).unwrap();
    }
}
