//! The look fields of a mod's SkinData and CharacterData. Those packages stay the beta's in the pak set the look kinds
//! read, so the skin list and its order, the ids, unlocks, tags, montages and every field gamedata reads are the
//! beta's; the overlay lays the mod's look fields (the names a player reads, the meshes, materials, portraits and
//! colours) over the beta's object as the package cache reads it. Every reader of the look kinds gets that one object
//! and knows nothing of mods. Gamedata never reads a mod (it is the sim's), so its reads of a skin's MeshOverride and
//! SubMeshes (the default skin's tags, the polymorph mesh) stay the beta's.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use indexmap::{IndexMap, IndexSet};
use mvs_uasset::locres::{LocresEntries, source_hash};
use mvs_uasset::objects::{IssueKind, UObj};
use mvs_uasset::typed::member_name;
use mvs_uasset::value::{Props, TextValue, Value};
use mvs_uasset::{ObjectOverlay, PackageCache, Resolved};

use crate::json::props_json;

/// How a look field of a mod's object is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// The mod's value whole.
    Whole,
    /// A SkinData `SubMeshes` map: the beta's keys in their order, each with `Mesh` and `Materials` the mod's where
    /// the mod has the key and its other members the beta's, then the keys only the mod has, the mod's entries whole.
    SubMeshLooks,
}

/// What a player sees a field change as, on the Mods page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Names,
    Model,
    Materials,
    Portrait,
    Colours,
}

/// A class's look fields: (field, how it is taken, what it is).
pub type LookFields = &'static [(&'static str, Take, Part)];

/// SkinData's look fields: the fighter kind's meshes and materials (`MeshOverride`, `Materials`, each sub-mesh's
/// `Mesh` and `Materials`: the entry's `looks` and `skinSlots`), the ui and cosmetics kinds' name, icons and
/// portraits.
pub const SKIN_LOOKS: LookFields = &[
    ("DisplayName", Take::Whole, Part::Names),
    ("MeshOverride", Take::Whole, Part::Model),
    ("Materials", Take::Whole, Part::Materials),
    ("SubMeshes", Take::SubMeshLooks, Part::Materials),
    ("VariantIconMaterial", Take::Whole, Part::Portrait),
    ("VariantLocalPlayPortraitMaterial", Take::Whole, Part::Portrait),
    ("VariantUnlockedPortraitMaterial", Take::Whole, Part::Portrait),
    ("RewardThumbnail", Take::Whole, Part::Portrait),
    ("RewardThumbnailMaterial", Take::Whole, Part::Portrait),
];

/// CharacterData's fields only the look kinds read (the ui, shop and cosmetics kinds): its name, franchise and bio,
/// its colours and its portraits. Its Skins, Slug, MoveList, Class, arcade slugs, perks, taunts, mastery rewards and
/// montages stay the beta's (gamedata reads them, or they name what a match or the unlocks use).
pub const CHARACTER_LOOKS: LookFields = &[
    ("DisplayName", Take::Whole, Part::Names),
    ("Property", Take::Whole, Part::Names),
    ("Bio", Take::Whole, Part::Names),
    ("BackgroundColor", Take::Whole, Part::Colours),
    ("DisplayNameColor", Take::Whole, Part::Colours),
    ("CollectionsPortraitMaterial", Take::Whole, Part::Portrait),
    ("CharacterSelectPortraitMaterial", Take::Whole, Part::Portrait),
    ("CharacterSelectPortraitTexture", Take::Whole, Part::Portrait),
    ("EOGPortrait", Take::Whole, Part::Portrait),
    ("ArcadeProgressCharacterIconTexture", Take::Whole, Part::Portrait),
    ("RewardThumbnail", Take::Whole, Part::Portrait),
    ("RewardThumbnailMaterial", Take::Whole, Part::Portrait),
];

/// The parts the look fields `fields` change, each once, in the order the fields are.
pub fn parts_of(fields: &IndexSet<&'static str>) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    for (n, _, p) in SKIN_LOOKS.iter().chain(CHARACTER_LOOKS) {
        if fields.contains(n) && !out.contains(p) {
            out.push(*p);
        }
    }
    out
}

/// The look fields of a class by its name (`UObj::type_name`), `None` for a class the overlay leaves alone.
pub fn looks_of(type_name: &str) -> Option<LookFields> {
    match type_name {
        "SkinData" => Some(SKIN_LOOKS),
        "CharacterData" => Some(CHARACTER_LOOKS),
        _ => None,
    }
}

