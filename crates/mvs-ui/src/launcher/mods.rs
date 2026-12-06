//! (the port's own) The Mods page's facts: the mods list (`mods.json`), each mod's size and what the last mod
//! import made of it (`mvs_pak::mods::ModReport`), as the page draws them. The app keeps the list and the folder
//! watch; `rows` words what the report says.

use mvs_pak::mods::{ModFailure, ModLeftOut, ModList, ModReport, display_name};

use super::{Note, words as w};

/// Where the mod layer stands against the list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Applied {
    /// The layer is the list's: the game shows these mods.
    #[default]
    Current,
    /// The list changed since the layer was built: Play applies it first, or Apply now.
    Pending,
    /// The mod import runs.
    Applying,
    /// The last apply failed: why (Play without mods is offered).
    Failed(String),
}

/// One mod of the page's list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModRow {
    /// Its file in the mods folder (the list's key).
    pub file: String,
    pub name: String,
    pub on: bool,
    /// Its size, worded.
    pub size: String,
    /// The layer was built from this file as it is now: `changes` and `files` are the report's.
    pub applied: bool,
    /// What it changes, as a line ("Shaggy: model, textures"); empty when the report names nothing.
    pub changes: String,
    /// Refused whole: why (the 2024 game's mods, a pak that does not read).
    pub refused: Option<String>,
    /// Its gameplay files, ignored.
    pub gameplay: Vec<String>,
    /// It gives a fighter's or a skin's data whose looks differ from the beta's: only those are taken.
    pub looks: bool,
    /// Its files whose build failed, and why.
    pub failures: Vec<ModFailure>,
    /// Its parts that do not load, left out of what it changes, and why.
    pub left_out: Vec<ModLeftOut>,
    /// Its clashes with other mods, worded: the one that wins named first.
    pub clashes: Vec<String>,
    /// Its files and what each is (`path`, `part`), for the opened mod.
    pub files: Vec<(String, String)>,
}

impl ModRow {
    /// Whether the row carries a problem mark.
    pub fn marked(&self) -> bool {
        self.refused.is_some()
            || !self.gameplay.is_empty()
            || !self.failures.is_empty()
            || !self.left_out.is_empty()
            || !self.clashes.is_empty()
    }
}

/// The Mods page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModsView {
    /// The "Use mods" switch.
    pub use_mods: bool,
    /// The mods folder, as shown beside its buttons.
    pub folder: String,
    pub rows: Vec<ModRow>,
    pub applied: Applied,
    /// Lines of what the last add did (a mod added, a zip's files left in it, a file refused) and of the folder's
    /// problems (a mod inside a folder of its own).
    pub notes: Vec<Note>,
    /// The mods that are on, with the switch on (Home's "N mods on").
    pub on: usize,
}

/// The facts of one mod file the page lists besides the report's: its bytes, and whether a `.utoc` or `.ucas`
/// beside it marks it as a mod for the 2024 game (UE5's IoStore files, which the beta never had).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModFile {
    pub file: String,
    pub bytes: u64,
    pub relaunch: bool,
}

/// The list's rows: each mod of `list` with its facts of `files` and what `report` says of it. A mod counts as
/// applied when the report names its file with the bytes it has now; a mod that loses a file to a mod below it,
/// and the one that wins, both carry the clash.
pub fn rows(list: &ModList, files: &[ModFile], report: Option<&ModReport>) -> Vec<ModRow> {
    let info = |file: &str| report.and_then(|r| r.mods.iter().find(|m| m.file.eq_ignore_ascii_case(file)));
    let name_of = |file: &str| display_name(file);
    list.mods
        .iter()
        .map(|e| {
            let f = files.iter().find(|f| f.file.eq_ignore_ascii_case(&e.file));
            let bytes = f.map_or(0, |f| f.bytes);
            let mut row = ModRow {
                file: e.file.clone(),
                name: name_of(&e.file),
                on: e.on,
                size: w::size(bytes),
                ..ModRow::default()
            };
            if f.is_some_and(|f| f.relaunch) {
                row.refused = Some(w::MOD_2024.to_owned());
            }
            // (the report names a mod by its file name alone; a mod in a folder of its own is listed with the folder)
            let leaf = e.file.rsplit(['/', '\\']).next().unwrap_or(&e.file);
            let Some(m) = info(leaf).filter(|m| m.bytes == bytes) else { return row };
            row.applied = true;
            row.changes = m
                .changes
                .iter()
                .map(|t| format!("{}: {}", t.name, t.parts.join(", ")))
                .collect::<Vec<_>>()
                .join(" \u{b7} ");
            if row.refused.is_none() {
                row.refused = m.refused.clone();
            }
            row.gameplay = m.gameplay.clone();
            row.looks = m.looks.iter().any(|(_, fields)| !fields.is_empty());
            row.failures = m.failures.clone();
            row.left_out = m.left_out.clone();
            row.files = m.files.clone();
            // (its losses to mods below it: by winner, the parts of the paths it loses)
            let mut losses: Vec<(String, Vec<String>)> = Vec::new();
            for (path, winner) in &m.overridden {
                let part = part_of(&m.files, path);
                match losses.iter_mut().find(|(wf, _)| wf.eq_ignore_ascii_case(winner)) {
                    Some((_, parts)) => push_new(parts, part),
                    None => losses.push((winner.clone(), vec![part])),
                }
            }
            let target = (m.changes.len() == 1).then(|| m.changes[0].name.as_str());
            for (winner, parts) in losses {
                let what = w::whose(target, &parts.join(", "));
                row.clashes.push(w::wins_over(&name_of(&winner), &row.name, &what));
            }
            // (its wins over mods above it)
            if let Some(r) = report {
                for other in r.mods.iter().filter(|o| !o.file.eq_ignore_ascii_case(leaf)) {
                    let mut parts = Vec::new();
                    for (path, winner) in &other.overridden {
                        if winner.eq_ignore_ascii_case(leaf) {
                            push_new(&mut parts, part_of(&other.files, path));
                        }
                    }
                    if !parts.is_empty() {
                        let target = (other.changes.len() == 1).then(|| other.changes[0].name.as_str());
                        let what = w::whose(target, &parts.join(", "));
                        row.clashes.push(w::wins_over(&row.name, &name_of(&other.file), &what));
                    }
                }
            }
            row
        })
        .collect()
}

