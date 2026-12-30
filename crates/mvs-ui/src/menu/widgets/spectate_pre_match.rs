//! Spectator pre-match (UI specs 23 P.4 and 55 section 3). The lobby stays underneath this modal.
//! The spectator follows the picks, locks and final perks without voting or delaying the start.

use serde::{Deserialize, Serialize};

use mvs_protocol::online::{PmBegin, QueuePlayer};
use mvs_protocol::setup::FREE_FOR_ALL;

use super::common::{ModalBase, color_for_team};
use super::controls::buttons::ButtonSecondary;
use super::controls::interactor::{set_context, set_focused, set_interactable};
use super::controls::{find, wd};
use super::perks::perk_pictures;
use crate::element::ElementList;
use crate::menu::controller::{Controller, Cx, Handler};
use crate::menu::custom_text::select as words;
use crate::menu::lineup::{Lineup, Phase, Player};
use crate::menu::manager::{Manager, Modal, TransitionParams};
use crate::menu::online::{NetPick, OnlineCmd, OnlineEvent, PreMatchCmd, PreMatchEvent};
use crate::menu::screens::pre_match::header::{Header, Labels, SCALE, place};
use crate::menu::screens::stage_select::tree::{alpha, col, panel, picture};
use crate::slate::{HAlign, Margin, VAlign, Vis, WidgetId};

const KEY_LEAVE: &str = "7873C4FE44E52625406308A2708B62C6";
const KEY_BACK: &str = "793DF9284A41B93899F411ACFDB4EA52";
const KEY_CHOOSING_PERKS: &str = "5378BE474CC48E59E15CA1B77A01428F";
const B_LEAVE: u32 = 1;
const PICTURES: &str = "spectator-perks";

/// The spectator's modal parameters from the custom game lobby.
#[derive(Serialize, Deserialize)]
pub struct SpectatePreMatchStart {
    pub begin: PmBegin,
    pub leader: bool,
}

/// The last confirmed lineup without the lobby, pointer or controls. Reuse the painted elements
/// through loading. A window resize falls back to the regular loading screen.
#[derive(Debug)]
pub struct Reveal {
    size: [u32; 2],
    list: ElementList,
    count: usize,
}

impl Reveal {
    fn capture(cx: &mut Cx<'_>) -> Box<Self> {
        let mut list = ElementList::default();
        cx.view.paint_alone(cx.fonts, &mut list, &[cx.w]);
        Box::new(Self { size: cx.view.size(), count: list.elements.len(), list })
    }

    /// Discard last frame's FPS and ping before drawing the current ones.
    pub fn frame(&mut self, size: [u32; 2], _source: &ElementList) -> Option<&mut ElementList> {
        if size != self.size || self.count == 0 {
            return None;
        }
        #[cfg(feature = "custom-fighters")]
        self.list.lab_portraits.clone_from(&_source.lab_portraits);
        self.list.elements.truncate(self.count);
        Some(&mut self.list)
    }
}

/// Keep the same coordinate system as the large player lineup at any window shape.
pub(crate) fn board(cx: &mut Cx<'_>, overlay: WidgetId) -> WidgetId {
    let fill = |cx: &mut Cx<'_>, parent, child| {
        let w = wd(cx, child);
        w.h_align = HAlign::Fill;
        w.v_align = VAlign::Fill;
        cx.view.tree_mut().add(parent, child);
    };
    let night = picture(cx, "SpectatorNight", None, [1.; 2], col(0x07112f));
    fill(cx, overlay, night);
    let fit = panel(cx, "ScaleBox", "SpectatorFit");
    fill(cx, overlay, fit);
    let frame = panel(cx, "SizeBox", "SpectatorFrame");
    let w = wd(cx, frame);
    w.h_align = HAlign::Center;
    w.v_align = VAlign::Center;
    w.w_override = 1600. * SCALE;
    w.h_override = 900. * SCALE;
    cx.view.tree_mut().add(fit, frame);
    let board = panel(cx, "CanvasPanel", "SpectatorBoard");
    wd(cx, board).clip = true;
    fill(cx, frame, board);
    board
}

fn stage_texture(cx: &mut Cx<'_>, map: &str) -> String {
    let tex = cx
        .view
        .map(map)
        .map(|m| m.data.texture)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "UI_ModeSelect_BG_Training".to_owned());
    cx.view.load_texture(&tex);
    tex
}

