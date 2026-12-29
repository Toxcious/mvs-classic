//! The mod layer: the look kinds' entries the import rebuilt over the player's mod paks, in `<store>/mods/`, packs of
//! the store's own format and one manifest (`manifest`) naming the mods it was built from and the base store's packs
//! it was built over. [`crate::Store::open`] lays it over the base when it is current for the base's manifest: an
//! entry of the layer wins, per kind and path. The kinds the sim reads ([`NEVER_LAYERED`]) are never taken from it.

use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::manage::{rename_retry, write_synced};
use crate::{KindRecord, Manifest, Result, StoreError};

/// The layer's folder in a store folder.
pub const LAYER_DIR: &str = "mods";
/// The layer's manifest's file name in its folder.
pub const LAYER_MANIFEST: &str = "manifest";
/// The layer manifest's format this reader reads.
pub const LAYER_FORMAT: u32 = 1;
/// Kinds a layer never gives: what the sim reads stays the beta's, with or without mods.
pub const NEVER_LAYERED: &[&str] = &["gamedata"];

/// One mod pak the layer was built from.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerMod {
    /// Its file name in the mods folder.
    pub file: String,
    pub bytes: u64,
    /// SHA-256, lower-case hex.
    pub hash: String,
    /// Its last write time, in milliseconds since 1970 (a quick check before the hash).
    pub modified: u64,
    /// Opaque path hint for the timestamp check. Older layers without one need a content check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<u64>,
    /// The presence of 2024 sidecars makes the importer refuse a pak even when its bytes are unchanged.
    #[serde(default)]
    pub relaunch: bool,
}

/// `<store>/mods/manifest`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerManifest {
    pub format: u32,
    /// The base store's build.
    pub build_id: String,
    /// The mods, lowest priority first.
    pub mods: Vec<LayerMod>,
    /// Every kind of the base store when the layer was built, with its pack file: the layer is stale once one of
    /// them is not the base's (that kind rebuilt, or the base has another set of kinds).
    pub base: IndexMap<String, String>,
    /// The layer's own packs, by kind (files in the layer's folder).
    pub kinds: IndexMap<String, KindRecord>,
}

impl LayerManifest {
    /// Whether it was built over the base store `base` names now.
    pub fn current_for(&self, base: &Manifest) -> bool {
        self.format == LAYER_FORMAT
            && self.build_id == base.build_id
            && self.base.len() == base.kinds.len()
            && base.kinds.iter().all(|(k, r)| self.base.get(k) == Some(&r.file))
    }

    /// The layer's packs as a store manifest of its folder (what a clean of the folder keeps).
    pub fn as_manifest(&self) -> Manifest {
        Manifest {
            format: crate::STORE_FORMAT,
            build_id: self.build_id.clone(),
            catalog: None,
            catalog_version: None,
            kinds: self.kinds.clone(),
        }
    }
}

/// The layer folder of the store in `dir`.
pub fn layer_dir(dir: &Path) -> PathBuf {
    dir.join(LAYER_DIR)
}

/// The layer manifest in the layer folder `layer`, `None` when there is none; an error when it does not read.
pub fn read_layer(layer: &Path) -> Result<Option<LayerManifest>> {
    let file = layer.join(LAYER_MANIFEST);
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(StoreError::Io(file, e)),
    };
    let m: LayerManifest = serde_json::from_str(&text).map_err(|e| StoreError::Format(file.clone(), e.to_string()))?;
    if m.format != LAYER_FORMAT {
        return Err(StoreError::Format(file, format!("layer format {} (this reader reads {LAYER_FORMAT})", m.format)));
    }
    Ok(Some(m))
}

/// Writes the layer manifest into the layer folder `layer` (a temp file flushed, then renamed over it).
pub fn write_layer(layer: &Path, m: &LayerManifest) -> Result<()> {
    let text =
        serde_json::to_vec_pretty(m).map_err(|e| StoreError::Format(layer.join(LAYER_MANIFEST), e.to_string()))?;
    let tmp = layer.join(format!("{LAYER_MANIFEST}.tmp"));
    write_synced(&tmp, &text)?;
    rename_retry(&tmp, &layer.join(LAYER_MANIFEST))
}

/// The layer of the store in `dir` whose base manifest is `base`, when it is there and current: its folder and its
/// manifest. A stale or broken layer is `None`, with a line on stderr (never an error: the base is the game).
pub fn open_layer(dir: &Path, base: &Manifest) -> Option<(PathBuf, LayerManifest)> {
    let layer = layer_dir(dir);
    match read_layer(&layer) {
        Ok(None) => None,
        Ok(Some(m)) if m.current_for(base) => Some((layer, m)),
        Ok(Some(_)) => {
            eprintln!("store: the mod layer in {} is not built over this store: ignored", layer.display());
            None
        }
        Err(e) => {
            eprintln!("store: the mod layer does not read ({e}): ignored");
            None
        }
    }
}
