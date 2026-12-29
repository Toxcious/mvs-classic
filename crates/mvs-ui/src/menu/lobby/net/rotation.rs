//! The lobby's ordered picks and the per-player replies for the current membership and rules.

use std::collections::BTreeMap;

use mvs_protocol::agreement::{Agreement, Check, MAX_STAGES, Proposal, Reply, RuleRef, StageRef, package_map};
use mvs_protocol::messages::ClientMessage;
use mvs_protocol::weather::Weather;

use super::{ChatKind, ChatLine, LobbyEvent, LobbyNote, NetLobby};
use crate::menu::custom_text;

#[derive(Debug, Default)]
pub(super) struct Rotation {
    proposal: Proposal,
    generation: Option<u64>,
    checks: BTreeMap<String, Reply>,
    requested: Option<Proposal>,
    awaiting: bool,
}

impl NetLobby {
    pub fn selected_rules(&self) -> &[RuleRef] {
        &self.rotation.requested.as_ref().unwrap_or(&self.rotation.proposal).rules
    }

    pub fn set_rules(&mut self, mut rules: Vec<RuleRef>) {
        if self.am_i_leader() {
            rules.sort_by(|a, b| a.id.cmp(&b.id));
            self.propose(&self.rules.enabled_maps.clone(), None, rules);
        }
    }

    pub fn has_proposal(&self) -> bool {
        self.rotation.awaiting
            || self.rotation.requested.is_some()
            || !self.rotation.proposal.stages.is_empty()
            || !self.selected_rules().is_empty()
    }

    /// State and its proposal can arrive on separate frames. In particular a returning leader must not
    /// send the kept weather of an ordinary map as a plain rotation and inadvertently clear active rules.
    pub(super) fn expect_proposal(&mut self, entering: bool, active: bool) {
        if entering {
            self.rotation = Rotation::default();
        }
        self.rotation.awaiting = active && self.rotation.proposal == Proposal::default();
    }

    pub fn awaiting_proposal(&self) -> bool {
        self.rotation.awaiting
    }

    pub fn proposed_stage(&self, map: &str) -> Option<&StageRef> {
        self.rotation.proposal.stages.iter().find(|r| r.map == map)
    }

    /// A spectator can become leader with a different copy of the map. Its base may
    /// support weather that the players' agreed copy cannot display.
    pub(crate) fn fixed_weather(&self, map: &str) -> Option<Weather> {
        let row = self.proposed_stage(map)?;
        let required = row.revision.as_ref()?;
        mvs_stage::package::find(map).is_none_or(|p| &p.digest != required).then_some(row.weather)
    }

    /// Keep a missing row's original revision across a weather or rule change, including after a leader change.
    fn stage_ref(&self, map: &str, weather: Weather) -> StageRef {
        if let Some(row) = self.proposed_stage(map) {
            return StageRef { weather: self.fixed_weather(map).unwrap_or(weather), ..row.clone() };
        }
        let mut row = StageRef { map: map.to_owned(), weather, ..Default::default() };
        if let Some(p) = mvs_stage::package::find(map) {
            row.revision = Some(p.digest.clone());
            row.name = p.name.chars().take(24).collect();
            if !row.valid() {
                row.name.clear();
            }
        }
        row
    }

