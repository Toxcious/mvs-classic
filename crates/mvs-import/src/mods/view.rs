//! The pak set the look kinds read in a mod import: the beta's paks with the mods that open over them, each mod's
//! gameplay packages left out (the beta's stay), the overlay that lays a mod's look fields over the beta's SkinData and
//! CharacterData (`looks`), and what each mod's files are.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use indexmap::{IndexMap, IndexSet};
use mvs_pak::deps::file_base;
use mvs_pak::mods::{ModInfo, display_name, hash_file};
use mvs_pak::{BuildPaths, PakSet};
use mvs_uasset::PackageCache;
use mvs_uasset::locres::{LocresEntries, read_locres_entries};
use mvs_uasset::package::FileSource;

use super::looks::{LOOK_FIELD_CLASSES, LookOverlay, Part, parts_of};
use crate::catalog::{Catalog, header_classes};

/// The classes whose packages are gameplay: the sim's and the moves' data, Blueprint logic, collision. A mod's
/// package with a top-level export of one of them is left out of every side (the beta's is read) and listed in
/// [`ModInfo::gameplay`], but for two cases: a SkinData or CharacterData package gives its look fields
/// ([`LOOK_FIELD_CLASSES`]), and a DataTable only the look kinds read is a look, taken whole
/// (`kinds::ui::tables::LOOK_TABLES`, the MoveList tables). Classified by class, not by kind.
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

/// The DataTable classes: a table at a look table's path is a look.
const TABLE_CLASSES: &[&str] = &["/Script/Engine.DataTable", "/Script/Engine.CompositeDataTable"];

/// How the look kinds take a mod's file group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// Whole: a look.
    Whole,
    /// Its look fields over the beta's object (a SkinData or CharacterData: [`LookOverlay`]); its package is the
    /// beta's.
    LookFields,
    /// Not at all: gameplay, the beta's is read.
    Ignored,
}

/// One file group of a mod: a package base and its files, with what the files are.
#[derive(Clone, Debug)]
pub struct ModFile {
    /// The lower-cased pak path without extension (the dependency record's key).
    pub base: String,
    /// Its object path (`/Game/A/B`) where the mount table maps it, else its pak path without extension.
    pub path: String,
    /// The classes of its top-level exports (its own header's, else the beta's for a package the mod gives only the
    /// .uexp or the bulk of).
    pub classes: Vec<String>,
    /// Its files' extensions (`.uasset`, `.ubulk`), lower-cased.
    pub exts: Vec<String>,
    pub taken: Taken,
    /// The beta has a package at its path.
    pub in_beta: bool,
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
    /// The look fields of the SkinData and CharacterData packages a mod gives, `None` when no mod gives one.
    pub overlay: Option<Arc<LookOverlay>>,
}

impl View {
    /// The package bases a mod gives in the view.
    pub fn changed(&self) -> HashSet<&str> {
        self.owner.keys().map(String::as_str).collect()
    }

    /// A package cache over the view's paks for the look kinds: the overlay over it when there is one.
    pub fn cache(&self, paths: &Arc<BuildPaths>, budget: usize) -> PackageCache {
        let cache = PackageCache::new(self.paks.clone() as Arc<dyn FileSource>, paths.clone(), budget);
        match &self.overlay {
            Some(o) => cache.with_overlay(o.clone()),
            None => cache,
        }
    }
}

/// The DataTables only the look kinds read: [`LOOK_TABLES`](crate::kinds::ui::tables::LOOK_TABLES) and each roster
/// CharacterData's MoveList, by lower-cased package path; the MoveLists read from the beta once a mod gives a table.
struct LookTables<'a> {
    beta: &'a Arc<PakSet>,
    paths: &'a Arc<BuildPaths>,
    move_lists: OnceLock<HashSet<String>>,
}