/// The classes whose packages the overlay takes the look fields of.
pub const LOOK_FIELD_CLASSES: &[&str] = &["/Script/MultiVersus.CharacterData", "/Script/MultiVersus.SkinData"];

/// The position of a property of declared name `name`.
fn position(p: &Props, name: &str) -> Option<usize> {
    p.keys().position(|k| member_name(k) == name)
}

/// A text the mod gives as the player's text shows it. UE 4.26 FTextLocalizationManager::GetDisplayString takes the
/// localized string of the text's namespace and key only when its entry's source string hash is the hash of the
/// text's own source string; otherwise the text's source string shows. A mod that keeps the beta's key with a new
/// source string shows its new string: the text is given as that string alone (a culture-invariant text), so a reader
/// that looks the key up in the player's table cannot find the beta's string. A text whose source the entry was made
/// from, or whose key the table lacks, stays as the mod has it. `beta`: the beta's value in the same place, when there
/// is one: a text with the beta's own source string is the beta's text, so a text the mod left as it was never
/// changes from the base store.
// Unverified: the rule is UE 4.26's FTextLocalizationManager source, not read in the build's exe; the hash
// (`source_hash`) is checked against the build's Game.locres (every CharacterData text of the roster matches).
pub fn shown_text(v: Value, beta: Option<&Value>, text: &LocresEntries) -> Value {
    match v {
        Value::Text(TextValue::Base { source, .. })
            if beta.is_some_and(|b| text_source(b).is_some_and(|s| s == source)) =>
        {
            beta.cloned().unwrap_or(Value::Null)
        }
        Value::Text(TextValue::Base { source, namespace, key }) => {
            let stale =
                text.get(&namespace).and_then(|n| n.get(&key)).is_some_and(|e| e.source_hash != source_hash(&source));
            if stale {
                Value::Text(TextValue::Invariant { source: Some(source) })
            } else {
                Value::Text(TextValue::Base { source, namespace, key })
            }
        }
        Value::Array(a) => {
            let b = match beta {
                Some(Value::Array(b)) => Some(b),
                _ => None,
            };
            Value::Array(
                a.into_iter().enumerate().map(|(i, x)| shown_text(x, b.and_then(|b| b.get(i)), text)).collect(),
            )
        }
        Value::Struct(p) => {
            let b = match beta {
                Some(Value::Struct(b)) => Some(b),
                _ => None,
            };
            Value::Struct(
                p.into_iter()
                    .map(|(k, x)| {
                        let bx = b.and_then(|b| b.get(&k));
                        (k, shown_text(x, bx, text))
                    })
                    .collect(),
            )
        }
        Value::Map(m) => {
            let b = match beta {
                Some(Value::Map(b)) => Some(b),
                _ => None,
            };
            Value::Map(
                m.into_iter()
                    .map(|(k, x)| {
                        let kd = format!("{k:?}");
                        let bx = b.and_then(|b| b.iter().find(|(bk, _)| format!("{bk:?}") == kd)).map(|(_, v)| v);
                        (k, shown_text(x, bx, text))
                    })
                    .collect(),
            )
        }
        v => v,
    }
}

/// A text's source string.
fn text_source(v: &Value) -> Option<&str> {
    match v {
        Value::Text(TextValue::Base { source, .. }) => Some(source),
        Value::Text(TextValue::Table { source, .. } | TextValue::Invariant { source }) => source.as_deref(),
        _ => None,
    }
}

/// A map key's string (a name).
fn key_of(v: &Value) -> Option<&str> {
    match v {
        Value::Str(s) => Some(s),
        _ => None,
    }
}

