//! The pak set the look kinds read in a mod import: the beta's paks with the mods that open over them, each mod's
//! gameplay packages left out (the beta's stay), and what each mod's files are.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use indexmap::IndexMap;
use mvs_pak::deps::file_base;
use mvs_pak::mods::{ModInfo, display_name, hash_file};
use mvs_pak::{BuildPaths, PakSet};

use crate::catalog::{Catalog, header_classes};

/// The classes whose packages are gameplay: the sim's and the moves' data, Blueprint logic, collision. A mod's
/// package with a top-level export of one of them is left out of every side (the beta's is read) and listed in
/// [`ModInfo::gameplay`]. Classified by class, not by kind: the fighter kind (a look kind) reads CharacterData and
/// SkinData.
// Unverified: a widget Blueprint (`WidgetBlueprintGeneratedClass`) is taken as a look (the UI's layout and pictures);
// none of the test mods holds one.
pub const GAMEPLAY_CLASSES: &[&str] = &[
    "/Script/MultiVersus.CharacterData",
    "/Script/MultiVersus.SkinData",
    "/Script/Engine.DataTable",
    "/Script/Engine.CompositeDataTable",
    "/Script/Engine.CurveTable",
    "/Script/Engine.CompositeCurveTable",
    "/Script/Engine.Blueprint",
    "/Script/Engine.BlueprintGeneratedClass",
    "/Script/Engine.AnimBlueprint",
    "/Script/Engine.AnimBlueprintGeneratedClass",
    "/Script/Engine.BodySetup",
    "/Script/Engine.PhysicsAsset",
];

/// One file group of a mod: a package base and its files, with what the files are.
#[derive(Clone, Debug)]
pub struct ModFile {
    /// The lower-cased pak path without extension (the dependency record's key).
    pub base: String,
    /// Its object path (`/Game/A/B`) where the mount table maps it, else its pak path without extension.
    pub path: String,
    /// The classes of its top-level exports (its own header's, else the beta's catalog's for a package the mod gives
    /// only the bulk of).
    pub classes: Vec<String>,
    /// Its files' extensions (`.uasset`, `.ubulk`), lower-cased.
    pub exts: Vec<String>,
    pub gameplay: bool,
}

/// The mods over the beta, as the look kinds read them.
pub struct View {
    pub paks: Arc<PakSet>,
    /// Per mod given, in order: the report's line (its file, bytes, hash; refused, gameplay, overridden filled).
    pub infos: Vec<ModInfo>,
    /// Per mod given: its file groups (none for a refused mod).
    pub files: Vec<Vec<ModFile>>,
    /// The package bases a mod gives in the view, each with the mod (its place in the list given) that wins it.
    pub owner: IndexMap<String, usize>,
    /// The .uasset / .umap pak paths of the view a mod gives (the catalog read again over them).
    pub headers: Vec<String>,
}

impl View {
    /// The package bases a mod gives in the view.
    pub fn changed(&self) -> HashSet<&str> {
        self.owner.keys().map(String::as_str).collect()
    }
}

/// Whether a pak has a 2024 game's IoStore files beside it (`.utoc` / `.ucas` of the same name).
fn is_relaunch(pak: &Path) -> bool {
    ["utoc", "ucas"].iter().any(|e| pak.with_extension(e).is_file())
}

fn object_or_pak_path(paths: &BuildPaths, file: &str, base_len: usize) -> String {
    paths
        .package_path(file)
        .or_else(|| paths.package_path(&format!("{}.uasset", &file[..base_len])))
        .unwrap_or_else(|| file[..base_len].to_string())
}

/// Opens each mod (refusing one that does not read, or one for the 2024 game), sorts its files (gameplay or not, by
/// the classes of its headers), and opens the beta's paks with every mod that reads over them, gameplay packages left
/// out. `catalog`: the beta's, for the class of a package a mod gives only the bulk of.
pub fn open(beta: &Arc<PakSet>, paths: &BuildPaths, catalog: &Catalog, mods: &[PathBuf]) -> Result<View, String> {
    let beta_classes: IndexMap<&str, Vec<&str>> = catalog
        .packages
        .iter()
        .map(|(p, e)| (p.as_str(), e.iter().map(|(_, c)| catalog.classes[*c as usize].as_str()).collect()))
        .collect();
    let mut infos = Vec::with_capacity(mods.len());
    let mut files: Vec<Vec<ModFile>> = Vec::with_capacity(mods.len());
    let mut good: Vec<usize> = Vec::new();
    for (i, m) in mods.iter().enumerate() {
        let file = m.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut info = ModInfo { file, ..Default::default() };
        let mut groups = Vec::new();
        match hash_file(m) {
            Ok((bytes, hash)) => {
                info.bytes = bytes;
                info.hash = hash;
            }
            Err(e) => info.refused = Some(format!("{}: {e}", display_name(&info.file))),
        }
        if info.refused.is_none() && is_relaunch(m) {
            info.refused = Some("a mod for the 2024 game (its .utoc / .ucas beside it), not for the beta".into());
        }
        if info.refused.is_none() {
            match beta.open_like(std::slice::from_ref(m), &|_, _| false) {
                Err(e) => info.refused = Some(e.to_string()),
                Ok(alone) => {
                    let alone = Arc::new(alone);
                    groups = sort_files(&alone, paths, &beta_classes);
                    good.push(i);
                }
            }
        }
        info.gameplay = groups.iter().filter(|g| g.gameplay).map(|g| g.path.clone()).collect();
        infos.push(info);
        files.push(groups);
    }
    // gameplay packages of each mod, by its place among the paks of the view
    let nbeta = beta.pak_files().len();
    let gameplay: Vec<HashSet<String>> =
        good.iter().map(|&i| files[i].iter().filter(|g| g.gameplay).map(|g| g.base.clone()).collect()).collect();
    let mut all: Vec<PathBuf> = beta.pak_files().to_vec();
    all.extend(good.iter().map(|&i| mods[i].clone()));
    let skip = |p: usize, path: &str| p >= nbeta && gameplay[p - nbeta].contains(&file_base(path));
    let paks = Arc::new(beta.open_like(&all, &skip).map_err(|e| e.to_string())?);
    let mut owner: IndexMap<String, usize> = IndexMap::new();
    let mut headers = Vec::new();
    for e in paks.entries() {
        if e.pak < nbeta {
            continue;
        }
        owner.insert(file_base(&e.path), good[e.pak - nbeta]);
        let low = e.path.to_ascii_lowercase();
        if low.ends_with(".uasset") || low.ends_with(".umap") {
            headers.push(e.path.clone());
        }
    }
    // a mod's file another mod later in the list wins
    for &i in &good {
        let mut over: Vec<(String, String)> = Vec::new();
        for g in files[i].iter().filter(|g| !g.gameplay) {
            if let Some(&w) = owner.get(&g.base)
                && w != i
            {
                over.push((g.path.clone(), infos[w].file.clone()));
            }
        }
        infos[i].overridden = over;
    }
    Ok(View { paks, infos, files, owner, headers })
}

