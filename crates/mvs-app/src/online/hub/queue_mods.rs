//! A search offers local packages. Only the exact intersection in queue.found can enter this set.
//! The queue never loads a lobby rule, and another search starts with the original stock map pools.

use std::collections::BTreeMap;

use mvs_protocol::agreement::{MAX_STAGES, MatchContent, StageRef, external_map};
use mvs_protocol::fighters::{FighterRow, MAX_FIGHTERS, same_gameplay};
use mvs_protocol::lobby_rules::MatchShape;
use mvs_protocol::messages::{PmAll, ServerMessage};
use mvs_protocol::online::{
    MatchStartMsg, PmBegin, PmKind, PmPick, QueueBackup, QueueFoundMsg, QueueMode, QueuePlayer,
};
use mvs_protocol::queue_rules::{QUEUE_MODES, QueueStage, queue_size, queue_team, queue_team_style, valid_pool};
use mvs_protocol::roster::{CHARACTERS, DEFAULT_CHARACTER};
use mvs_protocol::setup::MatchSetupWire;
use mvs_stage::package;

use super::{OnlineHub, Tables};

#[derive(Default)]
pub(super) struct QueueMods {
    modes: Vec<QueueMode>,
    primary: PmPick,
    backup: Option<PmPick>,
    offered: Vec<QueueStage>,
    draw: Option<Draw>,
}

enum Phase {
    Repick,
    Selecting,
    Ready(Vec<PmPick>),
    Playing,
}

struct Draw {
    id: String,
    mode: QueueMode,
    pick: u32,
    game: u32,
    slot: u32,
    seats: Vec<(String, bool)>,
    phase: Phase,
    locked: Option<PmPick>,
}

fn playable(fighters: &[FighterRow], character: &str, bot: bool) -> bool {
    CHARACTERS.contains(&character) || (!bot && fighters.iter().any(|r| r.id == character))
}

impl QueueMods {
    /// Only a primary missing from the shared roster can give way to the exact backup on this join.
    fn mine_matches(&self, shared: &[FighterRow], mine: &QueuePlayer, repick: bool) -> bool {
        let expected = if playable(shared, &self.primary.character, false) {
            &self.primary
        } else if mine.character.is_empty() {
            // An unresolved pick can only reopen explicit selection.
            return repick && mine.skin.is_empty();
        } else {
            let Some(backup) = &self.backup else { return false };
            if !CHARACTERS.contains(&backup.character.as_str()) {
                return false;
            }
            backup
        };
        mine.character == expected.character && mine.skin == expected.skin
    }
}

fn shared_fighters(local: &[FighterRow], shared: &[FighterRow]) -> Option<Vec<FighterRow>> {
    if shared.len() > MAX_FIGHTERS || !shared.windows(2).all(|p| p[0].id < p[1].id) {
        return None;
    }
    // Keep local names and links, as these need not match another player's.
    shared.iter().map(|r| local.iter().find(|p| p.id == r.id && p.play == r.play).cloned()).collect()
}

fn eligible(offered: &[QueueStage], mode: QueueMode, stages: &[StageRef]) -> bool {
    valid_pool(stages)
        && stages.iter().all(|row| {
            offered
                .iter()
                .any(|s| s.map == row.map && Some(&s.revision) == row.revision.as_ref() && s.modes.contains(&mode))
        })
}

/// Advertise only mounted stages fitting a selected mode. Limit the ticket, independently of
/// library size, by taking the first eligible external map IDs in canonical order.
fn offer(
    playable: &BTreeMap<String, Vec<MatchShape>>,
    requested: &[QueueMode],
    revision: impl Fn(&str) -> Option<String>,
) -> Vec<QueueStage> {
    playable
        .iter()
        .filter_map(|(map, shapes)| {
            if !external_map(map) {
                return None;
            }
            let modes: Vec<_> = QUEUE_MODES
                .into_iter()
                .filter(|m| {
                    requested.contains(m)
                        && shapes.contains(&MatchShape { team_style: queue_team_style(*m), big: false })
                })
                .collect();
            if modes.is_empty() {
                return None;
            }
            Some(QueueStage { map: map.clone(), revision: revision(map)?, modes })
        })
        .take(MAX_STAGES)
        .collect()
}