/// The part a file of a mod is (`files`' entry for `path`), else the word for a file.
fn part_of(files: &[(String, String)], path: &str) -> String {
    files
        .iter()
        .find(|(p, _)| p.eq_ignore_ascii_case(path))
        .map_or_else(|| "files".to_owned(), |(_, part)| part.clone())
}

fn push_new(list: &mut Vec<String>, s: String) {
    if !list.contains(&s) {
        list.push(s);
    }
}

/// The mods on: none while the switch is off.
pub fn on_count(list: &ModList) -> usize {
    if list.use_mods { list.mods.iter().filter(|m| m.on).count() } else { 0 }
}

#[cfg(test)]
mod tests {
    use mvs_pak::mods::{ModEntry, ModInfo, ModTarget};

    use super::*;

    fn list(files: &[&str]) -> ModList {
        ModList { use_mods: true, mods: files.iter().map(|f| ModEntry { file: (*f).into(), on: true }).collect() }
    }

    fn file(f: &str, bytes: u64) -> ModFile {
        ModFile { file: f.into(), bytes, relaunch: false }
    }

    /// Before an apply a mod shows its name and size only; the report's facts once the layer was built from the file
    /// as it is; a file changed since is not applied again.
    #[test]
    fn a_mod_reads_from_the_report_once_applied() {
        let l = list(&["Luffy_P.pak"]);
        let files = [file("Luffy_P.pak", 4_184_095)];
        let r = rows(&l, &files, None);
        assert_eq!((r[0].name.as_str(), r[0].size.as_str(), r[0].applied), ("Luffy", "4 MB", false));
        let report = ModReport {
            mods: vec![ModInfo {
                file: "Luffy_P.pak".into(),
                bytes: 4_184_095,
                changes: vec![ModTarget { key: "shaggy".into(), name: "Shaggy".into(), parts: vec!["model".into()] }],
                files: vec![("/Game/A".into(), "model".into())],
                gameplay: vec!["/Game/BP".into()],
                ..ModInfo::default()
            }],
        };
        let r = rows(&l, &files, Some(&report));
        assert!(r[0].applied && r[0].marked());
        assert_eq!(r[0].changes, "Shaggy: model");
        let r = rows(&l, &[file("Luffy_P.pak", 9)], Some(&report));
        assert!(!r[0].applied && r[0].changes.is_empty() && !r[0].marked());
        // a mod in a folder of its own is the report's by its file name
        let l2 = list(&["Luffy/Luffy_P.pak"]);
        let r = rows(&l2, &[file("Luffy/Luffy_P.pak", 4_184_095)], Some(&report));
        assert!(r[0].applied, "applied from a folder of its own");
        assert_eq!(r[0].changes, "Shaggy: model");
        // a 2024 game's mod is refused before any apply
        let r = rows(&l, &[ModFile { relaunch: true, ..file("Luffy_P.pak", 9) }], None);
        assert_eq!(r[0].refused.as_deref(), Some(w::MOD_2024));
    }

    /// Two mods that replace the same thing: both marked, the winner named on each.
    #[test]
    fn a_clash_marks_both_mods() {
        let l = list(&["buffww_P.pak", "Link_P.pak"]);
        let files = [file("buffww_P.pak", 10), file("Link_P.pak", 20)];
        let ww = || vec![ModTarget { key: "wonder_woman".into(), name: "Wonder Woman".into(), parts: vec![] }];
        let report = ModReport {
            mods: vec![
                ModInfo {
                    file: "buffww_P.pak".into(),
                    bytes: 10,
                    changes: ww(),
                    files: vec![("/Game/WW/Mesh".into(), "model".into()), ("/Game/WW/T".into(), "textures".into())],
                    overridden: vec![("/Game/WW/Mesh".into(), "Link_P.pak".into())],
                    ..ModInfo::default()
                },
                ModInfo {
                    file: "Link_P.pak".into(),
                    bytes: 20,
                    changes: ww(),
                    files: vec![("/Game/WW/Mesh".into(), "model".into())],
                    ..ModInfo::default()
                },
            ],
        };
        let r = rows(&l, &files, Some(&report));
        let said = "Link wins over buffww: Wonder Woman's model";
        assert_eq!(r[0].clashes, [said]);
        assert_eq!(r[1].clashes, [said]);
        assert_eq!(on_count(&l), 2);
        assert_eq!(on_count(&ModList { use_mods: false, ..l }), 0);
    }
}
