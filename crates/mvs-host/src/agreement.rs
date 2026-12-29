//! A lobby's proposed stages and rules, checked by connection before any draw.
//! While a set runs, new watchers check the same frozen selection and seats.

use indexmap::{IndexMap, IndexSet};
use mvs_protocol::agreement::{Agreement, Check, MatchContent, Proposal, Reply};
use mvs_protocol::fighters::ModKind;
use mvs_protocol::lobby_rules::LobbyData;
use mvs_protocol::messages::{HostWhy, PmEndWhy, ServerMessage};
use serde_json::{Map, Value};

use crate::core::{Core, Due, Lobby};
use crate::link::ConnKey;

#[derive(Default)]
pub(crate) struct Checks {
    pub proposal: Proposal,
    generation: u64,
    // A package check can reduce the rules or map pool after someone has voted.
    revision: u64,
    playable: Option<Vec<String>>,
    sent: Option<Agreement>,
    seats: Option<(LobbyData, Vec<ConnKey>)>,
    replies: IndexMap<ConnKey, Reply>,
    deferred: IndexSet<ConnKey>,
    pub pinned: bool,
}

impl Lobby {
    /// Applying identical stages or just changing the weather preserves ready votes.
    pub(crate) fn replace_rotation(
        &mut self,
        maps: &[String],
        weather: &[mvs_protocol::weather::Weather],
        proposal: Proposal,
    ) {
        let before = self.rules.enabled_maps.clone();
        self.rules.set_maps_with(maps, weather);
        let old = &self.checks.proposal;
        let revisions_changed = old.stages.iter().map(|s| &s.revision).ne(proposal.stages.iter().map(|s| &s.revision));
        if before != self.rules.enabled_maps || old.rules != proposal.rules || revisions_changed {
            self.rules.reset_guest_ready();
        }
        self.checks.proposal = proposal;
    }

    pub(crate) fn busy(&self) -> bool {
        self.pm.is_some() || self.match_id.is_some() || self.set.is_some()
    }

    /// Compare all gameplay options, the leader, members and exact seats, even when two
    /// configurations would have the same MatchShape. A ready click never clears a check.
    fn seats(&self) -> (LobbyData, Vec<ConnKey>) {
        let mut data = self.rules.data();
        data.disabled_mods.clone_from(&self.disabled_mods);
        data.ready.clear();
        // Changes to the vote revision alone must not trigger another check.
        data.revision = 0;
        data.options = data.options.gameplay();
        data.map_weathers.clear();
        data.name.clear();
        data.stop = None;
        for p in data.teams.iter_mut().flatten().chain(&mut data.spectators) {
            p.icon.clear();
            p.username.clear();
        }
        (data, self.members.values().copied().collect())
    }

    fn seated_replies(&self) -> impl Iterator<Item = Option<&Reply>> {
        self.rules
            .teams
            .iter()
            .flatten()
            .filter(|p| !p.is_bot)
            .map(move |p| self.checks.replies.get(self.members.get(&p.account_id)?))
    }