/// Crop the stage art around the platform. Keep its middle lighter than the two ends under the text.
pub(crate) fn stage(cx: &mut Cx<'_>, board: WidgetId, map: &str) -> WidgetId {
    let tex = stage_texture(cx, map);
    let stage = picture(cx, "SpectatorStage", Some(&tex), [1.; 2], [1.; 4]);
    place(cx, board, stage, [0., -329., 1600., 1600.]);
    let wash = picture(cx, "SpectatorTint", None, [1.; 2], alpha(col(0x101c47), 0.62));
    place(cx, board, wash, [0., 0., 1600., 900.]);
    for (name, tex, rect, opacity) in [
        ("SpectatorTop", "UI_GradientMask_White_Top", [0., 0., 1600., 370.], 0.8),
        ("SpectatorBottom", "UI_GradientMask_White", [0., 540., 1600., 360.], 0.96),
        ("SpectatorDotsLeft", "halftone_jagged", [0., 0., 1150., 325.], 0.29),
        ("SpectatorDotsRight", "halftone_jagged", [450., 575., 1150., 325.], 0.29),
    ] {
        cx.view.load_texture(tex);
        let shade = picture(cx, name, Some(tex), [1.; 2], alpha(col(0x060f29), opacity));
        if name == "SpectatorDotsLeft" {
            wd(cx, shade).transform.angle = 180.;
        }
        place(cx, board, shade, rect);
    }
    stage
}

fn stage_name(cx: &Cx<'_>, map: &str) -> String {
    cx.view.map(map).map(|m| m.data.display_name).unwrap_or_default()
}

pub(crate) fn header(cx: &mut Cx<'_>, board: WidgetId, map: &str, players: &[Player], ffa: bool) -> Header {
    let name = stage_name(cx, map);
    let labels = Labels { spectator: true, mode: words::SPECTATING, stage: words::STAGE, map: &name };
    Header::new(cx, board, labels, players, ffa)
}

#[derive(Default)]
struct Slot {
    /// Kept in wire order, independent of which column the team occupies.
    account: String,
    pick: Option<NetPick>,
    locked: bool,
    ready: bool,
}

impl Slot {
    fn new((index, p): (usize, &QueuePlayer)) -> Self {
        let known = p.bot && !p.character.is_empty();
        Self {
            account: if p.id.is_empty() { format!("slot{index}") } else { p.id.clone() },
            pick: known.then(|| NetPick { character: p.character.clone(), skin: p.skin.clone() }),
            locked: known,
            // Only humans send ready signals. Bots use the game's automatic draw.
            ready: p.bot,
        }
    }

    /// A preview can be in flight when the host locks the fighter at its deadline.
    fn apply(&mut self, pick: &NetPick, lock: bool) -> bool {
        if self.locked && !lock {
            return false;
        }
        self.locked |= lock;
        if self.pick.as_ref() == Some(pick) {
            return false;
        }
        self.pick = Some(pick.clone());
        true
    }
}

struct Selection {
    map: String,
    stage: WidgetId,
    header: Header,
    lineup: Lineup,
    slots: Vec<Slot>,
    perks: bool,
}

impl Selection {
    fn new(cx: &mut Cx<'_>, board: WidgetId, b: &PmBegin) -> Self {
        // Deviation: UI_SpectatorPreMatch.GetPlayerWidget assumed four players alternating between
        // two teams. In Classic, teams can be uneven and any slot can belong to a third or fourth team.
        let players: Vec<_> = b
            .players
            .iter()
            .enumerate()
            .map(|(sel, p)| {
                let team = u8::try_from(p.team).unwrap_or_default();
                Player {
                    sel,
                    team,
                    name: p.name.clone(),
                    color: color_for_team(cx, i32::from(team), None),
                    bot: p.bot,
                    level: None,
                    local: false,
                }
            })
            .collect();
        let ffa = b.team_style == FREE_FOR_ALL;
        let stage = stage(cx, board, &b.map);
        let header = header(cx, board, &b.map, &players, ffa);
        let lineup = Lineup::new(cx, board, &players, ffa, Phase::Fighters);
        let slots = b.players.iter().enumerate().map(Slot::new).collect();
        let mut s = Self { map: b.map.clone(), stage, header, lineup, slots, perks: false };
        s.header.title(cx, words::CHOOSING_FIGHTERS, false);
        for i in 0..s.slots.len() {
            s.show_pick(cx, i);
        }
        s.progress(cx);
        s
    }

