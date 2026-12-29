//! Extend the played Lab frame without changing any live name or actor-definition index.

use std::sync::Arc;

use crate::World;
use crate::world::bind;
use mvs_data::GameData;

/// Add the import's remaining fighters and their dependencies. The Lab owns its stage,
/// packages, bindings and item tables. Even the order of its existing characters must
/// survive: an item already in flight can refer to an actor by character index.
pub fn extend(w: &mut World, expanded: GameData) -> Result<(), String> {
    if w.sandbox.is_none() {
        return Err("a Sandbox roster needs an active Sandbox".into());
    }
    let mut names = (*w.names).clone();
    let mut fixed = (*w.fixed).clone();
    let mut data = (*w.data).clone();
    for (key, cd) in expanded.chars {
        if data.chars.contains_key(&key) {
            continue;
        }
        // Packages require the normal Lab's compiler, script binding and a human slot.
        if mvs_data::is_package_key(&key) || cd.key != key {
            return Err(format!("invalid Sandbox character {key}"));
        }
        bind::boxes(&mut fixed, &mut names, &key, &cd).map_err(|e| e.to_string())?;
        bind::intern_char(&mut names, &key, &cd);
        data.chars.insert(key, cd);
    }
    for key in mvs_mutators::keys() {
        names.intern(key);
    }
    w.data = Arc::new(data);
    w.names = Arc::new(names);
    w.fixed = Arc::new(fixed);
    super::crowd::prepare_boxes(w)
}