impl LookTables<'_> {
    /// The pak path of the beta's header of the package at `object_path`, when the beta has the package.
    fn beta_header(&self, object_path: &str) -> Option<String> {
        let file = self.paths.package_file(object_path)?;
        mvs_pak::paths::PACKAGE_EXTENSIONS
            .iter()
            .find_map(|ext| self.beta.entry(&format!("{file}{ext}")).map(|e| e.path.clone()))
    }

    fn contains(&self, package: &str) -> bool {
        let low = package.to_lowercase();
        if crate::kinds::ui::tables::LOOK_TABLES.iter().any(|t| t.eq_ignore_ascii_case(&low)) {
            return true;
        }
        self.move_lists.get_or_init(|| self.read_move_lists()).contains(&low)
    }

    fn read_move_lists(&self) -> HashSet<String> {
        let cache = PackageCache::new(self.beta.clone() as Arc<dyn FileSource>, self.paths.clone(), 64 << 20);
        let mut out = HashSet::new();
        for (_, p) in crate::fighter_port::CHARACTER_DATA {
            let Ok(Some(pkg)) = cache.package(p) else { continue };
            let Some(i) = pkg.exports.iter().position(|e| e.outer == 0) else { continue };
            let o = cache.object(&pkg, i);
            if let Some(m) = crate::objview::field(&o.props, "MoveList").and_then(|v| crate::objview::string(&cache, v))
            {
                out.insert(crate::fighter_port::pkg_of(&m).to_lowercase());
            }
        }
        out
    }
}

/// Whether a pak has a 2024 game's IoStore files beside it (`.utoc` / `.ucas` of the same name).
pub fn is_relaunch(pak: &Path) -> bool {
    ["utoc", "ucas"].iter().any(|e| pak.with_extension(e).is_file())
}

fn object_or_pak_path(paths: &BuildPaths, file: &str, base_len: usize) -> String {
    paths
        .package_path(file)
        .or_else(|| paths.package_path(&format!("{}.uasset", &file[..base_len])))
        .unwrap_or_else(|| file[..base_len].to_string())
}

pub(super) fn pak_info(path: &Path) -> ModInfo {
    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match hash_file(path) {
        Ok((bytes, hash)) => ModInfo { file, bytes, hash, ..Default::default() },
        Err(e) => ModInfo {
            // An empty hash marks a read failure. Keep the listed size so the launcher
            // can still show the refusal beside this file.
            bytes: path.metadata().map_or(0, |m| m.len()),
            refused: Some(format!("{}: {e}", display_name(&file))),
            file,
            ..Default::default()
        },
    }
}