    fn show_pick(&mut self, cx: &mut Cx<'_>, i: usize) {
        let pick = self.slots[i].pick.as_ref().filter(|p| !p.character.is_empty());
        self.lineup.set_pick(cx, i, pick.map(|p| p.character.as_str()), pick.map(|p| p.skin.as_str()));
    }

    fn player(&self, account: &str) -> Option<usize> {
        self.slots.iter().position(|p| p.account == account)
    }

    fn set_pick(&mut self, cx: &mut Cx<'_>, account: &str, pick: &NetPick, lock: bool) {
        let Some(i) = self.player(account) else { return };
        if self.slots[i].apply(pick, lock) {
            self.show_pick(cx, i);
        }
    }

    fn confirmed(&mut self, cx: &mut Cx<'_>, picks: &[NetPick], map: &str) {
        if !map.is_empty() && self.map != map {
            self.map = map.to_owned();
            let tex = stage_texture(cx, map);
            wd(cx, self.stage).tex = Some(tex);
            self.header.stage(cx, words::STAGE, &stage_name(cx, map));
        }
        for (i, p) in picks.iter().take(self.slots.len()).enumerate() {
            if !p.character.is_empty() && self.slots[i].apply(p, true) {
                self.show_pick(cx, i);
            }
        }
    }

    fn progress(&mut self, cx: &mut Cx<'_>) {
        if !self.perks && !self.slots.is_empty() && self.slots.iter().all(|s| s.locked) {
            self.perks = true;
            self.lineup.phase(cx, Phase::Perks, false);
            let title = cx.view.game_text(KEY_CHOOSING_PERKS).trim_end_matches(['.', '…']).to_string();
            self.header.title(cx, &title, false);
            let mut pictures = Vec::new();
            for s in &self.slots {
                for name in perk_pictures(cx.view, s.pick.as_ref().map(|p| p.character.as_str())) {
                    if !pictures.contains(&name) {
                        pictures.push(name);
                    }
                }
            }
            cx.view.hold_pictures(PICTURES, pictures.iter().map(String::as_str));
        }
        let mut count = 0;
        for (i, slot) in self.slots.iter().enumerate() {
            let ready = if self.perks { slot.ready } else { slot.locked };
            self.lineup.ready(cx, i, ready);
            count += usize::from(ready);
        }
        self.header.progress(cx, count, self.perks);
    }

    fn reveal(&mut self, cx: &mut Cx<'_>, perks: &[Vec<String>]) {
        self.header.title(cx, words::PERKS, false);
        self.header.hide_progress(cx);
        self.lineup.phase(cx, Phase::Reveal, false);
        for (i, p) in perks.iter().take(self.slots.len()).enumerate() {
            let ids: Vec<_> = p.iter().take(4).map(|id| (!id.is_empty()).then(|| id.clone())).collect();
            self.lineup.perks(cx, i, &ids);
        }
    }
}

#[derive(Default)]
pub struct SpectatorPreMatch {
    base: ModalBase,
    leader: bool,
    selection: Option<Selection>,
    gone: bool,
}