impl Draw {
    fn seats_match(&self, players: &[QueuePlayer]) -> bool {
        players.len() == self.seats.len()
            && players.iter().enumerate().all(|(i, p)| {
                p.id == self.seats[i].0 && p.bot == self.seats[i].1 && p.team as usize == queue_team(self.mode, i)
            })
    }

    fn begin(&mut self, b: &PmBegin, fighters: &[FighterRow]) -> bool {
        if b.kind != PmKind::Queue
            || b.mode != Some(self.mode)
            || b.me != self.slot
            || b.team_style != queue_team_style(self.mode)
            || b.watcher.is_some()
            || !b.map.is_empty()
            || b.content.is_some()
            || !same_gameplay(fighters, &b.fighters)
            || !self.seats_match(&b.players)
            || b.players.iter().any(|p| !p.character.is_empty() && !playable(fighters, &p.character, p.bot))
        {
            return false;
        }
        match (&self.phase, &b.rematch) {
            (Phase::Repick, None) if b.id == self.id => {}
            (Phase::Playing, Some(next)) if next.game == self.game + 1 => {
                self.id.clone_from(&b.id);
                self.game = next.game;
            }
            _ => return false,
        }
        self.locked = None;
        self.phase = Phase::Selecting;
        true
    }

    fn matches_map(&self, tables: &Tables, map: &str, pick: Option<u32>, content: Option<&MatchContent>) -> bool {
        if pick != Some(self.pick) {
            return false;
        }
        let expected = tables.queue_map(self.mode, self.pick, self.game);
        match tables.shared.iter().find(|s| s.map == expected) {
            Some(row) => map == expected && content.is_some_and(|c| c.rules.is_empty() && c.stage == *row),
            None => map.is_empty() && content.is_none(),
        }
    }

    fn reveal(&mut self, a: &PmAll, tables: &Tables, fighters: &[FighterRow]) -> bool {
        if !matches!(self.phase, Phase::Selecting)
            || !self.matches_map(tables, &a.map, a.map_pick, a.content.as_ref())
            || a.picks.len() != self.seats.len()
        {
            return false;
        }
        let mut picks = Vec::new();
        for (i, pick) in a.picks.iter().enumerate() {
            let Some(p) = pick else { return false };
            if !playable(fighters, &p.character, self.seats[i].1) {
                return false;
            }
            picks.push(p.clone());
        }
        // A repick on game one requires explicit confirmation, even when the previous fighter was shared.
        if self.game == 1 && self.locked.as_ref() != picks.get(self.slot as usize) {
            return false;
        }
        self.phase = Phase::Ready(picks);
        true
    }

    fn start(&mut self, s: &MatchStartMsg<MatchSetupWire>, tables: &Tables) -> bool {
        let Phase::Ready(picks) = &self.phase else { return false };
        if !self.matches_map(tables, &s.map, s.map_pick, s.content.as_ref())
            || s.match_id.as_ref() != Some(&self.id)
            || s.slot != self.slot
            || s.watcher.is_some()
            || !s.weather.unwrap_or_default().is_default()
            || s.setup.team_style != queue_team_style(self.mode)
            || s.setup.teams.is_some()
            || s.setup.players.len() != picks.len()
            || (s.local == Some(true) && self.seats.iter().filter(|(_, bot)| !bot).count() != 1)
            || s.setup.players.iter().enumerate().any(|(i, p)| {
                p.bot != self.seats[i].1
                    || p.character.as_ref() != Some(&picks[i].character)
                    || p.skin.as_deref().unwrap_or_default() != picks[i].skin
                    || p.team.is_some_and(|t| t as usize != queue_team(self.mode, i))
            })
        {
            return false;
        }
        self.phase = Phase::Playing;
        true
    }
}