/// The beta's `SubMeshes` with each entry's `Mesh` and `Materials` the mod's where the mod's map has the same key
/// (in any case), then the mod's entries of the keys the beta's lacks (ApplySubMeshes visits the skin's own keys: one
/// whose tag names a pawn component sets that component's mesh, one that names none sets nothing).
fn sub_mesh_looks(beta: &Value, mods: &Value) -> Value {
    let (Value::Map(b), Value::Map(m)) = (beta, mods) else { return beta.clone() };
    let mut out: Vec<(Value, Value)> = b
        .iter()
        .map(|(k, v)| {
            let theirs = key_of(k).and_then(|kb| {
                m.iter().find(|(km, _)| key_of(km).is_some_and(|km| km.eq_ignore_ascii_case(kb))).map(|(_, x)| x)
            });
            let (Value::Struct(own), Some(Value::Struct(theirs))) = (v, theirs) else { return (k.clone(), v.clone()) };
            let mut own = own.clone();
            for name in ["Mesh", "Materials"] {
                let Some(x) = position(theirs, name).map(|i| theirs[i].clone()) else { continue };
                match position(&own, name) {
                    Some(i) => own[i] = x,
                    None => {
                        own.insert(name.into(), x);
                    }
                }
            }
            (k.clone(), Value::Struct(own))
        })
        .collect();
    for (km, v) in m {
        let known = key_of(km)
            .is_some_and(|km| b.iter().any(|(kb, _)| key_of(kb).is_some_and(|kb| kb.eq_ignore_ascii_case(km))));
        if !known {
            out.push((km.clone(), v.clone()));
        }
    }
    Value::Map(out)
}

/// The beta's properties with the mod's look fields over them: each field of `fields` the mod's object holds is the
/// mod's (taken as its [`Take`] says, its texts as [`shown_text`] shows them), every other property the beta's.
// Deviation: a look field the mod's object does not hold keeps the beta's value, where the build loading the mod's
// package would read the class default; a mod cooked for a later build lacks fields of the beta's class that way.
pub fn merge(fields: LookFields, beta: &Props, mods: &Props, text: &LocresEntries) -> Props {
    let mut out = beta.clone();
    for &(name, take, _) in fields {
        let Some(m) = position(mods, name).map(|i| &mods[i]) else { continue };
        let own = position(&out, name).map(|i| out[i].clone());
        let v = match take {
            Take::Whole => m.clone(),
            Take::SubMeshLooks => match &own {
                Some(b) => sub_mesh_looks(b, m),
                // no beta's map (an empty one is left out of the file): every entry is one only the mod has
                None => m.clone(),
            },
        };
        let v = shown_text(v, own.as_ref(), text);
        match position(&out, name) {
            Some(i) => out[i] = v,
            None => {
                out.insert(name.to_owned(), v);
            }
        }
    }
    out
}

/// A value whose references are the main cache's: each reference to an object the mod's cache read is found again by
/// its object path in `cache` (the same package files, the overlaid packages aside), else kept as a soft path of that
/// object path, which every reader takes as the same path.
fn rehome(cache: &PackageCache, mods: &PackageCache, v: &Value) -> Value {
    match v {
        Value::Ref(Some(r)) => {
            let path = r.object_path(mods);
            match cache.find(&path) {
                Ok(Some(found)) => Value::Ref(Some(found)),
                _ => match r {
                    Resolved::Script(s) => Value::Ref(Some(Resolved::Script(s.clone()))),
                    _ => {
                        let (asset, sub) = path.split_once(':').unwrap_or((&path, ""));
                        Value::SoftPath { asset: asset.to_owned(), sub: sub.to_owned() }
                    }
                },
            }
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| rehome(cache, mods, x)).collect()),
        Value::Struct(p) => Value::Struct(p.iter().map(|(k, x)| (k.clone(), rehome(cache, mods, x))).collect()),
        Value::Map(m) => Value::Map(m.iter().map(|(k, x)| (rehome(cache, mods, k), rehome(cache, mods, x))).collect()),
        v => v.clone(),
    }
}

/// A package base (lower-cased pak path without extension) of a mod (its place in the list given).
pub type ModBase = (usize, String);

/// The overlay a mod import's package cache reads through.
pub struct LookOverlay {
    /// The packages a mod gives the look fields of, each with the mod whose object the overlay reads (the last that
    /// gives it).
    bases: HashMap<String, usize>,
    /// The look tables a mod gives whole: their texts shown as the player's text shows them ([`shown_text`]).
    tables: HashSet<String>,
    /// A cache over the beta's paks with the mods' files, these packages included.
    mods: PackageCache,
    /// The player's Game.locres as the mods leave it.
    text: LocresEntries,
    /// Per mod's package, the look fields that differ from the beta's, as read.
    taken: Mutex<IndexMap<ModBase, IndexSet<&'static str>>>,
    /// Per mod's package whose object did not read: why (the beta's object stays).
    failed: Mutex<IndexMap<ModBase, String>>,
}

