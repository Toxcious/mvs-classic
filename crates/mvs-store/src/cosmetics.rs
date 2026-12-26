//! A package may name an imported look or sound under its own key. The index and its scan order stay
//! untouched. Only the package owns the bindings, so a failed load or the last match dropping it releases them.

use std::sync::{Arc, RwLock, Weak};

use indexmap::IndexMap;
use serde::Serialize;

use crate::{Pack, Result, Store, StoreError};

mod glb;
#[cfg(test)]
mod tests;

pub(super) const PREFIX: &str = "/UserModel/mod.";
pub(super) type Registry = RwLock<IndexMap<String, Weak<Asset>>>;

#[derive(PartialEq)]
pub(super) enum Asset {
    Reference(String),
    Generated(Arc<Vec<u8>>),
}

#[derive(Clone)]
struct Binding {
    kind: String,
    path: String,
    asset: Arc<Asset>,
}

/// Keep this with the validated package for as long as the view may ask the store for its assets.
#[derive(Clone)]
pub struct Cosmetics {
    prefix: String,
    id: String,
    names: IndexMap<String, Binding>,
    draws: Option<Arc<Asset>>,
}

impl std::fmt::Debug for Cosmetics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cosmetics").field("prefix", &self.prefix).field("assets", &self.names.len()).finish()
    }
}

fn invalid(why: impl Into<String>) -> StoreError {
    StoreError::Format("presentation.json".into(), why.into())
}

fn valid_id(id: &str) -> bool {
    id.len() <= 64
        && id.strip_prefix("mod.").is_some_and(|s| {
            s.contains('.')
                && s.split('.').all(|part| {
                    part.starts_with(|c: char| c.is_ascii_lowercase())
                        && part.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
                })
        })
}

fn valid_name(local: &str) -> bool {
    local.len() <= 128
        && local
            .split('/')
            .all(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')))
}

fn draws_key(prefix: &str, id: &str) -> String {
    format!("{prefix}{id}.{id}")
}

impl Cosmetics {
    /// Use the package's complete content digest, including its presentation, to separate cached revisions.
    pub fn new(id: &str, digest: &[u8; 32]) -> Result<Self> {
        if !valid_id(id) {
            return Err(invalid("invalid cosmetic package id"));
        }
        let hex = digest.map(|x| format!("{x:02x}")).join("");
        let prefix = format!("/UserModel/{id}/{hex}/");
        Ok(Self { prefix, id: id.into(), names: IndexMap::new(), draws: None })
    }

    /// The catalog can check references before it opens a store.
    pub fn valid_alias(kind: &str, local: &str) -> bool {
        valid_name(local)
            && matches!(
                kind,
                "mesh"
                    | "material"
                    | "texture"
                    | "animation"
                    | "skeleton"
                    | "image"
                    | "picture"
                    | "particles"
                    | "soundset"
            )
    }

    /// A reference can point only to an indexed entry of the same kind, never another package or generated data.
    pub fn alias(&mut self, store: &Store, kind: &str, local: &str, source: &str) -> Result<String> {
        if !Self::valid_alias(kind, local) {
            return Err(invalid(format!("invalid cosmetic kind or name {kind} {local}")));
        }
        let pack = store.kind(kind)?;
        if source.starts_with("/UserModel/") || !pack.index.contains_key(source) {
            return Err(StoreError::NoEntry { kind: kind.into(), path: source.into() });
        }
        self.add(&pack, local, Asset::Reference(source.into()))
    }

    /// Resolve a local name before encoding links in a generated mesh or clip.
    pub fn generated_path(&self, local: &str) -> Result<String> {
        if !valid_name(local) {
            return Err(invalid(format!("invalid asset name {local}")));
        }
        Ok(format!("{}{local}", self.prefix))
    }

    fn add(&mut self, pack: &Pack, local: &str, data: Asset) -> Result<String> {
        if self.names.contains_key(local) {
            return Err(invalid(format!("repeated asset name {local}")));
        }
        let path = self.generated_path(local)?;
        let asset = pack.publish(&path, data)?;
        self.names.insert(local.into(), Binding { kind: pack.kind.clone(), path: path.clone(), asset });
        Ok(path)
    }

    /// Resolve a manifest placeholder only in this package and only for the expected reader.
    pub fn expand(&self, kind: &str, path: &str) -> Result<String> {
        path.strip_prefix("$asset/")
            .and_then(|local| self.names.get(local))
            .filter(|binding| binding.kind == kind)
            .map(|binding| binding.path.clone())
            .ok_or_else(|| invalid(format!("unknown {kind} reference {path}")))
    }

    /// The original entry for a fully qualified path, for comparisons against the local import.
    pub fn source(&self, kind: &str, path: &str) -> Option<&str> {
        let binding = self.names.get(path.strip_prefix(&self.prefix)?)?;
        match binding.asset.as_ref() {
            Asset::Reference(source) if binding.kind == kind => Some(source),
            _ => None,
        }
    }

    /// Validate a revision-qualified asset path, returning the package and its local name.
    pub fn split_path(path: &str) -> Option<(&str, &str)> {
        let (owner, rest) = path.strip_prefix("/UserModel/")?.split_once('/')?;
        let (digest, local) = rest.split_once('/')?;
        if !valid_id(owner)
            || digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            || !valid_name(local)
        {
            return None;
        }
        Some((owner, local))
    }

    /// Find a fighter's draw key from one of its qualified mesh paths, retaining that exact package revision.
    pub fn draws_path(id: &str, path: &str) -> Option<String> {
        let (owner, local) = Self::split_path(path)?;
        (id == owner).then(|| draws_key(&path[..path.len() - local.len()], id))
    }

    /// Publish the view's checked fighter draw description once all its asset names have been resolved.
    pub fn set_draws(&mut self, store: &Store, draws: &impl Serialize) -> Result<String> {
        if self.draws.is_some() {
            return Err(invalid("duplicate fighter draws"));
        }
        let path = draws_key(&self.prefix, &self.id);
        let data = serde_json::to_vec(draws).map_err(|why| invalid(why.to_string()))?;
        self.draws = Some(store.kind("fighter")?.publish(&path, Asset::Generated(Arc::new(data)))?);
        Ok(path)
    }
}

impl Pack {
    fn publish(&self, path: &str, asset: Asset) -> Result<Arc<Asset>> {
        if self.index.contains_key(path) {
            return Err(invalid(format!("asset would shadow {} {path}", self.kind)));
        }
        let mut map = self.cosmetics.write().unwrap_or_else(|e| e.into_inner());
        // Two previews or matches preparing the same package keep one binding alive between them.
        if let Some(old) = map.get(path).and_then(Weak::upgrade) {
            if old.as_ref() != &asset {
                return Err(invalid(format!("conflicting {} {path}", self.kind)));
            }
            return Ok(old);
        }
        if map.len() == map.capacity() {
            map.retain(|_, entry| entry.strong_count() != 0);
        }
        let asset = Arc::new(asset);
        map.insert(path.into(), Arc::downgrade(&asset));
        Ok(asset)
    }

    pub(super) fn cosmetic(&self, path: &str) -> Option<Arc<Asset>> {
        if !path.starts_with(PREFIX) {
            return None;
        }
        self.cosmetics.read().unwrap_or_else(|e| e.into_inner()).get(path)?.upgrade()
    }
}
