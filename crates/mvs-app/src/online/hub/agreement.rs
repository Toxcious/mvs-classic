//! A lobby's proposed rotation and the stage and rules pinned for a single draw.

use std::collections::BTreeMap;

use mvs_protocol::agreement::{Agreement, Check, MatchContent, Reply, RuleRef, StageRef, package_map};
use mvs_protocol::lobby_rules::{BUILD_MAX_PLAYERS, LobbyData, MAX_LOBBY_PLAYERS, MAX_TEAMS, MatchShape};
use mvs_protocol::messages::{ClientMessage, PmEndWhy, ServerMessage};
use mvs_protocol::online::{MatchStartMsg, PmBegin, PmKind};
use mvs_protocol::setup::{FREE_FOR_ALL, MatchSetupWire, ONE_VS_ONE, TWO_VS_TWO};
use mvs_stage::package;
use mvs_ui::menu::custom_text;
use mvs_ui::menu::online::OnlineNotice;

use super::OnlineHub;

#[derive(Default)]
pub(super) struct Rotation {
    pub(super) playable: BTreeMap<String, Vec<MatchShape>>,
    generation: Option<u64>,
    proposal: Option<Agreement>,
    /// Once the pre-match starts, lobby edits cannot change the approved rows for this draw.
    draw: Option<Draw>,
}

struct Draw {
    id: String,
    agreement: Agreement,
    slot: u32,
    watcher: Option<u32>,
    bots: Vec<bool>,
    revealed: Option<MatchContent>,
}

/// A package must always have a checked draw. It cannot pass as a plain map.
fn plain_map(map: &str, content: Option<&MatchContent>) -> bool {
    let key = map.strip_prefix(mvs_stage::CUSTOM_PREFIX).unwrap_or(map);
    !package_map(map) && !key.starts_with("stage_") && key != "moonbridge" && content.is_none()
}

fn mode(rules: &[RuleRef]) -> bool {
    !rules.is_empty() && crate::rules::catalog().entries.iter().any(|e| e.mode && rules.iter().any(|r| r.id == e.id))
}

impl Rotation {
    pub(super) fn clear(&mut self) {
        self.generation = None;
        self.proposal = None;
        self.draw = None;
    }

    fn stage(&self, row: &StageRef, shape: MatchShape) -> Check {
        if !row.valid() {
            return Check::Invalid;
        }
        if let Some(revision) = &row.revision {
            let Some(p) = package::find(&row.map) else {
                return if package::disabled(&row.map) {
                    Check::Disabled
                } else if package::invalid(&row.map) {
                    Check::Invalid
                } else {
                    Check::Missing
                };
            };
            if &p.digest != revision {
                return Check::Different(p.digest.clone());
            }
            if !mvs_ui::menu::weather::takes(&p.layout.base, row.weather) {
                return Check::Unsupported;
            }
        }
        match self.playable.get(&row.map) {
            Some(shapes) if shapes.contains(&shape) => Check::Available,
            Some(_) => Check::Unsupported,
            None => Check::Invalid,
        }
    }

    fn check(&self, a: &Agreement, lobby: &LobbyData) -> Reply {
        let rows = &a.proposal.rules;
        let scoring = mode(rows);
        let mut rules: Vec<_> = rows.iter().map(|r| crate::rules::catalog().check(r)).collect();
        if !rows.is_empty() && rules.iter().all(|c| *c == Check::Available) {
            if crate::rules::catalog().resolve(rows).is_err() {
                rules.fill(Check::Invalid);
            } else if scoring
                && (a.shape.team_style == FREE_FOR_ALL
                    || lobby.options.teams != 2
                    || lobby.options.stocks
                    || lobby.match_duration == 0)
            {
                for (i, row) in rows.iter().enumerate() {
                    if mode(std::slice::from_ref(row)) {
                        rules[i] = Check::Unsupported;
                    }
                }
            }
        }
        let test_zones = !rows.is_empty() && rules.iter().all(|c| *c == Check::Available);
        let stages = a
            .proposal
            .stages
            .iter()
            .map(|s| {
                let c = self.stage(s, a.shape);
                if c == Check::Available && test_zones && !crate::rules::catalog().supports(rows, &s.map) {
                    Check::Unsupported
                } else {
                    c
                }
            })
            .collect();
        Reply { generation: a.generation, stages, rules, mode: test_zones && scoring }
    }