impl LookOverlay {
    pub fn new(
        bases: HashMap<String, usize>,
        tables: HashSet<String>,
        mods: PackageCache,
        text: LocresEntries,
    ) -> LookOverlay {
        LookOverlay {
            bases,
            tables,
            mods,
            text,
            taken: Mutex::new(IndexMap::new()),
            failed: Mutex::new(IndexMap::new()),
        }
    }

    /// Per mod's package the overlay served, the look fields that differ from the beta's in what the run read.
    pub fn taken(&self) -> IndexMap<ModBase, IndexSet<&'static str>> {
        self.taken.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The mods' packages whose object did not read, and why.
    pub fn failed(&self) -> IndexMap<ModBase, String> {
        self.failed.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn fail(&self, m: usize, base: &str, why: String) {
        self.failed.lock().unwrap_or_else(|e| e.into_inner()).entry((m, base.to_owned())).or_insert(why);
    }

    fn note(&self, m: usize, base: &str, fields: LookFields, cache: &PackageCache, beta: &Props, merged: &Props) {
        let one = |p: &Props, n: &str| {
            let v: Props = position(p, n).map(|i| (n.to_owned(), p[i].clone())).into_iter().collect();
            props_json(cache, &v)
        };
        let changed: Vec<&'static str> =
            fields.iter().filter(|(n, _, _)| one(beta, n) != one(merged, n)).map(|(n, _, _)| *n).collect();
        let mut t = self.taken.lock().unwrap_or_else(|e| e.into_inner());
        t.entry((m, base.to_owned())).or_default().extend(changed);
    }
}

impl std::fmt::Debug for LookOverlay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LookOverlay").field("bases", &self.bases).finish_non_exhaustive()
    }
}

impl ObjectOverlay for LookOverlay {
    fn over(&self, cache: &PackageCache, mut obj: UObj) -> UObj {
        let base = obj.pkg.path.to_lowercase();
        if self.tables.contains(&base) {
            let shown =
                |p: Props| -> Props { p.into_iter().map(|(k, v)| (k, shown_text(v, None, &self.text))).collect() };
            obj.props = shown(std::mem::take(&mut obj.props));
            obj.data = shown(std::mem::take(&mut obj.data));
            return obj;
        }
        let Some(&m) = self.bases.get(&base) else { return obj };
        let export = &obj.pkg.exports[obj.index];
        let Some(fields) = looks_of(&obj.type_name).filter(|_| export.outer == 0) else { return obj };
        // (a mod's package or object that does not read leaves the beta's object, and is the mod's failure)
        let pkg = match self.mods.get(&obj.pkg.path) {
            Ok(Some(p)) => p,
            Ok(None) => return obj,
            Err(e) => {
                self.fail(m, &base, e.to_string());
                return obj;
            }
        };
        let Some(j) = pkg.exports.iter().position(|e| e.outer == 0 && e.object_name == export.object_name) else {
            self.fail(m, &base, format!("no export {}", export.object_name));
            return obj;
        };
        let theirs = self.mods.object(&pkg, j);
        // (an issue the beta's object has too is the port's reader, not the mod)
        let bad = theirs.issues.iter().find(|i| {
            matches!(i.kind, IssueKind::Read) || !obj.issues.iter().any(|b| b.kind == i.kind && b.message == i.message)
        });
        if let Some(i) = bad {
            self.fail(m, &base, i.message.clone());
            return obj;
        }
        // (only the look fields' references are found again: the rest is thrown away)
        let theirs: Props = theirs
            .props
            .iter()
            .filter(|(k, _)| fields.iter().any(|(n, _, _)| member_name(k) == *n))
            .map(|(k, v)| (k.clone(), rehome(cache, &self.mods, v)))
            .collect();
        let merged = merge(fields, &obj.props, &theirs, &self.text);
        self.note(m, &base, fields, cache, &obj.props, &merged);
        obj.props = merged;
        obj
    }
}

#[cfg(test)]
mod tests {
    use mvs_uasset::locres::LocresEntry;

    use super::*;

    fn text(source: &str, key: &str) -> Value {
        Value::Text(TextValue::Base { source: source.into(), namespace: String::new(), key: key.into() })
    }

    fn table(key: &str, source: &str, string: &str) -> LocresEntries {
        let mut t = LocresEntries::new();
        t.entry(String::new())
            .or_default()
            .insert(key.into(), LocresEntry { source_hash: source_hash(source), string: string.into() });
        t
    }

