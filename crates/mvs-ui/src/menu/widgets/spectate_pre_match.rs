//! UI_SpectatorPreMatch and its UI_SPM_Player cards: a spectator's pre-match, a modal over the lobby page (the build's
//! `spectateLobby`; a spectator never loads the PreMatch level). It shows the map's picture, one card for each
//! player (the name, the team, the previewed or locked fighter and, once every fighter is locked, the perks) and one
//! button: Back to Lobby for the leader, Leave Lobby for a member. It picks nothing; it follows the previews, the
//! locks and the perks the program hands it, and starts the match at once when every perk is locked.
//!
//! Ports `UI_SpectatorPreMatch` and `UI_SPM_Player` (UI specs 23 P.4, 55 section 3).

use serde::{Deserialize, Serialize};

use mvs_protocol::online::PmBegin;

use super::common::ModalBase;
use super::controls::buttons::ButtonSecondary;
use super::controls::{find, wd};
use super::local_play::LPCharacterInfo;
use super::perks::{PerksLoadout, perk_data};
use crate::menu::controller::{Controller, Cx, Handler};
use crate::menu::lobby::loadout::skin_by_name;
use crate::menu::manager::{Manager, Modal, TransitionParams};
use crate::menu::online::{NetPick, OnlineCmd, OnlineEvent, PreMatchCmd, PreMatchEvent};
use crate::menu::view::MenuView;
use crate::slate::{Vis, WidgetId};

/// The Game target's keys of the one button's text (spec 55 section 5).
const KEY_LEAVE: &str = "7873C4FE44E52625406308A2708B62C6";
const KEY_BACK: &str = "793DF9284A41B93899F411ACFDB4EA52";

/// Team style 2 (free for all).
const FREE_FOR_ALL: u8 = 2;

const B_LEAVE: u32 = 1;

/// What the lobby page opens the screen with (`Manager::show_modal`'s extra data, JSON).
#[derive(Serialize, Deserialize)]
pub struct SpectatePreMatchStart {
    /// The pm.begin the spectator was sent.
    pub begin: PmBegin,
    /// The local client leads the lobby (Back to Lobby, else Leave Lobby).
    pub leader: bool,
}

/// GetPlayerWidget(Index): the card of player `index` by the team style. Styles 0, 1 and 3 and the default:
/// Team1Player1, Team2Player1, Team1Player2, Team2Player2; the free for all (2): Team1Player1, Team1Player2,
/// Team2Player1, Team2Player2. None: a player past the four cards.
pub fn card_name(team_style: u8, index: usize) -> Option<&'static str> {
    const TEAMS: [&str; 4] = ["Team1Player1", "Team2Player1", "Team1Player2", "Team2Player2"];
    const FFA: [&str; 4] = ["Team1Player1", "Team1Player2", "Team2Player1", "Team2Player2"];
    if team_style == FREE_FOR_ALL { FFA.get(index).copied() } else { TEAMS.get(index).copied() }
}

/// The label of UI_TeamSelector.SetDisplayedTeam: the tree's "Team 1" with its number the card's TeamIndex + 1.
/// Unverified: the build's label is a locres Format with an Index argument whose key was not found (UI_TeamSelector has
/// no json bytecode); the tree's own text is kept and its digit rewritten.
pub fn team_label(tree_text: &str, team: u32) -> String {
    let head = tree_text.trim_end_matches(|c: char| c.is_ascii_digit());
    format!("{head}{}", team + 1)
}

/// One player's card state.
#[derive(Clone, Debug, Default)]
struct Slot {
    pick: Option<NetPick>,
    locked: bool,
}

/// The modal's controller.
#[derive(Default)]
pub struct SpectatorPreMatch {
    base: ModalBase,
    begin: Option<PmBegin>,
    leader: bool,
    /// The card of each player, by player index.
    cards: Vec<WidgetId>,
    slots: Vec<Slot>,
    /// ShowPerksPanel was called for the cards (every fighter locked).
    perks_shown: bool,
    /// A leave or the match's start is under way.
    gone: bool,
}

