//! UI_LobbySpectator: one slot of the custom lobby's spectator block (WBP_CustomGame `UpdateSpectators` makes one per
//! entry, `max(4, n)` of them): an occupied slot shows the spectator's name, the leader's mark and the leader's Kick
//! and Promote buttons; an empty one is an Add button open to every member.
//!
//! Ports `UI_LobbySpectator` (the Blueprint's Populate, UpdateContext and the three click events).

use std::any::Any;

use mvs_protocol::lobby_rules::LobbyPlayer;

use super::controls::buttons::ButtonSecondary;
use super::controls::interactor;
use super::controls::tooltip::tooltip_params;
use super::controls::{find, set_tooltip, wd};
use crate::menu::controller::{Controller, Cx, Event, Handler};
use crate::slate::{Vis, WidgetId};

/// Populate @649-@821: a name over this many characters is cut to them and "...", its full text the label's tip.
pub const NAME_LIMIT: usize = 16;
/// The slots always shown (more when there are more spectators): the native PopulateSpecatorPlayerUIData makes at
/// least four (native_spectator.md section 5.1).
pub const MIN_SLOTS: usize = 4;
/// UpdateSpectators' slot padding.
pub const SLOT_PADDING: f64 = 20.0;

const S_ADD: u32 = 1;
const S_KICK: u32 = 2;
const S_PROMOTE: u32 = 3;

/// The label of a spectator's name and the tip that carries the whole name (None: it fits).
pub fn spectator_label(name: &str) -> (String, Option<String>) {
    if name.chars().count() > NAME_LIMIT {
        (format!("{}...", name.chars().take(NAME_LIMIT).collect::<String>()), Some(name.to_string()))
    } else {
        (name.to_string(), None)
    }
}

/// What a slot's Kick and Promote buttons do: the local client leads and the slot's user is not the leader.
pub fn leader_actions(am_leader: bool, slot_id: &str, leader_id: &str) -> bool {
    am_leader && slot_id != leader_id
}

/// One slot of the spectator block.
#[derive(Debug, Default)]
pub struct LobbySpectator {
    /// InviteClicked.
    pub invite_clicked: Event<()>,
    /// KickClicked(AccountID).
    pub kick_clicked: Event<String>,
    /// PromoteClicked(AccountID).
    pub promote_clicked: Event<String>,
    spectator: Option<LobbyPlayer>,
}

impl LobbySpectator {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<LobbySpectator>::default()
    }

    fn interactor_of(cx: &Cx<'_>, name: &str) -> WidgetId {
        let b = find(cx, name);
        cx.view.tree().find_in(b, "UI_Interactor")
    }

    /// Populate: a spectator fills the slot (`None`: the empty one, its Add button on). `leader_id` is the lobby's
    /// leader, `am_leader` the local client leads.
    pub fn populate(&mut self, cx: &mut Cx<'_>, spectator: Option<&LobbyPlayer>, leader_id: &str, am_leader: bool) {
        self.spectator = spectator.cloned();
        let occupied = find(cx, "Slot_Occupied");
        let add = find(cx, "Button_AddPlayer");
        let add_i = Self::interactor_of(cx, "Button_AddPlayer");
        let Some(s) = spectator else {
            let o = wd(cx, occupied);
            o.opacity = 0.0;
            o.vis = Vis::Collapsed;
            let a = wd(cx, add);
            a.opacity = 1.0;
            a.vis = Vis::Visible;
            interactor::set_interactable(cx, add_i, true);
            return;
        };
        let o = wd(cx, occupied);
        o.opacity = 1.0;
        o.vis = Vis::Visible;
        let a = wd(cx, add);
        a.opacity = 0.0;
        a.vis = Vis::HitTestInvisible;
        interactor::set_interactable(cx, add_i, false);
        let (shown, tip) = spectator_label(&s.username);
        let label = find(cx, "PlayerLabel");
        let text = cx.view.tree().find_in(label, "label");
        wd(cx, text).text = shown;
        let target = cx.view.tree().find_in(label, "UI_Interactor");
        // UI_TextWithTooltip UpdateTooltipText: shown only for a cut name (Offset (0, 50), Placement 8)
        set_tooltip(cx, target, tooltip_params(tip.as_deref().unwrap_or_default(), tip.is_some(), 0.0, 50.0, 8));
        // Deviation: no platform icon beside the name (UI_UserPlatformIndicator SetUser reads the account's platform
        // in native code; the port's accounts have no platform)
        let indicator = find(cx, "UI_UserPlatformIndicator");
        wd(cx, indicator).vis = Vis::Collapsed;
        let leader = s.account_id == leader_id;
        let mark = find(cx, "LeaderIndicator");
        wd(cx, mark).vis = if leader { Vis::HitTestInvisible } else { Vis::Collapsed };
        let acts = leader_actions(am_leader, &s.account_id, leader_id);
        for n in ["Button_Kick", "Button_Promote"] {
            let b = find(cx, n);
            wd(cx, b).vis = if acts { Vis::Visible } else { Vis::Collapsed };
            let i = Self::interactor_of(cx, n);
            interactor::set_interactable(cx, i, acts);
        }
    }

    /// UpdateContext: the three buttons' interactors.
    pub fn update_context(&self, cx: &mut Cx<'_>, ctx: &str) {
        let list: Vec<WidgetId> =
            ["Button_AddPlayer", "Button_Kick", "Button_Promote"].iter().map(|n| Self::interactor_of(cx, n)).collect();
        interactor::batch_set_context(cx, &list, ctx);
    }

    /// The spectator the slot shows.
    pub fn spectator(&self) -> Option<&LobbyPlayer> {
        self.spectator.as_ref()
    }
}

impl Controller for LobbySpectator {
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        for (n, id) in [("Button_AddPlayer", S_ADD), ("Button_Kick", S_KICK), ("Button_Promote", S_PROMOTE)] {
            let b = find(cx, n);
            cx.visit::<ButtonSecondary, _>(b, |b, _| b.on_click.add(Handler { owner: me, id }));
        }
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, _arg: &dyn Any) {
        match id {
            S_ADD => cx.emit(self, |c| &c.invite_clicked, &()),
            S_KICK | S_PROMOTE => {
                let Some(a) = self.spectator.as_ref().map(|s| s.account_id.clone()) else { return };
                if id == S_KICK {
                    cx.emit(self, |c| &c.kick_clicked, &a);
                } else {
                    cx.emit(self, |c| &c.promote_clicked, &a);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_of_sixteen_characters_stays_and_a_longer_one_is_cut() {
        assert_eq!(spectator_label("SixteenCharsName"), ("SixteenCharsName".to_string(), None));
        let (shown, tip) = spectator_label("SeventeenCharsNam!");
        assert_eq!(shown, "SeventeenCharsNa...");
        assert_eq!(tip.as_deref(), Some("SeventeenCharsNam!"));
    }

    #[test]
    fn a_name_is_cut_by_characters_not_bytes() {
        let name = "ééééééééééééééééé";
        assert_eq!(name.chars().count(), 17);
        assert_eq!(spectator_label(name).0, format!("{}...", "é".repeat(16)));
    }

    #[test]
    fn kick_and_promote_are_the_leaders_and_never_on_the_leader() {
        assert!(leader_actions(true, "b", "a"));
        assert!(!leader_actions(true, "a", "a"), "never on the leader");
        assert!(!leader_actions(false, "b", "a"), "a member has none");
    }
}