/// Opens each mod (refusing one that does not read, or one for the 2024 game), sorts its files (gameplay or not, by
/// the classes of its headers), and opens the beta's paks with every mod that reads over them, gameplay packages left
/// out, and the overlay of the look fields of the SkinData and CharacterData they give. `catalog`: the beta's, for
/// the class of a package a mod gives only the bulk of.
pub fn open(beta: &Arc<PakSet>, paths: &Arc<BuildPaths>, catalog: &Catalog, mods: &[PathBuf]) -> Result<View, String> {
    let tables = LookTables { beta, paths, move_lists: OnceLock::new() };
    let beta_classes: IndexMap<&str, Vec<&str>> = catalog
        .packages
        .iter()
        .map(|(p, e)| (p.as_str(), e.iter().map(|(_, c)| catalog.classes[*c as usize].as_str()).collect()))
        .collect();
    let mut infos = Vec::with_capacity(mods.len());
    let mut files: Vec<Vec<ModFile>> = Vec::with_capacity(mods.len());
    let mut good: Vec<usize> = Vec::new();
    for (i, m) in mods.iter().enumerate() {
        let mut info = pak_info(m);
        let mut groups = Vec::new();
        if info.refused.is_none() && is_relaunch(m) {
            info.refused = Some("a mod for the 2024 game (its .utoc / .ucas beside it), not for the beta".into());
        }
        if info.refused.is_none() {
            match beta.open_like(std::slice::from_ref(m), &|_, _| false) {
                Err(e) => info.refused = Some(e.to_string()),
                Ok(alone) => {
                    let alone = Arc::new(alone);
                    groups = sort_files(&alone, paths, &beta_classes, &tables);
                    good.push(i);
                }
            }
        }
        info.gameplay = groups.iter().filter(|g| g.taken == Taken::Ignored).map(|g| g.path.clone()).collect();
        infos.push(info);
        files.push(groups);
    }
    // the packages of each mod the view leaves out (gameplay, and those it takes the look fields of), by its place
    // among the paks of the view
    let nbeta = beta.pak_files().len();
    let bases_of = |taken: &[Taken]| -> Vec<HashSet<String>> {
        good.iter()
            .map(|&i| files[i].iter().filter(|g| taken.contains(&g.taken)).map(|g| g.base.clone()).collect())
            .collect()
    };
    let left_out = bases_of(&[Taken::Ignored, Taken::LookFields]);
    let mut all: Vec<PathBuf> = beta.pak_files().to_vec();
    all.extend(good.iter().map(|&i| mods[i].clone()));
    let skip = |p: usize, path: &str| p >= nbeta && left_out[p - nbeta].contains(&file_base(path));
    let paks = Arc::new(beta.open_like(&all, &skip).map_err(|e| e.to_string())?);
    let looks = bases_of(&[Taken::LookFields]);
    // the look tables the mods give whole
    let tables: HashSet<String> = good
        .iter()
        .flat_map(|&i| files[i].iter())
        .filter(|g| g.taken == Taken::Whole && g.classes.iter().any(|c| TABLE_CLASSES.contains(&c.as_str())))
        .map(|g| g.base.clone())
        .collect();
    let overlay = if looks.iter().all(HashSet::is_empty) && tables.is_empty() {
        None
    } else {
        // the mods' own SkinData and CharacterData beside every other file the view has
        let ignored = bases_of(&[Taken::Ignored]);
        let skip = |p: usize, path: &str| p >= nbeta && ignored[p - nbeta].contains(&file_base(path));
        let with_looks = Arc::new(beta.open_like(&all, &skip).map_err(|e| e.to_string())?);
        let cache = PackageCache::new(with_looks as Arc<dyn FileSource>, paths.clone(), 256 << 20);
        // (the last mod that gives a package is the one whose object the overlay reads)
        let mut bases: HashMap<String, usize> = HashMap::new();
        for (k, &i) in good.iter().enumerate() {
            for b in &looks[k] {
                bases.insert(b.clone(), i);
            }
        }
        Some(Arc::new(LookOverlay::new(bases, tables, cache, game_text(&paks, paths))))
    };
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
    // (a package a mod gives the look fields of is the beta's in the view; the last mod that gives it wins)
    for (k, &i) in good.iter().enumerate() {
        for b in &looks[k] {
            owner.insert(b.clone(), i);
        }
    }
    // a mod's file another mod later in the list wins
    for &i in &good {
        let mut over: Vec<(String, String)> = Vec::new();
        for g in files[i].iter().filter(|g| g.taken != Taken::Ignored) {
            if let Some(&w) = owner.get(&g.base)
                && w != i
            {
                over.push((g.path.clone(), infos[w].file.clone()));
            }
        }
        infos[i].overridden = over;
    }
    Ok(View { paks, infos, files, owner, headers, overlay })
}

/// The player's Game.locres of the game's culture in `paks` (the text kind's file), with each entry's source hash;
/// empty when it does not read (every mod's text then shows its own source string).
fn game_text(paks: &PakSet, paths: &BuildPaths) -> LocresEntries {
    let path = crate::kinds::text::game_text_path(crate::kinds::text::GAME_CULTURE);
    let Some(file) = paths.package_file(&path).and_then(|b| paks.entry(&format!("{b}.locres")).map(|e| e.path.clone()))
    else {
        return LocresEntries::new();
    };
    paks.read(&file).ok().and_then(|b| read_locres_entries(&b, &file).ok()).unwrap_or_default()
}