impl SpectatorPreMatch {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<SpectatorPreMatch>::default()
    }

    /// The card widgets of the players: the tree's four by `card_name`, a player past them a card of its own in its
    /// team's box. Deviation: the build's tree has four cards and the build four players; the port's big matches have
    /// up to eight, whose extra cards are made here (team 1 in the first box, any other in the second).
    fn build_cards(&mut self, cx: &mut Cx<'_>, b: &PmBegin) {
        let me = cx.w;
        for n in ["Team1Player1", "Team1Player2", "Team2Player1", "Team2Player2"] {
            let c = find(cx, n);
            wd(cx, c).vis = Vis::Collapsed;
        }
        for (i, p) in b.players.iter().enumerate() {
            // the card's own TeamIndex (UI_SPM_Player: 0, and 1 on Team2Player1 / Team2Player2), not the player's team
            let mut team_index = u32::from(p.team != 0);
            let card = match card_name(b.team_style, i) {
                Some(n) => {
                    team_index = u32::from(n.starts_with("Team2"));
                    find(cx, n)
                }
                None => {
                    let w = MenuView::create(cx, "UI_SPM_Player");
                    let to = find(cx, if p.team == 0 { "HB_Team1" } else { "HB_Team2" });
                    MenuView::add_child(cx, to, w, None);
                    w
                }
            };
            self.cards.push(card);
            wd(cx, card).vis = Vis::SelfHitTestInvisible;
            let name = cx.view.tree().find_in(card, "Text_PlayerName");
            wd(cx, name).text = p.name.clone();
            // PreConstruct: UI_TeamSelector.SetDisplayedTeam(TeamIndex), without the arrows (bShowArrows false)
            let sel = cx.view.tree().find_in(card, "UI_TeamSelector");
            for a in ["buttonTeamPrevious", "buttonTeamNext"] {
                let w = cx.view.tree().find_in(sel, a);
                wd(cx, w).vis = Vis::Collapsed;
            }
            let label = cx.view.tree().find_in(sel, "TeamLabel");
            let text = wd(cx, label).text.clone();
            wd(cx, label).text = team_label(&text, team_index);
            // SetDisplayedTeam @1024-1417: the panel tinted by Color for Team of the index
            let tint = super::common::color_for_team(cx, i32::try_from(team_index).unwrap_or(0), None);
            let panel = cx.view.tree().find_in(sel, "Background");
            wd(cx, panel).brush_color = tint;
            let loadout = cx.view.tree().find_in(card, "UI_Perks_Loadout");
            wd(cx, loadout).vis = Vis::Collapsed;
            // a bot's fighter is known from the begin; a human's comes with its preview and lock
            let known = p.bot && !p.character.is_empty();
            let slot = Slot {
                pick: known.then(|| NetPick { character: p.character.clone(), skin: p.skin.clone() }),
                locked: known,
            };
            self.slots.push(slot);
            self.display(cx, i);
        }
        let _ = me;
    }

    /// DisplayCharacter(Character, Skin, bIsReady): the character info, the perks panel's fighter, the variant icon.
    fn display(&mut self, cx: &mut Cx<'_>, i: usize) {
        let Some(card) = self.cards.get(i).copied() else { return };
        let slot = self.slots[i].clone();
        let character = slot.pick.as_ref().map(|p| p.character.as_str()).filter(|c| !c.is_empty());
        let fighter = character.and_then(|c| cx.view.fighters().get(c).cloned());
        let entry =
            character.and_then(|c| cx.view.local_roster().iter().find(|r| r.fighter.as_deref() == Some(c)).cloned());
        let skin = slot
            .pick
            .as_ref()
            .and_then(|p| skin_by_name(fighter.as_ref(), &p.skin).cloned())
            .or_else(|| fighter.as_ref().and_then(|f| f.skins.iter().find(|s| s.is_default).cloned()));
        let info = cx.view.tree().find_in(card, "UI_LP_CharacterInfo");
        cx.visit::<LPCharacterInfo, _>(info, |c, cx| c.set_data(cx, entry.as_ref(), skin.as_ref(), slot.locked));
        let icon = cx.view.tree().find_in(card, "Image_100");
        if let Some(f) = &fighter {
            let tex = skin.as_ref().map_or_else(|| f.skin.icon.clone(), |s| s.icon.clone());
            wd(cx, icon).tex = Some(tex);
        }
        let loadout = cx.view.tree().find_in(card, "UI_Perks_Loadout");
        let c = character.map(str::to_string);
        cx.visit::<PerksLoadout, _>(loadout, |l, cx| {
            l.set_character(cx, c.as_deref());
            // (the character's saved perks are the local player's: the card shows the fighter's own once they come)
            l.set_perks(cx, &[]);
        });
    }

    /// The player of an account id.
    fn player_of(&self, account: &str) -> Option<usize> {
        self.begin.as_ref()?.players.iter().position(|p| !p.id.is_empty() && p.id == account)
    }

    /// AreAllCharactersLocked: the four cards' ShowPerksPanel (vis 3, Set Data(.., false)).
    fn show_perks_when_all_locked(&mut self, cx: &mut Cx<'_>) {
        if self.perks_shown || self.slots.is_empty() || !self.slots.iter().all(|s| s.locked) {
            return;
        }
        self.perks_shown = true;
        for i in 0..self.cards.len() {
            let loadout = cx.view.tree().find_in(self.cards[i], "UI_Perks_Loadout");
            wd(cx, loadout).vis = Vis::HitTestInvisible;
        }
    }

    fn set_pick(&mut self, cx: &mut Cx<'_>, account: &str, pick: &NetPick, locked: bool) {
        let Some(i) = self.player_of(account) else { return };
        let slot = &mut self.slots[i];
        slot.pick = Some(pick.clone());
        slot.locked |= locked;
        self.display(cx, i);
    }

    /// The news of the online pre-match, as the native PreMatchScreen's events.
    fn take_online(&mut self, cx: &mut Cx<'_>) {
        if self.gone || cx.view.session.online.events.is_empty() {
            return;
        }
        let events: Vec<PreMatchEvent> = cx
            .view
            .session
            .online
            .events
            .iter()
            .filter_map(|e| if let OnlineEvent::PreMatch(p) = e { Some(p.clone()) } else { None })
            .collect();
        for e in events {
            match e {
                PreMatchEvent::Previewed { account, pick } => self.set_pick(cx, &account, &pick, false),
                // OnPlayerLockedCharacter: HandlePlayerData, then the perks panels when every fighter is locked
                PreMatchEvent::Locked { account, pick } => {
                    self.set_pick(cx, &account, &pick, true);
                    self.show_perks_when_all_locked(cx);
                }
                PreMatchEvent::PlayersReady { picks, .. } => {
                    for (i, p) in picks.iter().enumerate() {
                        if i < self.slots.len() && !p.character.is_empty() {
                            self.slots[i].pick = Some(p.clone());
                            self.slots[i].locked = true;
                            self.display(cx, i);
                        }
                    }
                    self.show_perks_when_all_locked(cx);
                }
                PreMatchEvent::AllLockedPerks { perks } => self.all_locked_perks(cx, &perks),
                // OnPlayerAbandonedPreMatch: the leave path
                // (the pre-match ended for the players: the screen goes, the lobby stays)
                PreMatchEvent::Kick(_) => self.leave(cx, false),
                _ => {}
            }
        }
    }

    /// OnAllPlayersLockedPerks @2927: HandlePlayerData for all, then the match at once (no reveal, no delay).
    fn all_locked_perks(&mut self, cx: &mut Cx<'_>, perks: &[Vec<String>]) {
        if self.gone {
            return;
        }
        self.perks_shown = false;
        self.show_perks_when_all_locked(cx);
        for i in 0..self.cards.len() {
            let ids: Vec<Option<String>> = perks
                .get(i)
                .map(|p| p.iter().take(4).map(|x| Some(x.clone()).filter(|x| !x.is_empty())).collect())
                .unwrap_or_default();
            let list: Vec<_> = ids.iter().map(|id| perk_data(cx.view, id.as_deref())).collect();
            let loadout = cx.view.tree().find_in(self.cards[i], "UI_Perks_Loadout");
            cx.visit::<PerksLoadout, _>(loadout, |l, cx| l.set_perks(cx, &list));
            self.slots[i].locked = true;
            self.display_locked_only(cx, i);
        }
        self.gone = true;
        let level =
            self.begin.as_ref().map(|b| b.map.clone()).filter(|m| !m.is_empty()).unwrap_or_else(|| "Map".to_string());
        Manager::unfocus_all(cx, 0);
        Manager::transition(
            cx,
            TransitionParams {
                next_level: level,
                kind: 0,
                delay: 0.0,
                force: false,
                level_options: "Lobby".into(),
                ..TransitionParams::default()
            },
        );
    }

    /// UpdatePerks(.., bLocked): the character info's ready mark, the perks left as they are.
    fn display_locked_only(&mut self, cx: &mut Cx<'_>, i: usize) {
        let card = self.cards[i];
        let info = cx.view.tree().find_in(card, "UI_LP_CharacterInfo");
        let slot = self.slots[i].clone();
        let character = slot.pick.as_ref().map(|p| p.character.clone()).filter(|c| !c.is_empty());
        let fighter = character.as_deref().and_then(|c| cx.view.fighters().get(c).cloned());
        let entry = character
            .as_deref()
            .and_then(|c| cx.view.local_roster().iter().find(|r| r.fighter.as_deref() == Some(c)).cloned());
        let skin = slot.pick.as_ref().and_then(|p| skin_by_name(fighter.as_ref(), &p.skin).cloned());
        cx.visit::<LPCharacterInfo, _>(info, |c, cx| c.set_data(cx, entry.as_ref(), skin.as_ref(), true));
    }

    /// Button_LeaveLobby / Button_BackToLobby / OnPlayerAbandonedPreMatch: the same path for both, the main menu.
    /// The leader's Back to Lobby comes to the lobby the main menu shows kept; a member's Leave leaves it.
    /// Deviation: the build's button leaves through BPI_TransitionToMainMenu alone; the port's member also leaves the
    /// lobby (the kept lobby would show again at the main menu), and the pre-match's session is left for the player
    /// (pm.leave), which the host core takes as a watcher's leave only (the players' pre-match goes on).
    /// `button`: from the screen's own button; the pre-match's end (pm.end) leaves the screen only, as the build's
    /// OnPlayerAbandonedPreMatch acts on no lobby membership.
    fn leave(&mut self, cx: &mut Cx<'_>, button: bool) {
        if self.gone {
            return;
        }
        self.gone = true;
        let cmd = if self.leader { PreMatchCmd::BackToLobby } else { PreMatchCmd::Kick };
        cx.online(OnlineCmd::PreMatch(cmd));
        if !self.leader
            && button
            && let Some(mut k) = crate::menu::lobby::take_kept_net()
        {
            k.leave();
            for c in k.take_cmds() {
                cx.online(c);
            }
        }
        for n in ["Button_LeaveLobby", "Button_BackToLobby"] {
            let b = find(cx, n);
            let i = cx.view.tree().find_in(b, "UI_Interactor");
            super::controls::interactor::set_interactable(cx, i, false);
        }
        Manager::unfocus_all(cx, 0);
        Manager::transition(
            cx,
            TransitionParams {
                next_level: "New_MainMenu".into(),
                kind: 0,
                delay: 0.0,
                force: true,
                level_options: "Lobby".into(),
                ..TransitionParams::default()
            },
        );
    }

    /// UpdateBGTexture(MapSlug): the map's picture, else UI_ModeSelect_BG_Training; the brush takes the picture's size.
    fn update_bg_texture(&mut self, cx: &mut Cx<'_>, map: &str) {
        let tex = cx.view.map(map).map(|m| m.data.texture).filter(|t| !t.is_empty());
        let bg = find(cx, "BGColor");
        let w = wd(cx, bg);
        w.tex = Some(tex.unwrap_or_else(|| "UI_ModeSelect_BG_Training".to_string()));
    }
}