impl SpectatorPreMatch {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<SpectatorPreMatch>::default()
    }

    fn take_online(&mut self, cx: &mut Cx<'_>) {
        let Some(s) = &mut self.selection else { return };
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
        if events.is_empty() {
            return;
        }
        for e in events {
            match e {
                PreMatchEvent::Previewed { account, pick } => s.set_pick(cx, &account, &pick, false),
                PreMatchEvent::Locked { account, pick } => s.set_pick(cx, &account, &pick, true),
                PreMatchEvent::PlayersReady { picks, map } => s.confirmed(cx, &picks, &map),
                PreMatchEvent::ReadyPerks { account } => {
                    if let Some(i) = s.player(&account) {
                        s.slots[i].ready = true;
                    }
                }
                PreMatchEvent::AllLockedPerks { perks } => {
                    s.reveal(cx, &perks);
                    self.start(cx);
                    return;
                }
                PreMatchEvent::Kick(_) => {
                    self.leave(cx, false);
                    return;
                }
                _ => {}
            }
        }
        s.progress(cx);
    }

    /// OnAllPlayersLockedPerks @2927 starts travel immediately. Keep the final lineup on screen
    /// through that transition and loading instead of adding a timer or asking the relay to wait.
    fn start(&mut self, cx: &mut Cx<'_>) {
        self.gone = true;
        let level = self
            .selection
            .as_ref()
            .map(|s| s.map.clone())
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| "Map".to_string());
        Manager::unfocus_all(cx, 0);
        let switcher = find(cx, "Switcher_Lobby");
        wd(cx, switcher).vis = Vis::Collapsed;
        Manager::clear_transition(cx);
        cx.view.session.spectator_reveal = Some(Reveal::capture(cx));
        Manager::transition(
            cx,
            TransitionParams {
                next_level: level,
                kind: 0,
                level_options: "Lobby".into(),
                ..TransitionParams::default()
            },
        );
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
            set_interactable(cx, i, false);
        }
        Manager::unfocus_all(cx, 0);
        Manager::clear_transition(cx);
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

    fn button(&mut self, cx: &mut Cx<'_>, board: WidgetId) {
        let sw = find(cx, "Switcher_Lobby");
        wd(cx, sw).active = i32::from(self.leader);
        wd(cx, sw).pad = Margin::default();
        place(cx, board, sw, [48., 818., if self.leader { 241. } else { 215. }, 50.]);
        let me = cx.w;
        let (name, key) = if self.leader { ("Button_BackToLobby", KEY_BACK) } else { ("Button_LeaveLobby", KEY_LEAVE) };
        let b = find(cx, name);
        let label = cx.view.game_text(key).to_string();
        let leader = self.leader;
        cx.visit::<ButtonSecondary, _>(b, |button, cx| {
            button.init(cx, &label);
            button.on_click.add(Handler { owner: me, id: B_LEAVE });
            if leader {
                let arrow = "ui_icons_backarrow";
                cx.view.load_texture(arrow);
                button.set_icon(cx, Some(arrow.to_owned()));
                let size = find(cx, "IconSize");
                wd(cx, size).w_override = 29. * SCALE;
                wd(cx, size).h_override = 29. * SCALE;
            }
        });
        self.base.context = cx.view.manager.new_guid();
        let i = ButtonSecondary::interactor(cx, b);
        set_context(cx, i, &self.base.context);
        set_focused(cx, i, false);
    }
}

impl Modal for SpectatorPreMatch {
    fn pre_show(&mut self, cx: &mut Cx<'_>, id: &str) {
        self.base.pre_show(cx, id);
    }

    fn post_show(&mut self, cx: &mut Cx<'_>, _instructions: &str, extra_data: &str) {
        let Ok(start) = serde_json::from_str::<SpectatePreMatchStart>(extra_data) else { return };
        self.leader = start.leader;
        let bg = find(cx, "BGColor");
        let overlay = cx.view.tree().widget(bg).parent.expect("the spectator background is in an overlay");
        for old in cx.view.tree().widget(overlay).children.clone() {
            wd(cx, old).vis = Vis::Collapsed;
        }
        let board = board(cx, overlay);
        self.selection = Some(Selection::new(cx, board, &start.begin));
        self.button(cx, board);
        cx.online(OnlineCmd::PreMatch(PreMatchCmd::ScreenUp));
    }

    fn pre_dismiss(&mut self, cx: &mut Cx<'_>) {
        if let Some(s) = &self.selection {
            s.lineup.release(cx);
        }
        cx.view.release_pictures(PICTURES);
    }

    fn post_dismiss(&mut self, _cx: &mut Cx<'_>) {}

    fn request_dismiss(&mut self, cx: &mut Cx<'_>, _reason: &str, _from_cancel: bool) {
        // The lobby underneath is detached, so the modal must always use the full leave path.
        self.leave(cx, true);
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
    fn only_a_confirmed_pick_replaces_a_lock() {
        let mut slot = Slot::default();
        let pick = NetPick { character: "taz".into(), skin: "skin1".into() };
        let other = NetPick { character: "taz".into(), skin: "skin2".into() };
        assert!(slot.apply(&pick, false));
        assert!(!slot.apply(&pick, true));
        assert!(slot.locked && !slot.ready);
        assert!(!slot.apply(&other, false));
        assert_eq!(slot.pick.as_ref(), Some(&pick));
        assert!(slot.apply(&other, true));
        assert_eq!(slot.pick.as_ref(), Some(&other));
    }
}