    fn begin(&mut self, b: &PmBegin) -> bool {
        self.draw = None;
        if b.kind == PmKind::Queue || b.mode.is_some() {
            return false;
        }
        let Some(a) = &self.proposal else {
            return plain_map(&b.map, b.content.as_ref());
        };
        if a.shape.team_style != b.team_style
            || a.shape.big != (b.players.len() > BUILD_MAX_PLAYERS)
            || !b.players.iter().map(|p| &p.id).eq(&a.players)
            || !b.players.iter().map(|p| p.team).eq(a.teams.iter().copied())
        {
            return false;
        }
        self.draw = Some(Draw {
            id: b.id.clone(),
            agreement: a.clone(),
            slot: b.me,
            watcher: b.watcher,
            bots: b.players.iter().map(|p| p.bot).collect(),
            revealed: None,
        });
        if b.watcher.is_some() {
            self.reveal(&b.map, b.content.as_ref())
        } else {
            b.map.is_empty() && b.content.is_none()
        }
    }

    fn reveal(&mut self, map: &str, content: Option<&MatchContent>) -> bool {
        let Some(d) = &self.draw else {
            return self.proposal.is_none() && plain_map(map, content);
        };
        let Some(c) = content else { return false };
        let a = &d.agreement;
        if !c.valid()
            || c.stage.map != map
            || !a.proposal.stages.contains(&c.stage)
            || c.rules != a.proposal.rules
            || self.stage(&c.stage, a.shape) != Check::Available
            || (!c.rules.is_empty()
                && (!crate::rules::catalog().supports(&c.rules, map)
                    || crate::rules::catalog().resolve(&c.rules).is_err()))
        {
            return false;
        }
        if let Some(previous) = &d.revealed {
            return c == previous;
        }
        if let Some(d) = &mut self.draw {
            d.revealed = Some(c.clone());
        }
        true
    }

    fn start(&self, s: &MatchStartMsg<MatchSetupWire>) -> bool {
        let Some(d) = &self.draw else {
            return self.proposal.is_none() && plain_map(&s.map, s.content.as_ref());
        };
        let Some(c) = &s.content else { return false };
        let setup = &s.setup;
        let teams = setup.team_count();
        s.match_id.as_ref() == Some(&d.id)
            && s.slot == d.slot
            && s.watcher == d.watcher
            && s.watcher.is_none_or(|i| (i as usize) < setup.spectators.len())
            && (s.local != Some(true) || (s.watcher.is_none() && d.bots.iter().filter(|&&b| !b).count() == 1))
            && s.map_pick.is_none()
            && d.revealed.as_ref() == Some(c)
            && c.stage.map == s.map
            && c.stage.weather == s.weather.unwrap_or_default()
            && self.stage(&c.stage, d.agreement.shape) == Check::Available
            && setup.team_style == d.agreement.shape.team_style
            && setup.teams.is_none_or(|n| (2..=MAX_TEAMS).contains(&(n as usize)))
            && d.agreement.teams.iter().all(|&team| team < teams)
            && setup.players.iter().map(|p| p.bot).eq(d.bots.iter().copied())
            && setup
                .players
                .iter()
                .enumerate()
                .map(|(i, p)| p.team.unwrap_or_else(|| u32::try_from(i).unwrap_or_default() % teams))
                .eq(d.agreement.teams.iter().copied())
            && (!mode(&c.rules)
                || (teams == 2
                    && setup.team_style != FREE_FOR_ALL
                    && setup.rules.as_ref().is_some_and(|r| r.stocks != Some(true) && r.duration > 0)))
    }
}