    pub(super) fn propose(&mut self, maps: &[String], weathers: Option<&[Weather]>, rules: Vec<RuleRef>) {
        if self.rotation.awaiting {
            return;
        }
        if maps.len() > MAX_STAGES {
            self.emit(LobbyEvent::Error(LobbyNote::StageLimit));
            return;
        }
        if rules.is_empty() && !maps.iter().any(|m| package_map(m)) {
            if self.has_proposal() {
                self.await_proposal(Proposal::default());
            }
            self.send(ClientMessage::LobbySetMaps { maps: maps.to_vec(), weathers: weathers.map(<[_]>::to_vec) });
            return;
        }
        let stages = maps
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let weather = weathers.and_then(|w| w.get(i)).copied().unwrap_or_else(|| self.rules.weather_of(m));
                self.stage_ref(m, weather)
            })
            .collect();
        let proposal = Proposal { stages, rules };
        if proposal.valid() {
            if self.rotation.proposal != proposal {
                self.await_proposal(proposal.clone());
            }
            self.send(ClientMessage::LobbyPropose(proposal));
        } else {
            self.emit(LobbyEvent::Error(LobbyNote::InvalidContent));
        }
    }

    fn await_proposal(&mut self, proposal: Proposal) {
        self.rotation.requested = Some(proposal);
        self.emit(LobbyEvent::AgreementUpdated);
    }

    pub(super) fn cancel_proposal(&mut self) {
        if self.rotation.requested.take().is_some() {
            self.emit(LobbyEvent::AgreementUpdated);
        }
    }

    pub(super) fn proposed(&mut self, a: &Agreement) {
        if !a.proposal.valid() || self.rotation.generation.is_some_and(|g| g > a.generation) {
            return;
        }
        if self.rotation.generation != Some(a.generation) {
            self.rotation.checks.clear();
        }
        self.rotation.generation = Some(a.generation);
        if self.rotation.requested.as_ref() == Some(&a.proposal) {
            self.rotation.requested = None;
        }
        self.rotation.proposal.clone_from(&a.proposal);
        if std::mem::take(&mut self.rotation.awaiting) {
            self.emit(LobbyEvent::EnabledMapsUpdated(self.rules.enabled_maps.clone()));
        }
        self.emit(LobbyEvent::AgreementUpdated);
    }

    pub(super) fn checked(&mut self, id: &str, reply: &Reply) {
        if self.rotation.generation != Some(reply.generation)
            || !reply.valid(&self.rotation.proposal)
            || self.rules.find(id).is_none()
            || self.rotation.checks.get(id) == Some(reply)
        {
            return;
        }
        self.rotation.checks.insert(id.to_owned(), reply.clone());
        self.emit(LobbyEvent::AgreementUpdated);
        if id == self.my_id() || (self.am_i_leader() && !self.rules.is_spectator(id)) {
            for text in self.problems(id) {
                self.add_chat(ChatLine {
                    from: String::new(),
                    name: String::new(),
                    to: ChatKind::Compatibility,
                    text,
                    mine: false,
                });
            }
        }
    }

    fn problems(&self, id: &str) -> Vec<String> {
        let mut out = Vec::new();
        let Some(reply) = self.rotation.checks.get(id) else { return out };
        let who = self.rules.find(id).map_or(id, |p| p.username.as_str());
        for (r, c) in self.rotation.proposal.rules.iter().zip(&reply.rules) {
            if !matches!(c, Check::Checking | Check::Available) {
                out.push(custom_text::mod_check(who, &r.id, Some(&r.revision), c));
            }
        }
        for (s, c) in self.rotation.proposal.stages.iter().zip(&reply.stages) {
            if !matches!(c, Check::Checking | Check::Available) {
                let id = s.map.strip_prefix("map_stage_").unwrap_or(&s.map);
                out.push(custom_text::mod_check(who, id, s.revision.as_deref(), c));
            }
        }
        out
    }

    /// Readiness and file availability are independent, including for the leader. A spectator needs only
    /// the drawn stage, so their own problems are shown locally but never prevent the players starting.
    pub fn content_blocker(&self) -> Option<String> {
        if self.rotation.awaiting || self.rotation.requested.is_some() {
            return Some(custom_text::STAGES_PENDING.into());
        }
        if !self.has_proposal() {
            return self.rules.enabled_maps.iter().any(|m| package_map(m)).then(|| custom_text::STAGES_PENDING.into());
        }
        let mut pending = false;
        for p in self.rules.players().iter().filter(|p| !p.is_bot) {
            let id = &p.account_id;
            if let Some(problem) = self.problems(id).into_iter().next() {
                return Some(problem);
            }
            pending |= self
                .rotation
                .checks
                .get(id)
                .is_none_or(|r| r.stages.iter().chain(&r.rules).any(|c| *c != Check::Available));
        }
        pending.then(|| custom_text::STAGES_PENDING.into())
    }

    pub fn local_problem(&self) -> Option<String> {
        self.problems(self.my_id()).into_iter().next()
    }

    /// None while a reply is outstanding, or when dropping stages cannot help.
    pub fn shared_stages(&self) -> Option<Vec<(String, Weather)>> {
        if self.rotation.requested.is_some() {
            return None;
        }
        let rows = &self.rotation.proposal.stages;
        let mut shared = vec![true; rows.len()];
        for p in self.rules.players().iter().filter(|p| !p.is_bot) {
            let reply = self.rotation.checks.get(&p.account_id)?;
            for (keep, c) in shared.iter_mut().zip(&reply.stages) {
                if *c == Check::Checking {
                    return None;
                }
                *keep &= *c == Check::Available;
            }
        }
        if shared.iter().all(|ok| *ok) {
            return None;
        }
        Some(rows.iter().zip(shared).filter(|(_, ok)| *ok).map(|(s, _)| (s.map.clone(), s.weather)).collect())
    }
}