impl Modal for SpectatorPreMatch {
    fn pre_show(&mut self, cx: &mut Cx<'_>, id: &str) {
        self.base.pre_show(cx, id);
    }

    /// Construct @2641: the players' cards, the map's picture, the leader's or the member's button, then the screen is
    /// up for the program (the pre-match's news follow).
    fn post_show(&mut self, cx: &mut Cx<'_>, _instructions: &str, extra_data: &str) {
        let Ok(start) = serde_json::from_str::<SpectatePreMatchStart>(extra_data) else { return };
        self.leader = start.leader;
        let begin = start.begin;
        self.build_cards(cx, &begin);
        self.update_bg_texture(cx, &begin.map);
        let sw = find(cx, "Switcher_Lobby");
        wd(cx, sw).active = i32::from(self.leader);
        let me = cx.w;
        for (n, key) in [("Button_LeaveLobby", KEY_LEAVE), ("Button_BackToLobby", KEY_BACK)] {
            let label = cx.view.game_text(key).to_string();
            let b = find(cx, n);
            cx.visit::<ButtonSecondary, _>(b, |b, cx| {
                b.init(cx, &label);
                b.on_click.add(Handler { owner: me, id: B_LEAVE });
            });
        }
        self.begin = Some(begin);
        cx.online(OnlineCmd::PreMatch(PreMatchCmd::ScreenUp));
    }