    fn props(p: &[(&str, Value)]) -> Props {
        p.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect()
    }

    fn s(v: &str) -> Value {
        Value::Str(v.into())
    }

    fn sub(mesh: &str, mat: &str) -> Value {
        Value::Struct(props(&[("Mesh", s(mesh)), ("Materials", Value::Array(vec![s(mat)])), ("Tags", s("T"))]))
    }

    #[test]
    fn the_source_hash_is_the_builds() {
        // the hashes Game.locres holds for these source strings (FCrc::StrCrc32 over UTF-16 units)
        assert_eq!(source_hash("Finn"), 0x3a37_b06b);
        assert_eq!(source_hash("Adventure Time\u{2122}"), 0xda1e_3e42);
    }

    #[test]
    fn a_skin_takes_the_mods_looks_and_keeps_the_betas_gameplay() {
        let beta = props(&[
            ("Slug", s("skin_finn_default")),
            ("AudioName", s("Finn")),
            ("MeshOverride", s("/Game/Finn/Mesh.Mesh")),
            ("Materials", Value::Array(vec![s("/Game/Finn/M.M")])),
            ("SubMeshes", Value::Map(vec![(s("SwordMesh"), sub("/Game/Finn/Sword", "/Game/Finn/SwordM"))])),
            ("CharacterScale", s("beta")),
            ("DisplayName", text("Finn", "K")),
            ("VariantIconMaterial", s("/Game/Finn/Icon.Icon")),
        ]);
        let mods = props(&[
            ("Slug", s("skin_sonic")),
            ("AudioName", s("Sonic")),
            ("MeshOverride", s("/Game/Sonic/Mesh.Mesh")),
            ("Materials", Value::Array(vec![s("/Game/Sonic/M.M")])),
            (
                "SubMeshes",
                Value::Map(vec![
                    (s("swordmesh"), sub("/Game/Sonic/Sword", "/Game/Sonic/SwordM")),
                    (s("Extra"), sub("/Game/Sonic/Extra", "/Game/Sonic/ExtraM")),
                ]),
            ),
            ("CharacterScale", s("mod")),
            ("DisplayName", text("Sonic", "K")),
        ]);
        let m = merge(SKIN_LOOKS, &beta, &mods, &table("K", "Finn", "Finn"));
        let str_at = |n: &str| match &m[n] {
            Value::Str(x) => x.clone(),
            v => panic!("{n}: {v:?}"),
        };
        // gameplay: the beta's; the mesh: the mod's
        assert_eq!(str_at("Slug"), "skin_finn_default");
        assert_eq!(str_at("AudioName"), "Finn");
        assert_eq!(str_at("MeshOverride"), "/Game/Sonic/Mesh.Mesh");
        assert_eq!(str_at("CharacterScale"), "beta");
        // looks: the mod's; a look field the mod lacks keeps the beta's
        assert!(matches!(&m["Materials"], Value::Array(a) if matches!(&a[0], Value::Str(x) if x == "/Game/Sonic/M.M")));
        assert_eq!(str_at("VariantIconMaterial"), "/Game/Finn/Icon.Icon");
        // sub-meshes: the beta's keys with the mod's meshes and materials, then the key only the mod has
        let Value::Map(subs) = &m["SubMeshes"] else { panic!() };
        assert_eq!(subs.len(), 2);
        assert!(matches!(&subs[0].0, Value::Str(x) if x == "SwordMesh"));
        assert!(matches!(&subs[1].0, Value::Str(x) if x == "Extra"));
        let Value::Struct(sw) = &subs[0].1 else { panic!() };
        assert!(matches!(&sw["Mesh"], Value::Str(x) if x == "/Game/Sonic/Sword"));
        assert!(
            matches!(&sw["Materials"], Value::Array(a) if matches!(&a[0], Value::Str(x) if x == "/Game/Sonic/SwordM"))
        );
        assert!(matches!(&sw["Tags"], Value::Str(x) if x == "T"));
        // the beta's key with a new source string: shown as the mod's string
        assert!(matches!(&m["DisplayName"], Value::Text(TextValue::Invariant { source: Some(x) }) if x == "Sonic"));
        // the beta's order of properties
        assert_eq!(m.keys().collect::<Vec<_>>(), beta.keys().collect::<Vec<_>>());
    }

