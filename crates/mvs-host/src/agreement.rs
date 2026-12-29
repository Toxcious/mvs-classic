//! A lobby's proposed stages and rules, checked by connection before any draw.
//! While a set runs, new watchers check the same frozen selection and seats.

use indexmap::{IndexMap, IndexSet};
use mvs_protocol::agreement::{Agreement, Check, MatchContent, Proposal, Reply};
use mvs_protocol::lobby_rules::LobbyData;
use mvs_protocol::messages::{HostWhy, PmEndWhy, ServerMessage};
use serde_json::{Map, Value};

use crate::core::{Core, Due, Lobby};
use crate::link::ConnKey;

#[derive(Default)]
pub(crate) struct Checks {
    pub proposal: Proposal,
    generation: u64,
    sent: Option<Agreement>,
    seats: Option<(LobbyData, Vec<ConnKey>)>,
    replies: IndexMap<ConnKey, Reply>,
    deferred: IndexSet<ConnKey>,
    pub pinned: bool,
}

impl Lobby {
    /// Compare all gameplay options, the leader, members and exact seats, even when two
    /// configurations would have the same MatchShape. A ready click never clears a check.
    fn seats(&self) -> (LobbyData, Vec<ConnKey>) {
        let mut data = self.rules.data();
        data.ready.clear();
        data.map_weathers.clear();
        data.name.clear();
        data.stop = None;
        for p in data.teams.iter_mut().flatten().chain(&mut data.spectators) {
            p.icon.clear();
            p.username.clear();
        }
        (data, self.members.values().copied().collect())
    }

    fn refresh_checks(&mut self) -> Option<Agreement> {
        if self.checks.sent.is_none() && self.checks.proposal == Proposal::default() {
            return None;
        }
        self.checks.replies.retain(|k, _| self.members.values().any(|m| m == k));
        if self.checks.pinned && (self.pm.is_some() || self.match_id.is_some() || self.set.is_some()) {
            return None;
        }
        let seats = self.seats();
        let c = &mut self.checks;
        let same = !c.pinned
            && c.seats.as_ref() == Some(&seats)
            && c.sent.as_ref().is_some_and(|a| {
                let old = &a.proposal;
                old.rules == c.proposal.rules
                    && old.stages.len() == c.proposal.stages.len()
                    && old
                        .stages
                        .iter()
                        .zip(&c.proposal.stages)
                        .all(|(x, y)| x.map == y.map && x.revision == y.revision)
            });
        if same {
            // Weather and display names are independent of compatibility.
            if c.sent.as_ref().is_some_and(|a| a.proposal == c.proposal) {
                return None;
            }
        } else {
            c.generation += 1;
            c.replies.clear();
        }
        c.pinned = false;
        let setup = self.rules.match_setup();
        let next = Agreement {
            generation: c.generation,
            proposal: c.proposal.clone(),
            players: setup.ids,
            teams: setup.setup.players.iter().map(|p| p.team).collect(),
            shape: self.rules.match_shape(),
        };
        let active = c.proposal != Proposal::default();
        c.seats = active.then_some(seats);
        c.sent = active.then(|| next.clone());
        Some(next)
    }

    pub(crate) fn agreed(&self) -> bool {
        let c = &self.checks;
        if c.sent.is_none() {
            return c.proposal == Proposal::default();
        }
        !c.pinned
            && c.seats.as_ref() == Some(&self.seats())
            && self.rules.players().into_iter().filter(|p| !p.is_bot).all(|p| {
                self.members
                    .get(&p.account_id)
                    .and_then(|k| c.replies.get(k))
                    .is_some_and(|r| r.stages.iter().chain(&r.rules).all(|s| *s == Check::Available))
            })
    }

    /// Only the humans playing the drawn map can confirm that a mode replaces ring-out scoring.
    pub(crate) fn scoring_mode(&self, map: &str, players: &[ConnKey]) -> bool {
        let c = &self.checks;
        c.pinned
            && !players.is_empty()
            && c.sent.as_ref().is_some_and(|a| !a.proposal.rules.is_empty())
            && players.iter().all(|k| self.can_watch(*k, map) && c.replies.get(k).is_some_and(|r| r.mode))
    }

    /// A spectator needs only the actual draw and all active rules.
    pub(crate) fn can_watch(&self, k: ConnKey, map: &str) -> bool {
        let Some(a) = &self.checks.sent else { return true };
        let Some(i) = a.proposal.stages.iter().position(|s| s.map == map) else { return false };
        self.checks.replies.get(&k).is_some_and(|r| {
            r.stages.get(i) == Some(&Check::Available) && r.rules.iter().all(|s| *s == Check::Available)
        })
    }
}