/// A mod's files by package base, each with its classes and how the look kinds take it.
fn sort_files(
    alone: &Arc<PakSet>,
    paths: &BuildPaths,
    beta_classes: &IndexMap<&str, Vec<&str>>,
    tables: &LookTables<'_>,
) -> Vec<ModFile> {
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
            taken: Taken::Whole,
            in_beta: false,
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
        // (the beta's package of the same files: a .bak beside a header names none)
        let beta_header = tables.beta_header(&g.path).filter(|h| file_base(h) == g.base);
        g.in_beta = beta_header.is_some();
        // (a package the mod gives only the .uexp or the bulk of keeps the beta's header: the beta's classes)
        if g.classes.is_empty() {
            if let Some(c) = beta_classes.get(g.path.as_str()) {
                g.classes = c.iter().map(|c| c.to_string()).collect();
            } else if let Some(h) = &beta_header {
                g.classes = header_classes(tables.beta, h, &g.path).unwrap_or_default();
            }
        }
        // Deviation: the build reads a mod's .uexp alone whole under the beta's header; the port sorts it by the beta's
        // classes, as a package of the mod's own header (gameplay left out, a SkinData / CharacterData its look fields).
        g.taken = taken_of(&g.classes, &g.path, &|p| tables.contains(p));
    }
    out
}

/// How the look kinds take a package of a mod, by the classes of its top-level exports and its object
/// path; `look_table`: whether a DataTable at that path is one only the look kinds read.
fn taken_of(classes: &[String], path: &str, look_table: &dyn Fn(&str) -> bool) -> Taken {
    let gameplay: Vec<&str> = classes.iter().map(String::as_str).filter(|c| GAMEPLAY_CLASSES.contains(c)).collect();
    if gameplay.is_empty() {
        Taken::Whole
    } else if gameplay.iter().all(|c| LOOK_FIELD_CLASSES.contains(c)) {
        Taken::LookFields
    } else if gameplay.iter().all(|c| TABLE_CLASSES.contains(c)) && look_table(path) {
        Taken::Whole
    } else {
        Taken::Ignored
    }
}

/// What a mod's file group is, as the Mods page says it: `model`, `textures`, `portrait`, `materials`, `sounds`,
/// `effects`, `stage`, `text`, `fonts`, `menus` (a look table), `gameplay`, else `other`. A SkinData or
/// CharacterData is the part its look fields change ([`look_part`]), `names` here.
pub fn part_of(g: &ModFile) -> &'static str {
    match g.taken {
        Taken::Ignored => return "gameplay",
        Taken::LookFields => return "names",
        Taken::Whole => {}
    }
    if g.classes.iter().any(|c| TABLE_CLASSES.contains(&c.as_str())) {
        return "menus";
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

/// The part of a look field, as the Mods page says it.
fn part_word(p: Part) -> &'static str {
    match p {
        Part::Names => "names",
        Part::Model => "model",
        Part::Materials => "materials",
        Part::Portrait => "portrait",
        Part::Colours => "colours",
    }
}

/// A SkinData or CharacterData the beta has no package for: never read.
pub const LOOKS_UNUSED: &str = "unused";
/// A SkinData or CharacterData none of whose look fields differs from the beta's.
pub const LOOKS_SAME: &str = "unchanged";

