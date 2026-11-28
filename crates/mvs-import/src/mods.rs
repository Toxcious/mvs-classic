//! The mod layer: the look kinds' entries rebuilt over the player's mod paks, in `<store>/mods/`, beside the base
//! store that stays the beta's alone (`docs/mods-plan.md`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mvs_pak::PakSet;
use mvs_pak::mods::ModReport;

use crate::kind::Progress;
use crate::run::{ImportError, ImportOptions};

/// The layer's folder inside a store folder.
pub fn layer_dir(store: &Path) -> PathBuf {
    store.join("mods")
}

/// Builds the mod layer of `opts.store` from `mods` (lowest priority first, as `mvs_pak::mods::mod_paks` lists
/// them) laid over `beta`, and writes its report beside it; no mods deletes the layer. The base store is never
/// written. Kinds the sim reads (`gamedata`) are never in the layer.
pub fn apply_mods(
    beta: &Arc<PakSet>,
    mods: &[PathBuf],
    opts: &ImportOptions,
    progress: &(dyn Fn(Progress<'_>) + Sync),
) -> Result<ModReport, ImportError> {
    let _ = (beta, mods, opts, progress);
    Err(ImportError::Kinds("the mod layer is not built yet".into()))
}

/// Whether the layer in `store` was built from exactly `mods` (files, sizes, hashes) over the base store as it is
/// now (each kind's version and build): false means `apply_mods` has to run before the game starts.
pub fn mods_current(store: &Path, mods: &[PathBuf]) -> bool {
    let _ = (store, mods);
    mods.is_empty() && !layer_dir(store).exists()
}

/// The report of the layer in `store`, when there is one.
pub fn read_report(store: &Path) -> Option<ModReport> {
    let text = std::fs::read_to_string(layer_dir(store).join("report.json")).ok()?;
    serde_json::from_str(&text).ok()
}
