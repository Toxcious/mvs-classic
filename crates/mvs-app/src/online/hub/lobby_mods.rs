//! The lobby report is for display. It includes enabled packages outside the
//! leader's selection. Only the pre-match roster and checked draw can start a game.

use std::collections::BTreeMap;
use std::sync::Arc;

use mvs_protocol::agreement::{Agreement, Check};
use mvs_protocol::fighters::{LobbyMod, LobbyMods, MAX_MOD_ROWS, ModRow, lobby_mod_rows};
use mvs_protocol::lobby_rules::LobbyData;
use mvs_stage::package::{self, Package};

pub(super) fn inventory() -> LobbyMods {
    enabled(package::active(), crate::rules::catalog())
}

fn enabled(stages: &[Package], rules: &crate::rules::Catalog) -> LobbyMods {
    let stages = stages.iter().map(|s| ModRow::new(&s.map, &s.name, &s.digest)).collect();
    let rules = rules
        .entries
        .iter()
        .filter(|r| r.enabled && rules.check(&r.reference()) == Check::Available)
        .map(|r| ModRow::new(&r.id, &r.name, &r.revision))
        .collect();
    bounded(stages, rules)
}

fn bounded(mut stages: Vec<ModRow>, mut rules: Vec<ModRow>) -> LobbyMods {
    let more = stages.len() > MAX_MOD_ROWS || rules.len() > MAX_MOD_ROWS;
    for rows in [&mut stages, &mut rules] {
        rows.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        rows.truncate(MAX_MOD_ROWS);
    }
    LobbyMods { stages, rules, more }
}

#[derive(Default)]
pub(super) struct Report {
    offers: BTreeMap<String, (Vec<ModRow>, LobbyMods)>,
    seated: Vec<String>,
    selected: LobbyMods,
    pub(super) rows: Arc<[LobbyMod]>,
    pub(super) more: bool,
}

impl Report {
    // The host sends membership first. A member with no mods needs no separate message.
    pub(super) fn state(&mut self, data: &LobbyData) {
        let players = data.teams.iter().flatten().filter(|p| !p.is_bot);
        let seated: Vec<_> = players.clone().map(|p| p.account_id.clone()).collect();
        let members = players.chain(data.spectators.iter().filter(|p| !p.is_bot));
        let before = self.offers.len();
        self.offers.retain(|id, _| members.clone().any(|p| p.account_id == *id));
        let left = before != self.offers.len();
        for p in members {
            self.offers.entry(p.account_id.clone()).or_default();
        }
        if left || before != self.offers.len() || seated != self.seated {
            self.seated = seated;
            self.refresh();
        }
    }

    pub(super) fn offer(&mut self, id: &str, fighters: &[ModRow], mods: &LobbyMods) {
        let Some(old) = self.offers.get_mut(id) else { return };
        if old.0 != fighters || &old.1 != mods {
            old.0 = fighters.to_vec();
            old.1.clone_from(mods);
            self.refresh();
        }
    }

    /// Only changes to the chosen copies affect this report. A weather or settings change
    /// leaves it intact. Keep the original rule choices even when a check removed a rule.
    pub(super) fn agreement(&mut self, agreement: &Agreement) {
        let stages = agreement
            .proposal
            .stages
            .iter()
            .filter_map(|s| Some(ModRow::new(&s.map, &s.name, s.revision.as_deref()?)))
            .collect();
        let rules = agreement.selected_rules().iter().map(|r| ModRow::new(&r.id, &r.id, &r.revision)).collect();
        let selected = LobbyMods { stages, rules, more: false };
        if self.selected != selected {
            self.selected = selected;
            self.refresh();
        }
    }