impl OnlineHub {
    pub(super) fn prepare_queue_mods(
        &mut self,
        modes: &[QueueMode],
        character: &str,
        skin: &str,
        backup: Option<&QueueBackup>,
        stages: &mut Vec<QueueStage>,
        stock: &mut [u16; 4],
    ) {
        self.tables.shared.clear();
        *stages = offer(&self.rotation.playable, modes, |map| package::find(map).map(|p| p.digest.clone()));
        *stock = if stages.is_empty() {
            [0; 4]
        } else {
            QUEUE_MODES.map(|m| self.tables.maps.get(&m).and_then(|v| u16::try_from(v.len()).ok()).unwrap_or_default())
        };
        self.queue_mods = QueueMods {
            modes: modes.to_vec(),
            primary: PmPick {
                character: if character.is_empty() { DEFAULT_CHARACTER } else { character }.to_owned(),
                skin: skin.to_owned(),
            },
            backup: backup.map(|p| PmPick { character: p.character.clone(), skin: p.skin.clone() }),
            offered: stages.clone(),
            draw: None,
        };
    }

    fn pin_found(&mut self, f: &QueueFoundMsg) -> bool {
        let q = &mut self.queue_mods;
        let Some(mine) = f.players.get(f.me as usize) else { return false };
        let Some(rows) = shared_fighters(self.admission.pins(), &f.fighters) else { return false };
        if q.draw.is_some()
            || !q.modes.contains(&f.mode)
            || f.players.len() != queue_size(f.mode)
            || mine.bot
            || !eligible(&q.offered, f.mode, &f.stages)
            || !playable(self.admission.pins(), &q.primary.character, false)
            || !q.mine_matches(&rows, mine, f.repick)
            || f.repick != f.players.iter().any(|p| p.character.is_empty())
            || f.players.iter().enumerate().any(|(i, p)| {
                p.team as usize != queue_team(f.mode, i)
                    || !(playable(&rows, &p.character, p.bot) || (f.repick && !p.bot && p.character.is_empty()))
            })
        {
            return false;
        }
        self.admission.sent = Some(rows);
        self.tables.shared.clone_from(&f.stages);
        q.draw = Some(Draw {
            id: f.match_id.clone(),
            mode: f.mode,
            pick: f.map_pick,
            game: 1,
            slot: f.me,
            seats: f.players.iter().map(|p| (p.id.clone(), p.bot)).collect(),
            phase: if f.repick {
                Phase::Repick
            } else {
                Phase::Ready(
                    f.players.iter().map(|p| PmPick { character: p.character.clone(), skin: p.skin.clone() }).collect(),
                )
            },
            locked: None,
        });
        true
    }

    pub(super) fn queue_lock(&mut self, character: &str, skin: &str) {
        if let Some(draw) = &mut self.queue_mods.draw {
            draw.locked = Some(PmPick { character: character.to_owned(), skin: skin.to_owned() });
        }
    }

    pub(super) fn queue_content_allowed(&mut self, message: &ServerMessage) -> bool {
        if let ServerMessage::QueueFound(f) = message {
            return self.pin_found(f);
        }
        let Some(d) = &mut self.queue_mods.draw else { return false };
        match message {
            ServerMessage::PmBegin(b) => d.begin(b, self.admission.pins()),
            ServerMessage::PmAll(a) => d.reveal(a, &self.tables, self.admission.pins()),
            ServerMessage::MatchStart(s) => d.start(s, &self.tables),
            _ => false,
        }
    }

