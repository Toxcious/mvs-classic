//! The lobby's ordered picks and the per-player replies for the current membership and rules.

use std::collections::BTreeMap;

use mvs_protocol::agreement::{Agreement, Check, MAX_STAGES, Proposal, Reply, RuleRef, StageRef, package_map};
use mvs_protocol::fighters::ModKind;
use mvs_protocol::lobby_rules::{LobbyData, LobbyPlayer};
use mvs_protocol::messages::ClientMessage;
use mvs_protocol::weather::Weather;

use super::{LobbyEvent, LobbyNote, NetLobby};
use crate::menu::custom_text;

#[derive(Debug, Default)]
pub(super) struct Rotation {
    /// The checks use the rules that remain after the host compares the active players.
    proposal: Proposal,
    /// The leader's full preferences when only a subset is playable.
    selected_rules: Option<Vec<RuleRef>>,
    generation: Option<u64>,
    checks: BTreeMap<String, Reply>,
    /// A player taking a free seat mid-set cannot change the confirmed rotation.
    humans: Vec<String>,
    requested: Option<Proposal>,
    awaiting: bool,
}

impl NetLobby {
    pub fn selected_rules(&self) -> &[RuleRef] {
        let r = &self.rotation;
        if let Some(p) = &r.requested {
            return &p.rules;
        }
        r.selected_rules.as_deref().unwrap_or(&r.proposal.rules)
    }

    /// Only confirmed selections are labeled as in use or skipped in the Mods list.
    pub fn rule_active(&self, id: &str) -> Option<bool> {
        if self.rotation.awaiting
            || self.rotation.requested.is_some()
            || !self.selected_rules().iter().any(|r| r.id == id)
        {
            return None;
        }
        // The current set keeps its agreed rules even when a new player joins a free seat.
        if !self.busy {
            for p in self.rules.teams.iter().flatten().filter(|p| !p.is_bot) {
                let reply = self.rotation.checks.get(&p.account_id)?;
                if reply.rules.iter().any(|c| *c != Check::Available) {
                    return None;
                }
            }
        }
        Some(self.rotation.proposal.rules.iter().any(|r| r.id == id))
    }

    /// The Mods page groups selected stages by the completed checks for these settings.
    /// An unselected or pending stage still uses the players' inventory report.
    pub fn stage_active(&self, map: &str) -> Option<bool> {
        let r = &self.rotation;
        if r.awaiting || r.requested.is_some() {
            return None;
        }
        let i = r.proposal.stages.iter().position(|s| s.map == map)?;
        let mut active = !self.mod_disabled(ModKind::Stage, map);
        for id in &r.humans {
            let reply = r.checks.get(id)?;
            if reply.rules.iter().any(|c| *c != Check::Available) || reply.stages.contains(&Check::Checking) {
                return None;
            }
            active &= reply.stages.get(i)? == &Check::Available;
        }
        Some(active)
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
    pub(super) fn expect_proposal(&mut self, entering: bool, data: &LobbyData, mods_changed: bool) {
        if entering {
            self.rotation = Rotation::default();
        }
        // Never start a new pair on replies collected while one of them was a spectator.
        // Changes during a set leave the agreement pinned until the players return.
        // A new name or icon does not trigger a new agreement on the host.
        fn seat(player: &LobbyPlayer) -> (&str, bool) {
            (&player.account_id, player.is_bot)
        }
        let same_seats = self.rules.teams.len() == data.teams.len()
            && self.rules.teams.iter().zip(&data.teams).all(|(a, b)| a.iter().map(seat).eq(b.iter().map(seat)));
        let changed = !data.busy && (mods_changed || !same_seats || self.rules.leader_id != data.leader_id);
        let empty = self.rotation.proposal == Proposal::default() && self.rotation.selected_rules.is_none();
        self.rotation.awaiting = data.proposal && (self.rotation.awaiting || changed || empty);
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
        // Winner Stays On starts the next pair without a new start request from the leader.
        // Check replacements even when every new map is standard and absent from the previous draw.
        let new_rotation = self.rules.stop.is_some() && !maps.is_empty();
        if !new_rotation && rules.is_empty() && !maps.iter().any(|m| package_map(m)) {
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
            if self.rotation.proposal.stages != proposal.stages || self.selected_rules() != proposal.rules {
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
        if !a.valid() || self.rotation.generation.is_some_and(|g| g > a.generation) {
            return;
        }
        if self.rotation.generation != Some(a.generation) {
            self.rotation.checks.clear();
        }
        self.rotation.generation = Some(a.generation);
        self.rotation.humans.clone_from(&a.players);
        self.rotation.humans.retain(|id| self.rules.find(id).is_none_or(|p| !p.is_bot));
        if self
            .rotation
            .requested
            .as_ref()
            .is_some_and(|p| p.stages == a.proposal.stages && p.rules == a.selected_rules())
        {
            self.rotation.requested = None;
        }
        self.rotation.proposal.clone_from(&a.proposal);
        self.rotation.selected_rules.clone_from(&a.selected_rules);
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
    }

    /// One reason why the current players will skip a selected stage.
    pub fn stage_problem(&self, map: &str) -> Option<String> {
        if self.mod_disabled(ModKind::Stage, map) {
            return Some(custom_text::MOD_DISABLED.into());
        }
        if self.rotation.awaiting || self.rotation.requested.is_some() {
            return None;
        }
        let i = self.rotation.proposal.stages.iter().position(|s| s.map == map)?;
        self.rules.teams.iter().flatten().filter(|p| !p.is_bot).find_map(|p| {
            let c = self.rotation.checks.get(&p.account_id)?.stages.get(i)?;
            (!matches!(c, Check::Checking | Check::Available)).then(|| custom_text::stage_problem(&p.username, c))
        })
    }

    fn playable_stages(&self) -> Option<Vec<&StageRef>> {
        let humans = self.rules.teams.iter().flatten().filter(|p| !p.is_bot);
        let mut stages =
            self.rotation.proposal.shared_stages(humans.map(|p| self.rotation.checks.get(&p.account_id)))?;
        stages.retain(|row| !self.mod_disabled(ModKind::Stage, &row.map));
        Some(stages)
    }

    /// Readiness and file availability are independent. Wait for every seated player to finish
    /// checking the shared rules, then require at least one stage in common.
    pub fn content_blocker(&self) -> Option<String> {
        if self.rotation.awaiting || self.rotation.requested.is_some() {
            return Some(custom_text::STAGES_PENDING.into());
        }
        if !self.has_proposal() {
            return self.rules.enabled_maps.iter().any(|m| package_map(m)).then(|| custom_text::STAGES_PENDING.into());
        }
        match self.playable_stages() {
            None => Some(custom_text::STAGES_PENDING.into()),
            Some(rows) if rows.is_empty() => Some(custom_text::NO_SHARED.into()),
            Some(_) => None,
        }
    }
}
