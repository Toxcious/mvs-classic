//! Small, display-only offers for the Mods page. Gameplay uses the checked roster and draw.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{MAX_FIGHTERS, MAX_NAME, is_fighter_key};
use crate::agreement::{digest, external_revision, package_id};
use crate::names::name_showable;

pub const MAX_MOD_ROWS: usize = MAX_FIGHTERS;
/// One offer per member, below the same transport limit as a matchmaking ticket.
pub const LOBBY_BYTES: usize = crate::p2p_frame::MAX_JOINED;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModRow {
    pub id: String,
    pub name: String,
    pub revision: String,
}

impl ModRow {
    pub fn new(id: &str, name: &str, revision: &str) -> Self {
        let display: String = name.trim().chars().take(MAX_NAME).collect();
        let name = if name_showable(&display) && !display.is_empty() {
            display.trim_end().to_owned()
        } else {
            id.chars().take(MAX_NAME).collect()
        };
        Self { id: id.into(), name, revision: revision.into() }
    }

    fn valid(&self, kind: ModKind) -> bool {
        !self.name.is_empty()
            && self.name.chars().count() <= MAX_NAME
            && self.name.trim() == self.name
            && name_showable(&self.name)
            && digest(&self.revision)
            && match kind {
                ModKind::Fighter => is_fighter_key(&self.id),
                ModKind::Stage => self.id == "map_custom_moonbridge" || external_revision(&self.id, &self.revision),
                ModKind::Rule => package_id(&self.id),
            }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LobbyMods {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<ModRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<ModRow>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
}

impl LobbyMods {
    pub fn is_empty(&self) -> bool {
        self.stages.is_empty() && self.rules.is_empty() && !self.more
    }

    fn valid(&self) -> bool {
        valid_list(&self.stages, ModKind::Stage) && valid_list(&self.rules, ModKind::Rule)
    }

    pub(crate) fn check_report(&mut self, fighters: &mut Vec<ModRow>) {
        if !self.valid() || !valid_list(fighters, ModKind::Fighter) {
            fighters.clear();
            *self = Self::default();
        }
    }
}

fn valid_list(rows: &[ModRow], kind: ModKind) -> bool {
    let mut ids = BTreeSet::new();
    rows.len() <= MAX_MOD_ROWS && rows.iter().all(|r| r.valid(kind) && ids.insert(&r.id))
}

pub fn mods_admission(value: Option<&Value>) -> Option<LobbyMods> {
    let Some(value) = value else { return Some(LobbyMods::default()) };
    value.as_object()?;
    let mut mods = LobbyMods::deserialize(value).ok()?;
    if !mods.valid() {
        return None;
    }
    mods.stages.sort_by(|a, b| a.id.cmp(&b.id));
    mods.rules.sort_by(|a, b| a.id.cmp(&b.id));
    Some(mods)
}

pub(crate) fn read_mods<'de, D: serde::Deserializer<'de>>(de: D) -> Result<LobbyMods, D::Error> {
    let value = Value::deserialize(de)?;
    mods_admission(Some(&value)).ok_or_else(|| serde::de::Error::custom("invalid lobby mods"))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModKind {
    #[default]
    Fighter,
    Stage,
    Rule,
}

/// Room preferences travel with the lobby across leader changes. A version
/// change never re-enables a package the leader turned off.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ModKey {
    pub kind: ModKind,
    pub id: String,
}

pub const MAX_DISABLED_MODS: usize = 3 * MAX_MOD_ROWS;

pub fn mod_disabled(disabled: &[ModKey], kind: ModKind, id: &str) -> bool {
    disabled.iter().any(|key| key.kind == kind && key.id == id)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LobbyMod {
    pub kind: ModKind,
    pub id: String,
    pub name: String,
    pub lacks: Vec<String>,
    pub differs: Vec<String>,
    /// Players whose lists ended before this id. Never name them as missing it.
    pub unconfirmed: Vec<String>,
}

impl LobbyMod {
    pub fn ready(&self) -> bool {
        self.unconfirmed.is_empty() && self.lacks.is_empty() && self.differs.is_empty()
    }
}

/// Compare each seat with the leader's selection when present, otherwise the first seated copy.
/// A selected package stage can fall beyond every member's advertised inventory.
pub fn lobby_mod_rows(
    offers: &BTreeMap<String, (Vec<ModRow>, LobbyMods)>,
    seated: &[String],
    selected: &LobbyMods,
) -> Vec<LobbyMod> {
    if offers.is_empty() {
        return Vec::new();
    }
    let mut by_mod = BTreeMap::new();
    for (id, (fighters, mods)) in offers {
        for (kind, rows) in [(ModKind::Fighter, fighters), (ModKind::Stage, &mods.stages), (ModKind::Rule, &mods.rules)]
        {
            for row in rows {
                by_mod.entry((kind, &row.id)).or_insert_with(BTreeMap::new).insert(id, row);
            }
        }
    }
    let mut selected_by_key = BTreeMap::new();
    for stage in &selected.stages {
        by_mod.entry((ModKind::Stage, &stage.id)).or_default();
        selected_by_key.insert((ModKind::Stage, &stage.id), stage);
    }
    for rule in &selected.rules {
        selected_by_key.insert((ModKind::Rule, &rule.id), rule);
    }
    let mut result = Vec::new();
    for ((kind, id), copies) in by_mod {
        let first = seated.iter().find_map(|p| copies.get(p)).or_else(|| copies.values().next()).copied();
        let Some(reference) = selected_by_key.get(&(kind, id)).copied().or(first) else { continue };
        // A selected rule carries no title. Prefer an advertised name for the chosen revision.
        let display = first
            .filter(|r| r.revision == reference.revision)
            .or_else(|| copies.values().copied().find(|r| r.revision == reference.revision))
            .or(first)
            .unwrap_or(reference);
        let mut row = LobbyMod { kind, id: id.clone(), name: display.name.clone(), ..Default::default() };
        for player in seated {
            match copies.get(player) {
                None => {
                    // The client sends the first 64 by id for stages and rules. Fighters
                    // are always complete. The separate gameplay checks have no such cutoff.
                    let omitted = offers.get(player).is_some_and(|(_, mods)| {
                        let list = match kind {
                            ModKind::Fighter => return false,
                            ModKind::Stage => &mods.stages,
                            ModKind::Rule => &mods.rules,
                        };
                        mods.more && list.len() == MAX_MOD_ROWS && list.last().is_some_and(|last| &last.id < id)
                    });
                    if omitted {
                        row.unconfirmed.push(player.clone());
                    } else {
                        row.lacks.push(player.clone());
                    }
                }
                Some(other) if other.revision != reference.revision => row.differs.push(player.clone()),
                Some(_) => {}
            }
        }
        result.push(row);
    }
    result.sort_by(|a, b| (a.kind, !a.ready(), &a.name).cmp(&(b.kind, !b.ready(), &b.name)));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_shows_the_union_but_only_seats_affect_availability() {
        let row = |id: &str, c: &str| ModRow::new(id, id, &c.repeat(64));
        let own = LobbyMods { stages: vec![row("map_stage_sea", "a")], rules: vec![row("pace", "e")], more: false };
        let guest = LobbyMods { stages: vec![row("map_stage_sea", "b")], ..LobbyMods::default() };
        let offers = BTreeMap::from([
            ("a".into(), (vec![row("mod.x.cat", "a")], own)),
            ("b".into(), (vec![row("mod.x.cat", "a")], guest)),
            ("c".into(), (vec![row("mod.x.cat", "f"), row("mod.x.dog", "c")], LobbyMods::default())),
        ]);
        let list = lobby_mod_rows(&offers, &["a".into(), "b".into()], &LobbyMods::default());
        assert_eq!(list.len(), 4);
        assert!(list[0].ready());
        assert_eq!(list[1].lacks, ["a", "b"]);
        assert_eq!(list[2].differs, ["b"]);
        assert_eq!(list[3].lacks, ["b"]);

        // A stage reported by another member may fall beyond a long list's cutoff.
        let mut offers = offers;
        let (_, catalog) = offers.get_mut("b").unwrap();
        catalog.stages = (0..MAX_MOD_ROWS).map(|i| row(&format!("map_stage_demo_{i:02}"), "a")).collect();
        catalog.more = true;
        let report = lobby_mod_rows(&offers, &["a".into(), "b".into()], &LobbyMods::default());
        let sea = report.iter().find(|r| r.id == "map_stage_sea").unwrap();
        assert_eq!(sea.unconfirmed, ["b"]);
        assert!(sea.lacks.is_empty() && !sea.ready());
        assert_eq!(report.iter().find(|r| r.id == "pace").unwrap().lacks, ["b"]);

        // Neither list reaches the leader's stage, but it is still a choice the room can turn off.
        offers.remove("a");
        offers.remove("c");
        let selected =
            LobbyMods { stages: vec![ModRow::new("map_stage_sea", "Sea", &"a".repeat(64))], ..Default::default() };
        let report = lobby_mod_rows(&offers, &["b".into()], &selected);
        let sea = report.iter().find(|r| r.id == "map_stage_sea").unwrap();
        assert_eq!(sea.name, "Sea");
        assert_eq!(sea.unconfirmed, ["b"]);
        assert!(sea.lacks.is_empty() && !sea.ready());
        assert!(lobby_mod_rows(&BTreeMap::new(), &[], &selected).is_empty());
    }
}