    fn pre_dismiss(&mut self, _cx: &mut Cx<'_>) {}
    fn post_dismiss(&mut self, _cx: &mut Cx<'_>) {}

    fn request_dismiss(&mut self, cx: &mut Cx<'_>, reason: &str, from_cancel: bool) {
        self.base.request_dismiss(cx, reason, from_cancel);
    }

    fn get_modal_context(&self) -> String {
        self.base.get_modal_context()
    }
}

impl Controller for SpectatorPreMatch {
    fn as_modal(&mut self) -> Option<&mut dyn Modal> {
        Some(self)
    }

    fn tick(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        self.take_online(cx);
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, _arg: &dyn std::any::Any) {
        if id == B_LEAVE {
            self.leave(cx, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cards_follow_the_team_styles_slot_order() {
        let order = |style: u8| (0..5).map(|i| card_name(style, i)).collect::<Vec<_>>();
        let teams = vec![Some("Team1Player1"), Some("Team2Player1"), Some("Team1Player2"), Some("Team2Player2"), None];
        assert_eq!(order(0), teams);
        assert_eq!(order(1), teams);
        assert_eq!(order(3), teams);
        assert_eq!(
            order(2),
            vec![Some("Team1Player1"), Some("Team1Player2"), Some("Team2Player1"), Some("Team2Player2"), None]
        );
    }

    #[test]
    fn the_team_label_keeps_the_trees_words_and_takes_the_team_number() {
        assert_eq!(team_label("Team 1", 0), "Team 1");
        assert_eq!(team_label("Team 1", 1), "Team 2");
        assert_eq!(team_label("Team 12", 3), "Team 4");
    }
}