    fn refresh_checks(&mut self) -> Option<Agreement> {
        if self.checks.sent.is_none() && self.checks.proposal == Proposal::default() {
            return None;
        }
        self.checks.replies.retain(|k, _| self.members.values().any(|m| m == k));
        if self.checks.pinned && self.busy() {
            return None;
        }
        let seats = self.seats();
        let c = &self.checks;
        let current = c.sent.as_ref().filter(|a| {
            !c.pinned
                && c.seats.as_ref() == Some(&seats)
                && a.selected_rules() == c.proposal.rules.as_slice()
                && a.proposal.stages.len() == c.proposal.stages.len()
                && a.proposal
                    .stages
                    .iter()
                    .zip(&c.proposal.stages)
                    .all(|(x, y)| x.map == y.map && x.revision == y.revision)
        });
        let (reset, rules) = if let Some(a) = current {
            let active = &a.proposal;
            // Each reduction removes at least one rule. Check the smaller combination
            // again because it can change which stages work and how a match scores.
            if !active.rules.is_empty()
                && let Some(shared) = active.shared_rules(self.seated_replies())
                && shared.len() < active.rules.len()
            {
                (true, shared.into_iter().cloned().collect())
            } else if active.stages != c.proposal.stages {
                // Weather and display names keep the answers for the current subset.
                (false, active.rules.clone())
            } else {
                return None;
            }
        } else {
            // New seats or settings restore the selection, except rules disabled for this room.
            let enabled = c.proposal.rules.iter().filter(|r| !self.mod_disabled(ModKind::Rule, &r.id));
            (true, enabled.cloned().collect())
        };
        let c = &mut self.checks;
        if c.revision == self.rules.revision && c.sent.as_ref().is_some_and(|a| a.proposal.rules != rules) {
            self.rules.reset_guest_ready();
        }
        if c.revision != self.rules.revision {
            c.playable = None;
            c.revision = self.rules.revision;
        }
        if reset {
            c.generation += 1;
            c.replies.clear();
        }
        c.pinned = false;
        let setup = self.rules.match_setup();
        let next = Agreement {
            generation: c.generation,
            selected_rules: (rules != c.proposal.rules).then(|| c.proposal.rules.clone()),
            proposal: Proposal { stages: c.proposal.stages.clone(), rules },
            players: setup.ids,
            teams: setup.setup.players.iter().map(|p| p.team).collect(),
            shape: self.rules.match_shape(),
        };
        let active = c.proposal != Proposal::default();
        c.seats = active.then_some(seats);
        c.sent = active.then(|| next.clone());
        Some(next)
    }

    /// Draw only from the stages every seated human can play. Keep the leader's full
    /// proposal and weather picks for the next pair. A rule applies to the whole set.
    pub(crate) fn agreed_maps(&self, maps: Vec<String>) -> Option<Vec<String>> {
        let c = &self.checks;
        let Some(sent) = &c.sent else {
            return (c.proposal == Proposal::default()).then_some(maps);
        };
        if c.pinned
            || c.seats.as_ref() != Some(&self.seats())
            || !maps.iter().eq(sent.proposal.stages.iter().map(|s| &s.map))
        {
            return None;
        }
        self.playable_maps().filter(|pool| !pool.is_empty())
    }

    fn playable_maps(&self) -> Option<Vec<String>> {
        let sent = self.checks.sent.as_ref()?;
        let shared = sent.proposal.shared_stages(self.seated_replies())?;
        Some(shared.into_iter().filter(|s| !self.mod_disabled(ModKind::Stage, &s.map)).map(|s| s.map.clone()).collect())
    }

    /// Keep the last complete pool through pending checks. Spectators cannot change it.
    fn update_pool(&mut self) -> bool {
        if self.checks.pinned || self.busy() {
            return false;
        }
        let Some(pool) = self.playable_maps() else { return false };
        let old = self.checks.playable.as_ref().unwrap_or(&self.rules.enabled_maps);
        let changed = old != &pool;
        self.checks.playable = Some(pool);
        if changed {
            self.rules.reset_guest_ready();
            self.checks.revision = self.rules.revision;
        }
        changed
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
        let previous = l.rules.revision;
        if let Some(next) = l.refresh_checks() {
            let changed = previous != l.rules.revision;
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
            if changed {
                self.publish_revision();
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

    fn publish_revision(&mut self) {
        self.rotation_upkeep();
        self.send_lobby_state("ready", None, None);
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
        l.replace_rotation(&maps, &weather, proposal);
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
        let check_rules = !l.checks.pinned && !reply.rules.is_empty();
        l.checks.replies.insert(k, reply.clone());
        let to: Vec<_> = l.members.values().copied().collect();
        let text = ServerMessage::LobbyChecked { id, reply }.text();
        for member in to {
            self.send_text(member, &text);
        }
        if check_rules {
            self.publish_checks(None);
        }
        if self.lobby.as_mut().is_some_and(Lobby::update_pool) {
            self.publish_revision();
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
