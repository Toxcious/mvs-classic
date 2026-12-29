//! The Mods tab groups the live inventory by its availability in this lobby.
use std::collections::BTreeMap;
use std::sync::Arc;

use mvs_protocol::fighters::{LobbyMod, ModKey, ModKind, mod_disabled};

use crate::menu::custom_text as text;
use crate::menu::lobby::net::NetLobby;
use crate::menu::online::SessionView;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ModRow {
    pub name: String,
    pub kind: String,
    pub status: String,
    pub players: String,
    pub group: &'static str,
    pub enabled: bool,
    pub key: ModKey,
}

/// Changes to the seats or to selected stages and rules can alter a shared inventory
/// even when no player has installed or removed anything.
#[derive(Debug)]
pub(super) struct ModsView {
    rows: Arc<[LobbyMod]>,
    more: bool,
    players: Vec<(String, String)>,
    rules: BTreeMap<String, Option<bool>>,
    stages: BTreeMap<String, Option<bool>>,
    editable: bool,
    disabled: Vec<ModKey>,
    at_limit: bool,
}

impl ModsView {
    fn seats(lobby: &NetLobby) -> impl Iterator<Item = (&str, &str)> {
        lobby.rules().teams.iter().flatten().filter(|p| !p.is_bot).map(|p| (p.account_id.as_str(), p.username.as_str()))
    }

    pub(super) fn new(session: &SessionView, lobby: &NetLobby) -> Self {
        let players = Self::seats(lobby).map(|(id, name)| (id.to_owned(), name.to_owned())).collect();
        let rules = lobby.selected_rules().iter().map(|r| (r.id.clone(), lobby.rule_active(&r.id))).collect();
        Self {
            rows: session.mods.clone(),
            more: session.more_mods,
            players,
            rules,
            stages: lobby.rules().enabled_maps.iter().map(|id| (id.clone(), lobby.stage_active(id))).collect(),
            editable: lobby.am_i_leader() && !lobby.busy,
            disabled: lobby.disabled_mods().to_vec(),
            at_limit: lobby.mod_limit_reached(),
        }
    }

    pub(super) fn matches(&self, session: &SessionView, lobby: &NetLobby) -> bool {
        Arc::ptr_eq(&self.rows, &session.mods)
            && self.more == session.more_mods
            && self.editable == (lobby.am_i_leader() && !lobby.busy)
            && self.disabled == lobby.disabled_mods()
            && Self::seats(lobby).eq(self.players.iter().map(|(id, name)| (id.as_str(), name.as_str())))
            && self.stages.len() == lobby.rules().enabled_maps.len()
            && lobby.rules().enabled_maps.iter().all(|id| self.stages.get(id) == Some(&lobby.stage_active(id)))
            && self.rules.len() == lobby.selected_rules().len()
            && lobby.selected_rules().iter().all(|r| self.rules.get(&r.id) == Some(&lobby.rule_active(&r.id)))
    }

    /// Keep a switch for disabled mods even after their last owner leaves. A departing
    /// leader's selected rule can also outlive its last copy in the room.
    fn unlisted(&self) -> Vec<LobbyMod> {
        let mut keys = self.disabled.clone();
        for (id, active) in &self.rules {
            if active.is_some() && !mod_disabled(&keys, ModKind::Rule, id) {
                keys.push(ModKey { kind: ModKind::Rule, id: id.clone() });
            }
        }
        keys.into_iter()
            .filter(|k| !self.rows.iter().any(|r| r.kind == k.kind && r.id == k.id))
            .map(|k| LobbyMod {
                kind: k.kind,
                id: k.id,
                unconfirmed: self.players.iter().map(|p| p.0.clone()).collect(),
                ..Default::default()
            })
            .collect()
    }

    fn enabled(&self, row: &LobbyMod) -> bool {
        !mod_disabled(&self.disabled, row.kind, &row.id)
    }

    /// For selected content the lobby checks the settings too. A shared stage can still
    /// be incompatible with the current teams, weather or rules.
    fn confirmed(&self, row: &LobbyMod) -> Option<bool> {
        match row.kind {
            ModKind::Fighter => None,
            ModKind::Stage => self.stages.get(&row.id).copied().flatten(),
            ModKind::Rule => self.rules.get(&row.id).copied().flatten(),
        }
    }

    pub(super) fn notice(&self) -> Option<&'static str> {
        if self.editable && self.at_limit {
            Some(text::MOD_DISABLED_LIMIT)
        } else {
            self.more.then_some(text::MOD_LIMIT_NOTICE)
        }
    }

    fn details(&self, row: &LobbyMod, confirmed: Option<bool>) -> (String, String) {
        let mut reasons = Vec::new();
        let mut players = Vec::new();
        for (status, ids) in
            [(text::MOD_MISSING, &row.lacks), (text::MOD_OTHER, &row.differs), (text::room::CHECKING, &row.unconfirmed)]
        {
            if ids.is_empty() || (status == text::room::CHECKING && confirmed == Some(true)) {
                continue;
            }
            reasons.push(status);
            let names = self.players.iter().filter(|(id, _)| ids.contains(id)).map(|(_, name)| name.as_str());
            players.push(names.collect::<Vec<_>>().join(", "));
        }
        if !reasons.is_empty() {
            return (reasons.join(" / "), players.join(" / "));
        }
        let status = if confirmed == Some(false) {
            text::room::SKIPPED.into()
        } else {
            text::room::all_players(self.players.len())
        };
        (status, String::new())
    }

    pub(super) fn rows(&self) -> Vec<ModRow> {
        let mut pool = Vec::new();
        let mut blocked = Vec::new();
        let mut off = Vec::new();
        for row in self.rows.iter().chain(&self.unlisted()) {
            let enabled = self.enabled(row);
            let confirmed = self.confirmed(row);
            let (group, target) = if !enabled {
                (text::MOD_ROOM_OFF, &mut off)
            } else if row.lacks.is_empty() && row.differs.is_empty() && confirmed.unwrap_or(row.unconfirmed.is_empty())
            {
                (text::MOD_POOL, &mut pool)
            } else {
                (text::MOD_BLOCKED, &mut blocked)
            };
            let (status, players) = self.details(row, confirmed);
            target.push(ModRow {
                group,
                enabled,
                key: ModKey { kind: row.kind, id: row.id.clone() },
                name: if row.name.is_empty() { row.id.clone() } else { row.name.clone() },
                kind: text::mod_type(row.kind).into(),
                status,
                players,
            });
        }
        pool.extend(blocked);
        pool.extend(off);
        pool
    }
}
