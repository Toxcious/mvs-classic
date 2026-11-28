//! What a game kind reads of the store it is imported into (`Kind::reads`): the entries of other kinds by kind and
//! path, the kinds switched in before it in the run, and those the store held when the run started (until the Rust
//! importer builds them, the earlier packs in a mixed store: gamedata, scenery, the namers of materials). A read of an
//! entry is noted for the dependency record (`mvs_pak::deps`, `@<kind>:<path>`; a kind's list of paths `@<kind>:*`).
//! While the mod layer is built (`crate::mods`), a kind the layer has so far reads as the base's pack with the
//! layer's over it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use indexmap::IndexMap;
use mvs_pak::deps::{note_key, store_key};
use mvs_store::manage::read_manifest;
use mvs_store::{KindRecord, Manifest, Pack, StoreError};

use crate::kind::KindError;

/// A store's packs as the game kinds read them. Each pack is opened once, on first ask.
#[derive(Default)]
pub struct StoreReads {
    dir: Option<PathBuf>,
    kinds: Mutex<IndexMap<String, KindRecord>>,
    packs: Mutex<IndexMap<String, Arc<Pack>>>,
    /// The mod layer's folder while it is built: the kinds switched in go into it (`layer_kinds`).
    layer: Option<PathBuf>,
    layer_kinds: Mutex<IndexMap<String, KindRecord>>,
}

impl StoreReads {
    /// No store: every read fails (a kind that reads none needs none).
    pub fn none() -> StoreReads {
        StoreReads::default()
    }

    /// The kinds `manifest` names in the store folder `dir` (`None`: a store with none yet).
    pub fn new(dir: &Path, manifest: Option<&Manifest>) -> StoreReads {
        StoreReads {
            dir: Some(dir.to_path_buf()),
            kinds: Mutex::new(manifest.map(|m| m.kinds.clone()).unwrap_or_default()),
            packs: Mutex::default(),
            layer: None,
            layer_kinds: Mutex::default(),
        }
    }

    /// The base store `manifest` names in `dir` with the mod layer being built in `layer` over it: a kind switched in
    /// goes into the layer, and reads as the base's pack with the layer's over it.
    pub fn over_layer(dir: &Path, manifest: &Manifest, layer: &Path) -> StoreReads {
        StoreReads { layer: Some(layer.to_path_buf()), ..StoreReads::new(dir, Some(manifest)) }
    }

    /// The layer's own pack of `kind` (built so far by this run), if it has one.
    pub fn layer_pack(&self, kind: &str) -> Option<Arc<Pack>> {
        let dir = self.layer.as_ref()?;
        let file = self.layer_kinds.lock().unwrap_or_else(|e| e.into_inner()).get(kind)?.file.clone();
        Pack::open(kind, dir.join(file)).ok().map(Arc::new)
    }

    /// The kinds switched into the layer so far, with their records.
    pub fn layer_kinds(&self) -> IndexMap<String, KindRecord> {
        self.layer_kinds.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The store in `dir` as its manifest names it now.
    pub fn open(dir: &Path) -> Result<StoreReads, StoreError> {
        Ok(StoreReads::new(dir, read_manifest(dir)?.as_ref()))
    }

    /// A kind the run has written and switched in: later reads of it read the new pack.
    pub fn switched(&self, kind: &str, rec: &KindRecord) {
        let into = if self.layer.is_some() { &self.layer_kinds } else { &self.kinds };
        into.lock().unwrap_or_else(|e| e.into_inner()).insert(kind.to_string(), rec.clone());
        self.packs.lock().unwrap_or_else(|e| e.into_inner()).shift_remove(kind);
    }

    /// The version of `kind` the store holds.
    pub fn version(&self, kind: &str) -> Option<u64> {
        self.kinds.lock().unwrap_or_else(|e| e.into_inner()).get(kind).map(|r| r.version)
    }

    /// Whether the store holds every kind of `reads` at its version; else why not, for the first one it lacks.
    pub fn check(&self, reads: &[(&str, u64)]) -> Result<(), String> {
        for &(kind, version) in reads {
            match self.version(kind) {
                Some(v) if v == version => {}
                Some(v) => return Err(format!("needs {kind} v{version} in the store, which holds v{v}")),
                None => return Err(format!("needs {kind} v{version} in the store")),
            }
        }
        Ok(())
    }

    /// The pack file of each kind of `reads` the store names now (a kind built from them keeps it in its record:
    /// `KindRecord::reads`); a kind it does not hold is left out.
    pub fn files(&self, reads: &[(&str, u64)]) -> IndexMap<String, String> {
        let kinds = self.kinds.lock().unwrap_or_else(|e| e.into_inner());
        reads.iter().filter_map(|(k, _)| Some((k.to_string(), kinds.get(*k)?.file.clone()))).collect()
    }

    /// The pack of `kind`.
    pub fn pack(&self, kind: &str) -> Result<Arc<Pack>, KindError> {
        if let Some(p) = self.packs.lock().unwrap_or_else(|e| e.into_inner()).get(kind) {
            return Ok(p.clone());
        }
        let file = self.kinds.lock().unwrap_or_else(|e| e.into_inner()).get(kind).map(|r| r.file.clone());
        let (Some(dir), Some(file)) = (&self.dir, file) else {
            return Err(KindError::Failed(format!("needs the {kind} kind in the store")));
        };
        let mut p = Pack::open(kind, dir.join(file)).map_err(|e| KindError::Failed(e.to_string()))?;
        let layer = self.layer_kinds.lock().unwrap_or_else(|e| e.into_inner()).get(kind).map(|r| r.file.clone());
        if let (Some(ldir), Some(lfile)) = (&self.layer, layer) {
            p = p.over(Pack::open(kind, ldir.join(lfile)).map_err(|e| KindError::Failed(e.to_string()))?);
        }
        let p = Arc::new(p);
        Ok(self.packs.lock().unwrap_or_else(|e| e.into_inner()).entry(kind.to_string()).or_insert(p).clone())
    }

    /// The bytes of entry `path` of `kind`; `NotFound` when the pack has none.
    pub fn entry(&self, kind: &str, path: &str) -> Result<Vec<u8>, KindError> {
        note_key(&store_key(kind, path));
        self.pack(kind)?.bytes(path).map_err(|e| match e {
            StoreError::NoEntry { .. } => KindError::NotFound(e.to_string()),
            e => KindError::Failed(e.to_string()),
        })
    }

    /// The entries' paths of `kind`, in the pack's (path) order.
    pub fn paths(&self, kind: &str) -> Result<Vec<String>, KindError> {
        note_key(&store_key(kind, "*"));
        Ok(self.pack(kind)?.paths().map(str::to_owned).collect())
    }
}