    #[test]
    fn a_skin_without_the_betas_sub_meshes_takes_the_mods_whole() {
        // UE leaves an empty map out of the file: the beta's skin has no SubMeshes property
        let beta = props(&[("Slug", s("skin_superman_s01")), ("MeshOverride", s("/Game/Superman/S01.S01"))]);
        let mods = props(&[("SubMeshes", Value::Map(vec![(s("Cape"), sub("/Game/Mod/Cape", "/Game/Mod/CapeM"))]))]);
        let m = merge(SKIN_LOOKS, &beta, &mods, &LocresEntries::new());
        let Value::Map(subs) = &m["SubMeshes"] else { panic!("{m:?}") };
        assert_eq!(subs.len(), 1);
        assert!(matches!(&subs[0].0, Value::Str(x) if x == "Cape"));
        let Value::Struct(cape) = &subs[0].1 else { panic!() };
        assert!(matches!(&cape["Mesh"], Value::Str(x) if x == "/Game/Mod/Cape"));
        assert!(matches!(&cape["Tags"], Value::Str(x) if x == "T"));
    }

    #[test]
    fn a_text_shows_the_table_only_for_its_own_source() {
        let t = table("K", "Sonic", "Sonic!");
        // the entry made from this source: kept for the table's string
        assert!(matches!(shown_text(text("Sonic", "K"), None, &t), Value::Text(TextValue::Base { .. })));
        // a key the table lacks: kept (the source shows)
        assert!(matches!(shown_text(text("Sonic", "Other"), None, &t), Value::Text(TextValue::Base { .. })));
        // a stale entry: the source alone
        assert!(matches!(
            shown_text(text("Knuckles", "K"), None, &t),
            Value::Text(TextValue::Invariant { source: Some(x) }) if x == "Knuckles"
        ));
    }

    #[test]
    fn a_text_with_the_betas_source_is_the_betas() {
        let t = table("K", "Finn", "Finn");
        // the mod's own key over the beta's source: the beta's text, so nothing changes from the base store
        let beta = text("Finn", "K");
        assert!(matches!(
            shown_text(text("Finn", "K9"), Some(&beta), &t),
            Value::Text(TextValue::Base { key, .. }) if key == "K"
        ));
        // in a struct, by member
        let b = Value::Struct(props(&[("Name", beta.clone())]));
        let m = Value::Struct(props(&[("Name", text("Finn", "K9"))]));
        let Value::Struct(out) = shown_text(m, Some(&b), &t) else { panic!() };
        assert!(matches!(&out["Name"], Value::Text(TextValue::Base { key, .. }) if key == "K"));
    }

    #[test]
    fn a_character_keeps_its_skins_and_ids() {
        let beta = props(&[
            ("Skins", Value::Array(vec![s("a"), s("b")])),
            ("Slug", s("character_finn")),
            ("DisplayName", text("Finn", "K1")),
            ("Property", text("Adventure Time", "K2")),
        ]);
        let mods = props(&[
            ("Skins", Value::Array(vec![s("a")])),
            ("Slug", s("character_sonic")),
            ("DisplayName", text("Sonic", "K9")),
            ("Property", text("Sonic The Hedgehog", "K2")),
        ]);
        let m = merge(CHARACTER_LOOKS, &beta, &mods, &table("K2", "Adventure Time", "Adventure Time"));
        assert!(matches!(&m["Skins"], Value::Array(a) if a.len() == 2));
        assert!(matches!(&m["Slug"], Value::Str(x) if x == "character_finn"));
        // a new key: the text as the mod has it (its source shows)
        assert!(matches!(&m["DisplayName"], Value::Text(TextValue::Base { source, .. }) if source == "Sonic"));
        assert!(
            matches!(&m["Property"], Value::Text(TextValue::Invariant { source: Some(x) }) if x == "Sonic The Hedgehog")
        );
    }

    #[test]
    fn the_same_object_is_the_betas() {
        let beta = props(&[("DisplayName", text("Finn", "K")), ("Slug", s("x"))]);
        let m = merge(SKIN_LOOKS, &beta, &beta, &table("K", "Finn", "Finn"));
        assert!(matches!(&m["DisplayName"], Value::Text(TextValue::Base { source, .. }) if source == "Finn"));
        assert_eq!(m.len(), beta.len());
    }
}