/// A mod's files by package base, each with its classes and whether it is gameplay.
fn sort_files(alone: &Arc<PakSet>, paths: &BuildPaths, beta_classes: &IndexMap<&str, Vec<&str>>) -> Vec<ModFile> {
    let mut groups: IndexMap<String, ModFile> = IndexMap::new();
    for e in alone.entries() {
        let base = file_base(&e.path);
        let name_at = e.path.rfind('/').map_or(0, |s| s + 1);
        let base_len = e.path[name_at..].rfind('.').map_or(e.path.len(), |d| name_at + d);
        let ext = e.path[base_len..].to_ascii_lowercase();
        let g = groups.entry(base.clone()).or_insert_with(|| ModFile {
            base,
            path: object_or_pak_path(paths, &e.path, base_len),
            classes: Vec::new(),
            exts: Vec::new(),
            gameplay: false,
        });
        if (ext == ".uasset" || ext == ".umap")
            && let Some(object_path) = paths.package_path(&e.path)
        {
            // (a header that does not read is the look kinds' failure to say, at their build)
            g.classes = header_classes(alone, &e.path, &object_path).unwrap_or_default();
        }
        g.exts.push(ext);
    }
    let mut out: Vec<ModFile> = groups.into_values().collect();
    for g in &mut out {
        if g.classes.is_empty()
            && let Some(c) = beta_classes.get(g.path.as_str())
        {
            g.classes = c.iter().map(|c| c.to_string()).collect();
        }
        // (only the mod's own header says whether its package is gameplay: one it gives only the bulk of keeps the
        // beta's header, and the beta's gameplay is the beta's)
        let own_header = g.exts.iter().any(|e| e == ".uasset" || e == ".umap");
        g.gameplay = own_header && g.classes.iter().any(|c| GAMEPLAY_CLASSES.contains(&c.as_str()));
    }
    out
}

/// What a mod's file group is, as the Mods page says it: `model`, `textures`, `portrait`, `materials`, `sounds`,
/// `effects`, `stage`, `text`, `fonts`, `gameplay`, else `other`.
pub fn part_of(g: &ModFile) -> &'static str {
    if g.gameplay {
        return "gameplay";
    }
    let low = g.path.to_lowercase();
    let class = |names: &[&str]| g.classes.iter().any(|c| names.iter().any(|n| c.rsplit('.').next() == Some(n)));
    if class(&["SkeletalMesh", "StaticMesh"]) {
        "model"
    } else if class(&["Texture2D", "TextureCube", "Texture2DArray"]) {
        if low.contains("/ui/") || low.contains("portrait") { "portrait" } else { "textures" }
    } else if class(&["Material", "MaterialInstanceConstant", "MaterialFunction"]) {
        "materials"
    } else if class(&["AkMediaAsset", "AkLocalizedMediaAsset", "AkAudioEvent", "AkAudioBank", "SoundWave", "SoundCue"])
        || g.exts.iter().any(|e| e == ".bnk" || e == ".wem")
    {
        "sounds"
    } else if class(&["ParticleSystem"]) {
        "effects"
    } else if class(&["World"]) || g.exts.iter().any(|e| e == ".umap") {
        "stage"
    } else if g.exts.iter().any(|e| e == ".locres") {
        "text"
    } else if class(&["Font", "FontFace"]) || g.exts.iter().any(|e| e == ".ufont") {
        "fonts"
    } else {
        "other"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(class: &str, ext: &str) -> ModFile {
        ModFile {
            base: "a/b".into(),
            path: "/Game/A/B".into(),
            classes: vec![format!("/Script/AkAudio.{class}")],
            exts: vec![ext.into()],
            gameplay: false,
        }
    }

    #[test]
    fn a_vo_mods_localized_media_is_listed_with_the_sounds() {
        assert_eq!(part_of(&file("AkLocalizedMediaAsset", ".ubulk")), "sounds");
        assert_eq!(part_of(&file("AkMediaAsset", ".uasset")), "sounds");
    }
}