    pub(in crate::online) fn queue_stage_pinned(&self, mode: QueueMode, content: &MatchContent) -> bool {
        self.queue_session
            && self.queue_mods.draw.as_ref().is_some_and(|d| {
                d.mode == mode
                    && matches!(d.phase, Phase::Playing)
                    && d.matches_map(&self.tables, &content.stage.map, Some(d.pick), Some(content))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_protocol::agreement::RuleRef;
    use mvs_protocol::online::PmRematch;
    use mvs_protocol::queue_rules::{queue_setup, valid_stages};
    use mvs_ui::menu::online::{NetPick, OnlineEvent, PreMatchCmd, PreMatchEvent};

    fn fighter(id: &str) -> FighterRow {
        FighterRow { id: id.into(), name: "Local".into(), play: "a".repeat(64), page: String::new(), version: 1 }
    }

    fn search(mode: QueueMode, character: &str) -> (OnlineHub, QueueFoundMsg) {
        search_with_backup(mode, NetPick { character: character.into(), skin: String::new() }, None)
    }

    fn search_with_backup(mode: QueueMode, primary: NetPick, backup: Option<NetPick>) -> (OnlineHub, QueueFoundMsg) {
        let (mut h, _) = super::super::tests::hub();
        h.queue_session = true;
        h.queue = Some(super::super::QueueSession::new(vec![mode], None, "demo".into()));
        h.tables.maps.insert(mode, vec!["map_stock".into()]);
        h.pre_match_cmd(PreMatchCmd::ScreenUp, &|_| None, 0.);
        if let Some(backup) = backup {
            h.pre_match_cmd(PreMatchCmd::QueueLocked { primary: primary.clone(), backup }, &|_| None, 0.);
        } else if mvs_protocol::fighters::is_fighter_key(&primary.character) {
            // Simulate a legacy join whose custom primary has no backup.
            h.queue.as_mut().unwrap().mine = Some(primary.clone());
        } else {
            h.pre_match_cmd(PreMatchCmd::LocalLocked(primary.clone()), &|_| None, 0.);
        }
        h.pre_match_cmd(PreMatchCmd::StartMatchmaking, &|_| None, 0.);
        h.admission.sent = Some(vec![fighter("mod.me.one"), fighter("mod.me.two")]);
        let players = (0..queue_size(mode))
            .map(|i| QueuePlayer {
                id: format!("p{i}"),
                team: u32::try_from(queue_team(mode, i)).unwrap(),
                character: if i == 0 { primary.character.clone() } else { "jake".into() },
                skin: if i == 0 { primary.skin.clone() } else { String::new() },
                ..Default::default()
            })
            .collect();
        (
            h,
            QueueFoundMsg {
                match_id: "one".into(),
                mode,
                players,
                map_pick: 1,
                me: 0,
                draw: None,
                stages: Vec::new(),
                fighters: Vec::new(),
                repick: false,
            },
        )
    }

    fn start(f: &QueueFoundMsg) -> MatchStartMsg<MatchSetupWire> {
        let mut setup = queue_setup(f.mode, &f.players, 420);
        for (slot, player) in setup.players.iter_mut().zip(&f.players) {
            slot.skin = (!player.skin.is_empty()).then(|| player.skin.clone());
        }
        MatchStartMsg {
            match_id: Some(f.match_id.clone()),
            setup,
            map_pick: Some(f.map_pick),
            map: String::new(),
            content: None,
            slot: f.me,
            seed: 1,
            usernames: Vec::new(),
            local: None,
            perks: None,
            weather: None,
            watcher: None,
            highlights: None,
            vote: false,
        }
    }

    fn begin(f: &QueueFoundMsg) -> PmBegin {
        PmBegin {
            id: f.match_id.clone(),
            kind: PmKind::Queue,
            mode: Some(f.mode),
            team_style: queue_team_style(f.mode),
            map: String::new(),
            players: f
                .players
                .iter()
                .cloned()
                .map(|mut p| {
                    p.character.clear();
                    p.skin.clear();
                    p
                })
                .collect(),
            me: f.me,
            watcher: None,
            rematch: None,
            content: None,
            fighters: f.fighters.clone(),
        }
    }

    fn reveal(f: &QueueFoundMsg) -> PmAll {
        PmAll {
            picks: f
                .players
                .iter()
                .map(|p| Some(PmPick { character: p.character.clone(), skin: p.skin.clone() }))
                .collect(),
            map: String::new(),
            map_pick: Some(f.map_pick),
            content: None,
            cosmetics: Vec::new(),
        }
    }

    #[test]
    fn offers_are_bounded_by_eligible_map_ids_and_requested_modes() {
        let teams = vec![MatchShape { team_style: queue_team_style(QueueMode::TwoVTwo), big: false }];
        let mut maps = BTreeMap::new();
        maps.insert("map_a".into(), teams.clone());
        maps.insert("map_custom_moonbridge".into(), teams.clone());
        maps.insert("map_stage_0".into(), vec![]);
        for i in (0..300).rev() {
            maps.insert(format!("map_stage_x{i:03}"), teams.clone());
        }
        let stages = offer(&maps, &QUEUE_MODES, |m| (m != "map_stage_x000").then(|| "b".repeat(64)));
        assert!(valid_stages(&stages));
        assert_eq!(stages.len(), MAX_STAGES);
        assert_eq!(stages[0].map, "map_stage_x001");
        assert_eq!(stages[MAX_STAGES - 1].map, "map_stage_x064");
        assert!(stages.iter().all(|s| s.modes == [QueueMode::TwoVTwo, QueueMode::Chaos]));
        assert!(offer(&maps, &[QueueMode::OneVOne], |_| Some("b".repeat(64))).is_empty());
    }

    #[test]
    fn every_mode_keeps_the_stock_draw_if_no_packages_are_shared() {
        for mode in QUEUE_MODES {
            let (mut h, f) = search(mode, "shaggy");
            let s = start(&f);
            h.message(ServerMessage::QueueFound(f), 0.);
            assert!(h.admission.pins().is_empty());
            h.message(ServerMessage::MatchStart(s), 1.);
            let m = h.started.unwrap();
            assert_eq!(m.start.map, "map_stock");
            assert!(m.start.content.is_none());
            assert_eq!(m.start.setup.wheel.is_some(), mode == QueueMode::Chaos);
        }
    }

    #[test]
    fn a_queue_accepts_only_the_shared_primary_or_the_exact_backup_even_from_the_lab() {
        let primary = NetPick { character: "mod.me.one".into(), skin: "red".into() };
        let backup = NetPick { character: "taz".into(), skin: "taz_S01".into() };
        for (mode, shared, lab) in [
            (QueueMode::OneVOne, false, false),
            (QueueMode::TwoVTwo, false, true),
            (QueueMode::Ffa, true, true),
            (QueueMode::Chaos, true, false),
        ] {
            let (mut h, mut f) = search_with_backup(mode, primary.clone(), Some(backup.clone()));
            let (expected, wrong) = if shared {
                f.fighters.push(fighter(&primary.character));
                (&primary, &backup)
            } else {
                (&backup, &primary)
            };
            let mine = &mut f.players[0];
            mine.character.clone_from(&wrong.character);
            mine.skin.clone_from(&wrong.skin);
            assert!(!h.pin_found(&f), "the other pick cannot be used");
            f.players[0].character.clone_from(&expected.character);
            assert!(!h.pin_found(&f), "wrong skin");
            f.players[0].skin.clone_from(&expected.skin);
            if lab {
                h.screen_done(Some("TrainingContainer"));
            }
            h.message(ServerMessage::QueueFound(f.clone()), 1.);
            if lab {
                h.lab_queue_mut().unwrap().back_to_pre_match = true;
                let super::super::LabReturn::PreMatch { resume, .. } = h.lab_return(2.) else { panic!() };
                assert_eq!(resume.pick.as_ref(), Some(&primary));
                h.pre_match_cmd(PreMatchCmd::ScreenUp, &|_| None, 2.);
            }
            let view = h.view();
            assert!(!view.events.contains(&OnlineEvent::PreMatch(PreMatchEvent::Repick)));
            let reg = view.pre_match.unwrap().registered.unwrap();
            let mine = &reg.players[reg.me];
            assert_eq!(mine.character.as_ref(), Some(&expected.character));
            assert_eq!(mine.skin, expected.skin);
            let mut changed = start(&f);
            changed.setup.players[0].skin = None;
            assert!(!h.queue_content_allowed(&ServerMessage::MatchStart(changed)));
            let mut changed = start(&f);
            changed.setup.players[0].character = Some("shaggy".into());
            assert!(!h.queue_content_allowed(&ServerMessage::MatchStart(changed)));
            h.message(ServerMessage::MatchStart(start(&f)), 3.);
            let s = h.started.unwrap();
            assert_eq!(s.start.setup.players[0].character.as_ref(), Some(&expected.character));
            assert_eq!(s.start.setup.players[0].skin.as_ref(), Some(&expected.skin));
        }
    }

    #[test]
    fn a_legacy_opponents_repick_can_keep_a_resolved_backup() {
        let primary = NetPick { character: "mod.me.one".into(), skin: String::new() };
        let backup = NetPick { character: "taz".into(), skin: "taz_S01".into() };
        let (mut h, mut f) = search_with_backup(QueueMode::TwoVTwo, primary, Some(backup.clone()));
        f.repick = true;
        f.players[0].character.clear();
        f.fighters.push(fighter("mod.me.one"));
        assert!(!h.pin_found(&f), "the primary was shared");
        f.fighters.clear();
        f.players[0].skin = backup.skin.clone();
        assert!(!h.pin_found(&f), "a blank legacy pick must also have a blank skin");
        f.players[0].character = backup.character;
        assert!(!h.pin_found(&f), "all picks resolved");
        f.players[1].character.clear();
        assert!(h.pin_found(&f));
        assert!(h.queue_content_allowed(&ServerMessage::PmBegin(begin(&f))));
    }

    #[test]
    fn a_set_pins_the_shared_rows_and_rechecks_the_draw_even_on_rematch() {
        let (mut h, mut f) = search(QueueMode::OneVOne, "mod.me.one");
        let stage = StageRef { map: "map_stage_one".into(), revision: Some("b".repeat(64)), ..Default::default() };
        let content = MatchContent { stage: stage.clone(), rules: Vec::new() };
        f.stages.push(stage.clone());
        f.fighters.push(FighterRow { name: "Remote".into(), ..fighter("mod.me.one") });
        assert!(!h.pin_found(&f), "unoffered map");
        h.queue_mods.offered.push(QueueStage { map: stage.map.clone(), revision: "b".repeat(64), modes: vec![f.mode] });
        f.stages[0].revision = Some("d".repeat(64));
        assert!(!h.pin_found(&f), "wrong revision");
        f.stages[0] = stage.clone();
        f.fighters[0].play = "f".repeat(64);
        assert!(!h.pin_found(&f), "wrong fighter gameplay");
        f.fighters[0].play = "a".repeat(64);
        h.message(ServerMessage::QueueFound(f.clone()), 0.);
        assert_eq!(h.admission.pins(), &[fighter("mod.me.one")]);
        let mut s = start(&f);
        assert!(!h.queue_content_allowed(&ServerMessage::MatchStart(s.clone())), "no plain fallback");
        s.map.clone_from(&stage.map);
        s.content = Some(MatchContent { rules: vec![RuleRef::default()], ..content.clone() });
        assert!(!h.queue_content_allowed(&ServerMessage::MatchStart(s.clone())), "no lobby rules");
        s.content = Some(content.clone());
        h.message(ServerMessage::MatchStart(s), 1.);
        assert!(h.queue_stage_pinned(f.mode, &content));
        assert_eq!(h.started.take().unwrap().start.content, Some(content.clone()));
        let mut b = begin(&f);
        b.id = "two".into();
        b.rematch = Some(PmRematch { game: 2, wins: vec![1, 0] });
        b.fighters.push(fighter("mod.me.two"));
        assert!(!h.queue_content_allowed(&ServerMessage::PmBegin(b.clone())), "a private fighter");
        b.fighters.pop();
        assert!(h.queue_content_allowed(&ServerMessage::PmBegin(b)));
        f.players[0].skin = "gold".into();
        let mut a = reveal(&f);
        a.map = stage.map;
        a.content = Some(content);
        assert!(!h.queue_content_allowed(&ServerMessage::PmAll(a)), "second draw must now be stock");
        assert!(h.queue_content_allowed(&ServerMessage::PmAll(reveal(&f))));
        let mut second = start(&f);
        second.match_id = Some("two".into());
        let mut wrong = second.clone();
        wrong.setup.players[0].skin = None;
        assert!(!h.queue_content_allowed(&ServerMessage::MatchStart(wrong)));
        assert!(h.queue_content_allowed(&ServerMessage::MatchStart(second)));
        h.no_lobby();
        assert!(h.tables.shared.is_empty());
    }

    #[test]
    fn a_repick_ending_during_the_transition_kicks_only_the_new_screen() {
        let (mut h, mut f) = search(QueueMode::OneVOne, "mod.me.two");
        f.players[0].character.clear();
        f.repick = true;
        h.message(ServerMessage::QueueFound(f.clone()), 0.);
        h.message(ServerMessage::PmBegin(begin(&f)), 1.);
        h.message(ServerMessage::PmEnd { why: mvs_protocol::messages::PmEndWhy::Error, name: String::new() }, 1.);
        let old = h.view().events;
        assert!(old.contains(&OnlineEvent::PreMatch(PreMatchEvent::Repick)));
        assert!(!old.iter().any(|e| matches!(e, OnlineEvent::PreMatch(PreMatchEvent::Kick(_)))));
        assert!(h.pending_pre_match().is_some());
        h.screen_done(Some("PreMatch"));
        h.pre_match_cmd(PreMatchCmd::ScreenUp, &|_| None, 2.);
        assert!(h.events.contains(&OnlineEvent::PreMatch(PreMatchEvent::Kick(super::super::KickNote::Error))));
        assert!(h.pending_pre_match().is_none() && h.started.is_none());
    }

    #[test]
    fn a_missing_pick_reopens_shared_selection_once_including_after_the_lab() {
        for lab in [false, true] {
            // An unavailable fighter on a ticket without a backup.
            let primary = NetPick { character: "mod.me.two".into(), skin: String::new() };
            let backup = lab.then(|| NetPick { character: "taz".into(), skin: String::new() });
            let (mut h, mut f) = search_with_backup(QueueMode::Chaos, primary, backup);
            f.players[0].character = "jake".into();
            assert!(!h.pin_found(&f), "the host cannot replace a missing pick");
            f.players[0].character.clear();
            assert!(!h.pin_found(&f), "a blank slot must reopen selection");
            f.repick = true;
            f.fighters = vec![fighter("mod.me.one")];
            if lab {
                h.screen_done(Some("TrainingContainer"));
            }
            h.message(ServerMessage::QueueFound(f.clone()), 0.);
            assert!(!h.queue_content_allowed(&ServerMessage::MatchStart(start(&f))));
            h.message(ServerMessage::PmBegin(begin(&f)), 1.);
            let repick = OnlineEvent::PreMatch(PreMatchEvent::Repick);
            if lab {
                assert!(!h.events.contains(&repick));
                h.lab_queue_mut().unwrap().back_to_pre_match = true;
                let _ = h.lab_return(2.);
                h.pre_match_cmd(PreMatchCmd::ScreenUp, &|_| None, 2.);
            }
            let view = h.view();
            assert!(view.pre_match.unwrap().registered.is_none());
            assert_eq!(view.events.iter().filter(|e| **e == repick).count(), 1);
            // Opening the new screen transfers this same connection to pm.begin.
            let b = h.pending_pre_match().unwrap();
            let setup = crate::online::pre_match::screen_setup(b, "me", false, None);
            assert!(setup.repick && setup.fighters == ["mod.me.one"]);
            h.screen_done(Some("PreMatch"));
            assert!(h.queue.is_none() && h.queue_session);
            h.pre_match_cmd(PreMatchCmd::ScreenUp, &|_| None, 3.);
            f.players[0].character = "shaggy".into();
            assert!(!h.queue_content_allowed(&ServerMessage::PmAll(reveal(&f))), "need an explicit choice");
            h.pre_match_cmd(
                PreMatchCmd::LocalLocked(NetPick { character: "shaggy".into(), skin: String::new() }),
                &|_| None,
                4.,
            );
            let mut changed = reveal(&f);
            changed.picks[0].as_mut().unwrap().skin = "other".into();
            assert!(!h.queue_content_allowed(&ServerMessage::PmAll(changed)));
            h.message(ServerMessage::PmAll(reveal(&f)), 5.);
            h.message(ServerMessage::MatchStart(start(&f)), 6.);
            let m = h.started.unwrap();
            assert_eq!(m.queue, Some(QueueMode::Chaos));
            assert!(m.start.setup.wheel.is_some());
            assert!(h.events.contains(&OnlineEvent::PreMatch(PreMatchEvent::PlayersReady {
                map: "map_stock".into(),
                picks: f.players.into_iter().map(|p| NetPick { character: p.character, skin: String::new() }).collect(),
            })));
        }
    }
}