    fn refresh(&mut self) {
        self.more = self.offers.values().any(|(_, mods)| mods.more);
        // Keep the rotation when its owner leaves. The selection alone shouldn't
        // keep the Mods button visible in a room with no enabled packages.
        self.rows = if self.offers.values().all(|(fighters, mods)| fighters.is_empty() && mods.is_empty()) {
            Arc::default()
        } else {
            lobby_mod_rows(&self.offers, &self.seated, &self.selected).into()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_protocol::lobby_rules::LobbyRules;
    use std::path::Path;

    #[test]
    fn report_shows_only_enabled_packages_and_marks_a_shortened_list() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/rules");
        let rules = crate::rules::scan_for_play(&folder, |entry| !entry.mode);
        let stage = package::included();
        let offer = enabled(std::slice::from_ref(stage), &rules);
        assert_eq!(offer.stages, [ModRow::new(&stage.map, &stage.name, &stage.digest)]);
        assert_eq!(offer.rules.len(), 1);
        assert!(!offer.more);
        assert!(
            rules.entries.iter().any(|r| !r.mode && r.id == offer.rules[0].id && r.revision == offer.rules[0].revision)
        );
        let mut stages = vec![offer.stages[0].clone(); MAX_MOD_ROWS + 1];
        for (i, row) in stages.iter_mut().rev().enumerate() {
            row.id = format!("map_stage_demo_{i:03}");
        }
        let offer = bounded(stages, offer.rules);
        assert!(offer.more);
        assert_eq!(offer.stages.len(), MAX_MOD_ROWS);
        assert_eq!(offer.stages[0].id, "map_stage_demo_000");
        assert_eq!(offer.rules.len(), 1);
    }

    #[test]
    fn selected_copies_stay_the_reference_when_the_leader_spectates() {
        use mvs_protocol::agreement::{Proposal, RuleRef, StageRef};

        let mut lobby = LobbyRules::new();
        for id in ["a", "c", "b"] {
            assert!(lobby.add_player(id, id, ""));
        }
        let mut report = Report::default();
        report.state(&lobby.data());
        let mut agreement = Agreement {
            generation: 1,
            players: vec!["a".into(), "c".into(), "b".into()],
            teams: vec![0, 1, 0],
            shape: lobby.match_shape(),
            proposal: Proposal {
                stages: vec![
                    StageRef { map: "map_a".into(), ..Default::default() },
                    StageRef {
                        map: "map_stage_demo".into(),
                        name: "Demo".into(),
                        revision: Some("a".repeat(64)),
                        ..Default::default()
                    },
                ],
                rules: Vec::new(),
            },
            selected_rules: Some(vec![RuleRef { id: "pace".into(), revision: "a".repeat(64), ..Default::default() }]),
        };
        report.agreement(&agreement);
        assert!(report.rows.is_empty(), "a selected stage alone must not open the Mods page");
        let copies = |revision: &str| LobbyMods {
            stages: vec![ModRow::new("map_stage_demo", "Demo", &revision.repeat(64))],
            rules: vec![ModRow::new("pace", "Pace", &revision.repeat(64))],
            more: false,
        };
        for (id, revision) in [("a", "a"), ("b", "b"), ("c", "a")] {
            report.offer(id, &[], &copies(revision));
        }
        assert!(lobby.join_spectators("a"));
        report.state(&lobby.data());
        assert_eq!(report.seated, ["b", "c"]);
        assert_eq!(report.rows.len(), 2);
        for row in report.rows.iter() {
            assert_eq!(row.differs, ["b"]);
        }
        let previous = report.rows.clone();
        agreement.generation += 1;
        report.agreement(&agreement);
        assert!(Arc::ptr_eq(&previous, &report.rows));

        // The last modded member leaves. Reusing the selection later needs no new proposal.
        for id in ["b", "c"] {
            report.offer(id, &[], &LobbyMods::default());
        }
        assert_eq!(report.rows.len(), 2);
        let mut vanilla = lobby.data();
        vanilla.spectators.clear();
        report.state(&vanilla);
        assert!(report.rows.is_empty());
        report.offer("b", &[], &copies("b"));
        report.offer("c", &[], &copies("a"));
        assert_eq!(report.rows.as_ref(), previous.as_ref());

        // With the proposal cleared, the first seated player becomes the reference again.
        agreement.proposal = Proposal::default();
        agreement.selected_rules = None;
        report.agreement(&agreement);
        for row in report.rows.iter() {
            assert_eq!(row.differs, ["c"]);
        }
    }

    #[test]
    fn spectators_contribute_to_the_list_and_only_seated_humans_decide_what_is_shared() {
        let mut report = Report::default();
        let mut lobby = LobbyRules::new();
        assert!(lobby.add_player("a", "Ann", ""));
        assert!(lobby.add_spectator("b", "Bob", ""));
        lobby.add_bot(1, "jake", "", 0);
        let mut data = lobby.data();
        report.state(&data);
        assert_eq!(report.seated, ["a"]);
        let mods = LobbyMods {
            stages: vec![ModRow::new("map_stage_demo", "Demo", &"a".repeat(64))],
            more: true,
            ..Default::default()
        };
        report.offer("b", &[], &mods);
        assert!(report.more && report.rows.len() == 1);
        assert_eq!(report.rows[0].lacks, ["a"]);
        let previous = report.rows.clone();
        report.state(&data);
        assert!(Arc::ptr_eq(&report.rows, &previous));
        data.teams[0].append(&mut data.spectators);
        report.state(&data);
        assert_eq!(report.seated, ["a", "b"]);
        assert!(report.more);
        report.offer("b", &[], &LobbyMods::default());
        assert!(!report.more && report.rows.is_empty());
        report.offer("b", &[], &mods);
        data.teams[0].retain(|p| p.account_id != "b");
        report.state(&data);
        report.offer("b", &[], &mods);
        assert!(!report.more && report.rows.is_empty());
    }
}
