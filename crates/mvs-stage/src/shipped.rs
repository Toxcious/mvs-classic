//! The layouts the game ships, compiled in: each is a map of the custom games, Local Play and the Lab, named
//! `map_custom_<key>` on the menus. A layout from disk (`mvs --stage-layout`) is a dev run's and never plays online.

use crate::{Layout, package};

/// The shipped layouts' files, each as the stage editor writes it (`mvs_stage_editor::doc::to_text`): its test reads
/// every one back byte for byte.
pub const FILES: [&str; 4] = [
    include_str!("../layouts/moonbridge.json"),
    include_str!("../layouts/sky_arena_large.json"),
    include_str!("../layouts/sky_arena_platforms_large.json"),
    include_str!("../layouts/trophys_edge_large.json"),
];

/// The menus' name of every shipped layout's map starts so (`map_custom_<key>`); the host lets in map names that
/// start `map_`.
pub const MAP_PREFIX: &str = "map_custom_";

/// The shipped layouts, in their files' order. Each reads and passes `check` (the crate's tests).
pub fn shipped() -> Vec<Layout> {
    std::iter::once(package::included().layout.clone())
        .chain(FILES[1..].iter().filter_map(|t| Layout::read(t).ok()))
        .collect()
}

/// The menus' map name of the layout `key`.
pub fn map_name(key: &str) -> String {
    match key.strip_prefix("stage_") {
        Some(id) => format!("{}{id}", package::MAP_PREFIX),
        None => format!("{MAP_PREFIX}{key}"),
    }
}

/// A custom map, including a missing one named by a recording.
pub fn is_custom_map(map: &str) -> bool {
    map.starts_with(MAP_PREFIX) || map.starts_with(package::MAP_PREFIX)
}

/// Resolve an active external stage or an original shipped layout, including old Moonbridge recordings.
pub fn layout_of_map(map: &str) -> Option<Layout> {
    if map.starts_with(package::MAP_PREFIX) {
        return package::find(map).map(|p| p.layout.clone());
    }
    let key = map.strip_prefix(MAP_PREFIX)?;
    shipped().into_iter().find(|l| l.key == key)
}

/// A recording whose layout is no longer available.
pub fn is_gone_map(map: &str) -> bool {
    if map.starts_with(package::MAP_PREFIX) {
        return package::find(map).is_none();
    }
    static KEYS: std::sync::LazyLock<Vec<String>> =
        std::sync::LazyLock::new(|| shipped().into_iter().map(|l| l.key).collect());
    map.strip_prefix(MAP_PREFIX).is_some_and(|key| !KEYS.iter().any(|k| k == key))
}

/// The shipped layouts as one text, each in its written form: what two games must share to play a custom map
/// together (online's compatibility id holds its hash).
pub fn fingerprint() -> String {
    let each: Vec<String> = shipped().iter().map(|l| serde_json::to_string(l).unwrap_or_default()).collect();
    format!("{}|{}", each.join("|"), package::included().digest)
}