impl OnlineHub {
    /// Bind the menu's exact split rules once. Checking must continue when the lobby screen is absent.
    pub(in crate::online) fn bind_rotation<'a>(
        &mut self,
        bundle: &mvs_ui::Bundle,
        maps: impl Iterator<Item = &'a String>,
    ) {
        use mvs_ui::menu::widgets::custom_game::map_plays;
        self.rotation.playable = maps
            .map(|map| {
                let mut shapes = Vec::new();
                for team_style in [ONE_VS_ONE, TWO_VS_TWO, FREE_FOR_ALL] {
                    for big in [false, true] {
                        let shape = MatchShape { team_style, big };
                        if map_plays(bundle, map, shape) {
                            shapes.push(shape);
                        }
                    }
                }
                (map.clone(), shapes)
            })
            .collect();
    }

    pub(super) fn content_allowed(&mut self, m: &ServerMessage, now: f64) -> bool {
        let allowed = match m {
            ServerMessage::LobbyAgreement(a) => {
                let Some(lobby) = &self.lobby else { return false };
                if self.queue_session
                    || !a.proposal.valid()
                    || a.players.len() > MAX_LOBBY_PLAYERS
                    || a.players.len() != a.teams.len()
                    || self.rotation.generation.is_some_and(|g| g > a.generation)
                {
                    return false;
                }
                self.rotation.generation = Some(a.generation);
                if a.proposal.stages.is_empty() && a.proposal.rules.is_empty() {
                    self.rotation.proposal = None;
                } else {
                    let reply = self.rotation.check(a, lobby);
                    self.rotation.proposal = Some(a.clone());
                    self.send(&ClientMessage::LobbyCheck(reply));
                }
                true
            }
            ServerMessage::QueueFound(_)
            | ServerMessage::PmBegin(_)
            | ServerMessage::PmAll(_)
            | ServerMessage::MatchStart(_)
                if self.queue_session =>
            {
                self.queue_content_allowed(m)
            }
            ServerMessage::PmBegin(b) => {
                let expected = self.lobby.as_ref().is_some_and(|l| l.proposal);
                (!expected || self.rotation.proposal.is_some()) && self.rotation.begin(b)
            }
            ServerMessage::PmAll(a) => self.rotation.reveal(&a.map, a.content.as_ref()),
            ServerMessage::MatchStart(s) => self.rotation.start(s),
            ServerMessage::QueueFound(_) => false,
            ServerMessage::PmEnd { .. } => {
                self.rotation.draw = None;
                true
            }
            _ => true,
        };
        if !allowed {
            self.send(&if matches!(m, ServerMessage::MatchStart(_)) {
                ClientMessage::MatchLeave
            } else {
                ClientMessage::PmLeave
            });
            self.message(ServerMessage::PmEnd { why: PmEndWhy::Error, name: String::new() }, now);
            if let Some(q) = &mut self.queue {
                let mut out = Vec::new();
                q.connection_lost(now, &mut out);
                self.q_out(out);
            }
            self.notice(OnlineNotice::Host(custom_text::MATCH_CONTENT_CHANGED.to_owned()));
        }
        allowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_protocol::agreement::Proposal;
    use mvs_protocol::lobby_rules::LobbyRules;
    use mvs_protocol::online::QueuePlayer;
    use mvs_protocol::setup::MatchPlayerWire;

    fn stage(map: &str) -> StageRef {
        StageRef { map: map.into(), name: String::new(), revision: None, weather: Default::default() }
    }

    #[test]
    fn a_plain_map_never_takes_a_package_even_without_a_mode() {
        let package = StageRef { revision: Some("a".repeat(64)), ..stage("map_stage_landing") };
        let content = MatchContent { stage: package, rules: vec![] };
        assert!(!plain_map("map_stage_landing", None));
        assert!(!plain_map("Custom_stage_landing", None));
        assert!(!plain_map("map_custom_moonbridge", None));
        assert!(!plain_map("", Some(&content)));
        assert!(plain_map("", None));
    }

    #[test]
    fn a_watcher_checks_only_the_draw_and_a_changed_draw_never_loads() {
        let package = package::included();
        let stage = StageRef { revision: Some(package.digest.clone()), ..stage(&package.map) };
        let mut missing = stage.clone();
        missing.map = "map_stage_missing".into();
        let shape = MatchShape { team_style: ONE_VS_ONE, big: false };
        let a = Agreement {
            generation: 1,
            proposal: Proposal { stages: vec![stage.clone(), missing], rules: vec![] },
            players: vec!["a".into(), "b".into()],
            teams: vec![0, 1],
            shape,
        };
        let mut rotation = Rotation::default();
        rotation.playable.insert(package.map.clone(), vec![shape]);
        let reply = rotation.check(&a, &LobbyRules::new().data());
        assert_eq!(reply.stages, [Check::Available, Check::Missing]);
        let edited = StageRef { revision: Some("f".repeat(64)), ..stage.clone() };
        assert_eq!(rotation.stage(&edited, shape), Check::Different(package.digest.clone()));
        assert_eq!(rotation.stage(&stage, MatchShape { big: true, ..shape }), Check::Unsupported);
        let content = MatchContent { stage, rules: vec![] };
        let mut b = PmBegin {
            id: "m".into(),
            kind: PmKind::Lobby,
            mode: None,
            team_style: ONE_VS_ONE,
            map: package.map.clone(),
            content: Some(content.clone()),
            players: a
                .players
                .iter()
                .zip(&a.teams)
                .map(|(id, team)| QueuePlayer { id: id.clone(), team: *team, ..Default::default() })
                .collect(),
            me: 8,
            rematch: None,
            watcher: Some(0),
            fighters: vec![],
        };
        rotation.proposal = Some(a);
        assert!(rotation.begin(&b));
        let mut s = MatchStartMsg {
            seed: 1,
            match_id: Some(b.id.clone()),
            slot: b.me,
            usernames: vec![],
            map: b.map.clone(),
            setup: MatchSetupWire {
                team_style: b.team_style,
                players: vec![MatchPlayerWire::default(); 2],
                spectators: vec![Default::default()],
                ..Default::default()
            },
            map_pick: None,
            local: None,
            perks: None,
            weather: None,
            watcher: b.watcher,
            highlights: None,
            vote: false,
            content: Some(content.clone()),
        };
        assert!(rotation.start(&s), "late join, no pm.all");
        s.weather = mvs_protocol::weather::Weather::of_name("night+snow");
        assert!(!rotation.start(&s), "a late watcher must receive the agreed weather");
        s.weather = None;
        s.content = None;
        assert!(!rotation.start(&s));
        b.watcher = None;
        b.me = 0;
        b.map.clear();
        b.content = None;
        s.watcher = None;
        s.slot = 0;
        s.content = Some(content);
        b.kind = PmKind::Queue;
        assert!(!rotation.begin(&b), "a disguised queue cannot clear a lobby's agreement");
        b.kind = PmKind::Lobby;
        assert!(rotation.begin(&b));
        assert!(!rotation.start(&s), "a player must see the reveal");
        assert!(rotation.reveal(&s.map, s.content.as_ref()));
        assert!(rotation.start(&s));
        s.local = Some(true);
        assert!(!rotation.start(&s), "the local shortcut cannot discard another human");
        s.local = None;
        s.setup.players[0].team = Some(1);
        assert!(!rotation.start(&s));
        s.setup.players[0].team = Some(2);
        rotation.draw.as_mut().unwrap().agreement.teams[0] = 2;
        assert!(!rotation.start(&s), "an agreed player cannot belong to a nonexistent team");
        rotation.draw.as_mut().unwrap().agreement.teams[0] = 0;
        s.setup.players[0].team = None;
        s.content.as_mut().unwrap().stage = edited;
        assert!(!rotation.start(&s));
        assert!(!rotation.reveal(&s.map, s.content.as_ref()));
        rotation.clear();
        assert!(!rotation.start(&s));
    }
}