/// What a SkinData or CharacterData of a mod is on the Mods page: the one part its taken look fields change, `looks`
/// for several, [`LOOKS_SAME`] for none; [`LOOKS_UNUSED`] when the mod's file is not read (the beta has no package
/// at its path, or another mod's wins: `fields` `None`).
pub fn look_part(g: &ModFile, fields: Option<&IndexSet<&'static str>>) -> &'static str {
    let Some(fields) = fields.filter(|_| g.in_beta) else { return LOOKS_UNUSED };
    match parts_of(fields).as_slice() {
        [] => LOOKS_SAME,
        [one] => part_word(*one),
        _ => "looks",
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
            taken: Taken::Whole,
            in_beta: true,
        }
    }

    #[test]
    fn a_skins_part_is_what_its_fields_change() {
        let mut g = file("SkinData", ".uasset");
        g.taken = Taken::LookFields;
        let f = |n: &[&'static str]| n.iter().copied().collect::<IndexSet<&'static str>>();
        assert_eq!(look_part(&g, Some(&f(&["DisplayName", "Property"]))), "names");
        assert_eq!(look_part(&g, Some(&f(&["DisplayName", "Materials"]))), "looks");
        assert_eq!(look_part(&g, Some(&f(&[]))), LOOKS_SAME);
        assert_eq!(look_part(&g, None), LOOKS_UNUSED);
        g.in_beta = false;
        assert_eq!(look_part(&g, Some(&f(&["DisplayName"]))), LOOKS_UNUSED);
    }

    fn classes(c: &[&str]) -> Vec<String> {
        c.iter().map(|c| (*c).to_owned()).collect()
    }

    #[test]
    fn a_skin_gives_its_look_fields_and_a_look_table_is_a_look() {
        let look = |p: &str| p == "/Game/UI/Tips";
        let skin = classes(&["/Script/MultiVersus.SkinData"]);
        assert_eq!(taken_of(&skin, "/Game/A/Skin", &look), Taken::LookFields);
        assert_eq!(taken_of(&classes(&["/Script/MultiVersus.CharacterData"]), "/Game/A/C", &look), Taken::LookFields);
        let table = classes(&["/Script/Engine.DataTable"]);
        assert_eq!(taken_of(&table, "/Game/UI/Tips", &look), Taken::Whole);
        assert_eq!(taken_of(&table, "/Game/Data/Moves", &look), Taken::Ignored);
        assert_eq!(taken_of(&classes(&["/Script/Engine.CompositeDataTable"]), "/Game/UI/Tips", &look), Taken::Whole);
        // a curve table at a look table's path stays gameplay, and a Blueprint beside a skin makes the package gameplay
        assert_eq!(taken_of(&classes(&["/Script/Engine.CurveTable"]), "/Game/UI/Tips", &look), Taken::Ignored);
        let both = classes(&["/Script/MultiVersus.SkinData", "/Script/Engine.Blueprint"]);
        assert_eq!(taken_of(&both, "/Game/A/Skin", &look), Taken::Ignored);
        assert_eq!(taken_of(&classes(&["/Script/Engine.Texture2D"]), "/Game/A/T", &look), Taken::Whole);
    }

    #[test]
    fn the_look_tables_are_those_the_ui_kind_reads() {
        use crate::fighter_port::pkg_of;
        use crate::kinds::ui::tables::{GLOSSARY_TABLES, LOOK_TABLES};
        let has = |p: &str| LOOK_TABLES.iter().any(|t| t.eq_ignore_ascii_case(pkg_of(p)));
        assert!(has(crate::kinds::ui::CENTRAL_PALETTE_TABLE));
        assert!(has(crate::kinds::ui::INPUT_ICONS_TABLE));
        assert!(has(crate::kinds::ui::shop::ITEM_SETTINGS));
        for t in GLOSSARY_TABLES {
            assert!(LOOK_TABLES.iter().any(|l| l.ends_with(&format!("/{t}"))), "{t}");
        }
    }

    #[test]
    fn a_vo_mods_localized_media_is_listed_with_the_sounds() {
        assert_eq!(part_of(&file("AkLocalizedMediaAsset", ".ubulk")), "sounds");
        assert_eq!(part_of(&file("AkMediaAsset", ".uasset")), "sounds");
    }
}