impl Core {
    /// Publish once to the whole room on change, or repeat the pinned check to a late joiner.
    pub(crate) fn publish_checks(&mut self, entering: Option<ConnKey>) {
        let Some(l) = self.lobby.as_mut() else { return };
        if let Some(next) = l.refresh_checks() {
            // Weather-only updates retain the old answers. A returning screen
            // still needs those replies even when it receives this newer proposal.
            if l.checks.replies.is_empty() {
                l.checks.deferred.clear();
            }
            let to: Vec<_> = l.members.values().copied().collect();
            let text = ServerMessage::LobbyAgreement(next).text();
            for k in to {
                self.send_text(k, &text);
            }
        } else if let Some(k) = entering
            && let Some(sent) = &l.checks.sent
        {
            // A new lobby screen needs the current answers too. Bound repeated large replies.
            if !self.clients.get_mut(&k).expect("a member").join.take(1.0, self.now) {
                if l.checks.deferred.insert(k) {
                    self.later(2000.0, Due::RepeatChecks(k), false);
                }
                return;
            }
            l.checks.deferred.shift_remove(&k);
            let mut messages = vec![ServerMessage::LobbyAgreement(sent.clone())];
            for (id, member) in &l.members {
                if let Some(reply) = l.checks.replies.get(member) {
                    messages.push(ServerMessage::LobbyChecked { id: id.clone(), reply: reply.clone() });
                }
            }
            for message in messages {
                self.send(k, &message);
            }
        }
    }

    pub(crate) fn draw_content(&self, map: &str) -> Option<MatchContent> {
        let a = self.lobby.as_ref()?.checks.sent.as_ref()?;
        let stage = a.proposal.stages.iter().find(|s| s.map == map)?.clone();
        Some(MatchContent { stage, rules: a.proposal.rules.clone() })
    }

    pub(crate) fn repeat_checks(&mut self, k: ConnKey) {
        if let Some(l) = self.lobby.as_mut()
            && l.checks.deferred.shift_remove(&k)
            && l.members.values().any(|&member| member == k)
        {
            self.publish_checks(Some(k));
        }
    }

    /// A spectator leader may still be on the lobby screen while the set is pinned.
    /// Answer a rejected edit so the screen can clear its pending selection.
    pub(crate) fn can_propose(&mut self, k: ConnKey) -> bool {
        if self.leader_of(k) {
            return true;
        }
        let c = self.c(k);
        if c.in_lobby && self.lobby.as_ref().is_some_and(|l| l.rules.leader_id == c.id) {
            self.send(k, &ServerMessage::LobbyStartFailed);
        }
        false
    }

    pub(crate) fn on_lobby_propose(&mut self, k: ConnKey, m: &Map<String, Value>) {
        if !self.can_propose(k) {
            return;
        }
        let now = self.now;
        let proposal = serde_json::from_value::<Proposal>(Value::Object(m.clone()));
        let Ok(proposal) = proposal else {
            return self.send(k, &ServerMessage::LobbyStartFailed);
        };
        if !proposal.valid() || !self.cm(k).change.take(1.0, now) {
            return self.send(k, &ServerMessage::LobbyStartFailed);
        }
        let l = self.lobby.as_mut().expect("leader of a lobby");
        let maps: Vec<_> = proposal.stages.iter().map(|s| s.map.clone()).collect();
        let weather: Vec<_> = proposal.stages.iter().map(|s| s.weather).collect();
        l.rules.set_maps_with(&maps, &weather);
        l.checks.proposal = proposal;
        self.lobby_state("enabledMaps", None, None);
    }

    pub(crate) fn on_lobby_check(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let Some(l) = self.lobby.as_ref() else { return };
        let Some(a) = &l.checks.sent else { return };
        let id = self.c(k).id.clone();
        let playing = l.checks.pinned
            && a.players.contains(&id)
            && l.checks.seats.as_ref().is_some_and(|(_, members)| members.contains(&k));
        if l.members.get(&id) != Some(&k) || playing {
            return;
        }
        let Ok(reply) = serde_json::from_value::<Reply>(Value::Object(m.clone())) else { return };
        if reply.generation != a.generation || !reply.valid(&a.proposal) {
            return;
        }
        let now = self.now;
        if let Some(previous) = l.checks.replies.get(&k) {
            if *previous == reply {
                return;
            }
            // Never ignore a revoked approval and leave a stale yes in the room.
            if !self.cm(k).change.take(1.0, now) {
                return self.drop_link(k, HostWhy::TooManyMessages);
            }
        }
        let l = self.lobby.as_mut().expect("a current proposal");
        l.checks.replies.insert(k, reply.clone());
        let to: Vec<_> = l.members.values().copied().collect();
        let text = ServerMessage::LobbyChecked { id, reply }.text();
        for member in to {
            self.send_text(member, &text);
        }
        if let Some(pm) = self.c(k).watch_pm
            && self.lobby.as_ref().is_some_and(|l| !l.can_watch(k, &self.pm(pm).map))
        {
            self.leave_watch_pm(k);
            self.send(k, &ServerMessage::PmEnd { why: PmEndWhy::Error, name: String::new() });
        }
        self.watch_late(k);
        self.rotation_try();
    }
}
