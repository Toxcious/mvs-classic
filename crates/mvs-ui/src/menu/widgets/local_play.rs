//! Local Play lobby and its optional per-player editors.

use std::any::Any;

use serde_json::json;

use super::common::{ModalBase, fill_page, palette_entry};
use super::controls::buttons::{ButtonMain, IconButton};
use super::controls::input_label::InputLabel;
use super::controls::interactor::{batch_set_context, set_focused};
use super::controls::{find, prop_bool, prop_f64, prop_str, wd};
use super::local_play_steps::{
    GlyphEntries, LPPlayerConfirmReady, LPPlayerCosmetics, LPPlayerPerks, LPPlayerReady, perk_slugs_of,
};
use super::modals::show_modal_generic;
use super::perks::{Perk, PerksEquipper, PerksLoadout, perk_pictures};
use crate::bundle::{Rgba, RosterEntry, SkinInfo};
use crate::menu::controller::{Controller, Cx, Event, Handler};
use crate::menu::custom_text;
use crate::menu::local_play_match::{
    Device, InputSource, begin_local_lineup, keyboard_number, listen_pads, local_player_devices, take_pad_events,
    team_style_alias, toggle_multi_input,
};
use crate::menu::manager::{DialogParams, Manager, Modal, TransitionParams};
use crate::menu::pictures::roster_pictures;
use crate::menu::screens::lab_selectors::{GridItemList, TileData, run_on};
use crate::menu::screens::pre_match::child_widgets::{InputLabelButton, PMSkinSelector};
use crate::menu::screens::stage_select::{self, StagePick, StageSelect, StageSpec};
use crate::menu::session::HOMESCREEN_LOCAL_PLAY;
use crate::slate::{Vis, WidgetId};

// UI_MatchSetup_PlayerState by value (the enum asset's Names: NewEnumerator8 0, 4 1, 9 2, 0 3, 5 4, 6 5, 1 6, 2 7,
// 7 8, 3 9)
pub const UNAVAILABLE: i32 = 0;
pub const VACANT: i32 = 1;
pub const INVITE: i32 = 2;
pub const CHARACTER: i32 = 3;
pub const SKIN: i32 = 4;
pub const SOFT_LOCKED: i32 = 5;
pub const COSMETICS: i32 = 6;
pub const PERKS: i32 = 7;
pub const CONFIRM_READY: i32 = 8;
pub const READY: i32 = 9;
const STATE_OF: [i32; 10] = [3, 6, 7, 9, 1, 4, 5, 8, 0, 2];

/// The state a "State" property names (an enumerator's tail `NewEnumerator<n>`; any other is the character step).
fn state_of(name: &str) -> i32 {
    name.strip_prefix("NewEnumerator")
        .and_then(|n| n.parse::<usize>().ok())
        .and_then(|n| STATE_OF.get(n).copied())
        .unwrap_or(CHARACTER)
}

/// UE's Ease (EEasingFunc 6 EaseOut, 7 EaseInOut) at blend exponent e
fn ease_out(a: f64, b: f64, t: f64, e: f64) -> f64 {
    a + (b - a) * (1.0 - (1.0 - t).powf(e))
}

fn lerp(a: Rgba, b: Rgba, t: f64) -> Rgba {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t]
}

const CLEAR: Rgba = [0.0, 0.0, 0.0, 0.0];
const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];
/// characterFG's colour (UI_MatchSetup_Player @12231)
const FG: Rgba = [0.009134, 0.01033, 0.029557, 1.0];

/// GetPaletteEntry of a team index (@11128-11235): 0 Ally, 1 Enemy, 2 Team3, 3 Team4
fn team_color(cx: &Cx<'_>, team: i32) -> Rgba {
    palette_entry(cx, [0, 1, 3, 4][usize::try_from(team).unwrap_or(0).min(3)])
}

/// (the port's own) the owners of the pictures the screen holds: the grid's portraits for its life, the focused
/// fighter's skins (the slot's thumbnail and the skin strip) while it is focused
const PICTURES_LOCAL: &str = "localPlay";

/// (the port's own) a slot's pictures past the soft-locked step: its skin's Local Play portrait and its fighter's perk
/// icons
fn pictures_local_slot(player: i32) -> String {
    format!("localPlay:slot{player}")
}

/// Increment Team's WrapInt maximum per team style (UI_MatchSetup_Player @15373-15583: 1v1 1, Teams 1, FFA 3, none 0)
const TEAM_MAX: [i32; 4] = [1, 1, 3, 0];

/// Increment Team's WrapInt maximum: `TEAM_MAX` of the style.
/// Deviation: (the port's own) Teams wraps at the Teams row's count (`LocalPlaySettings::teams`, 2 to 4); the
/// build's Teams has two teams.
fn team_max(cx: &Cx<'_>) -> i32 {
    let l = &cx.prefs.local_play;
    if l.team_style == 1 { i32::from(l.teams.max(2)) - 1 } else { TEAM_MAX[usize::from(l.team_style).min(3)] }
}

/// (the port's own) The team count of the style's config, as `handle_match_settings` compares it: the Teams row's in
/// Teams, else 2.
fn config_teams(cx: &Cx<'_>) -> u8 {
    let l = &cx.prefs.local_play;
    if l.team_style == 1 { l.teams } else { 2 }
}

fn handler(cx: &Cx<'_>, id: u32) -> Handler {
    Handler { owner: cx.w, id }
}

fn style_of(cx: &Cx<'_>) -> u8 {
    cx.prefs.local_play.team_style
}

/// The interactor child of a button.
fn inter(cx: &Cx<'_>, button: WidgetId) -> WidgetId {
    cx.view.tree().find_in(button, "UI_Interactor")
}

/// UI_Functions BatchSetContext and BatchSetPlayerIndex of a list of interactors.
pub(super) fn set_interactors(cx: &mut Cx<'_>, list: &[WidgetId], ctx: &str, player: i32) {
    batch_set_context(cx, list, ctx);
    for &i in list {
        if let Some(s) = cx.view.manager.interactor_mut(i) {
            s.player_index = player;
        }
    }
}

/// UI_InputLabel.SetPlayerIndex @7822: Params.PlayerIndex, then Refresh
pub(super) fn set_label_player(cx: &mut Cx<'_>, label: WidgetId, player: i32) {
    cx.visit::<InputLabel, _>(label, |l, cx| {
        let mut p = l.params.clone();
        p.player_index = player;
        l.update_params(cx, p);
    });
}

/// UI_ButtonMain / UI_ButtonSecondary "Set Input Player Index": the button's input label's player
pub(super) fn set_input_player_index(cx: &mut Cx<'_>, button: WidgetId, player: i32) {
    let label = cx.view.tree().find_in(button, "UI_InputLabel");
    set_label_player(cx, label, player);
}

// ---------- UI_LP_CharacterInfo ----------

#[derive(Debug, Default)]
pub struct LPCharacterInfo;

impl LPCharacterInfo {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(LPCharacterInfo)
    }

    /// Set Data(Character, Skin, Ready) @15: no character leaves an empty name (the TextConst @486 is empty), no skin
    /// an empty variant (@328, visibility unchanged); a default skin's name is Hidden, another's
    /// SelfHitTestInvisible.
    pub fn set_data(&mut self, cx: &mut Cx<'_>, c: Option<&RosterEntry>, skin: Option<&SkinInfo>, ready: bool) {
        let label = find(cx, "characterLabel");
        wd(cx, label).text = c.map(|c| c.display_name.clone()).unwrap_or_default();
        let variant = find(cx, "variantLabel");
        let v = wd(cx, variant);
        match skin {
            Some(s) => {
                v.text = s.display_name.clone();
                v.vis = if s.is_default { Vis::Hidden } else { Vis::SelfHitTestInvisible };
            }
            None => v.text.clear(),
        }
        let icon = find(cx, "readyIcon");
        wd(cx, icon).vis = if ready { Vis::SelfHitTestInvisible } else { Vis::Collapsed };
        let spinner = find(cx, "UI_Spinner");
        wd(cx, spinner).vis = if ready { Vis::Collapsed } else { Vis::SelfHitTestInvisible };
    }
}

impl Controller for LPCharacterInfo {}

// ---------- the state widgets of a slot ----------

/// UI_LP_Player_Vacant: OnInitialized @225 plays IdleAnim with no loop count (0: for ever) and picks the join icon of
/// the platform (PC: ui_icons_controller, the tree's own). The join itself is the slot's (OnKeyPressed).
#[derive(Debug, Default)]
pub struct LPPlayerVacant {
    pub player_index: i32,
}

impl LPPlayerVacant {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<LPPlayerVacant>::default()
    }

    /// Update Context(Context, Player Index): no interactors.
    pub fn update_context(&mut self, _cx: &mut Cx<'_>, _ctx: &str, player: i32) {
        self.player_index = player;
    }
}

impl Controller for LPPlayerVacant {
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        cx.view.play(me, "IdleAnim", false, 1.0);
    }

    /// (the port's own) the view plays an animation once: it is started again when it ends
    fn timers(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        let me = cx.w;
        if !cx.view.is_animation_playing(me, "IdleAnim") {
            cx.view.play(me, "IdleAnim", false, 1.0);
        }
    }
}

/// UI_LP_Player_Unavailable: Set Unavailable Text @225
#[derive(Debug, Default)]
pub struct LPPlayerUnavailable {
    pub player_index: i32,
}

impl LPPlayerUnavailable {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<LPPlayerUnavailable>::default()
    }

    pub fn update_context(&mut self, _cx: &mut Cx<'_>, _ctx: &str, player: i32) {
        self.player_index = player;
    }

    pub fn set_unavailable_text(&mut self, cx: &mut Cx<'_>, t: &str) {
        let l = find(cx, "unavailableLabel");
        wd(cx, l).text = t.to_string();
    }
}

impl Controller for LPPlayerUnavailable {}

/// UI_LP_Player_Character: Set Character @270 -> Update Appearance @308 (Set Data(Character, none, false)); Update
/// Context also gives the confirm label its player (@220).
#[derive(Debug, Default)]
pub struct LPPlayerCharacter {
    pub player_index: i32,
    pub character: Option<RosterEntry>,
}

impl LPPlayerCharacter {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<LPPlayerCharacter>::default()
    }

    pub fn update_context(&mut self, cx: &mut Cx<'_>, _ctx: &str, player: i32) {
        self.player_index = player;
        let label = find(cx, "UI_InputLabel_Confirm");
        set_label_player(cx, label, player);
    }

    pub fn set_character(&mut self, cx: &mut Cx<'_>, c: Option<&RosterEntry>) {
        self.character = c.cloned();
        let info = find(cx, "UI_LP_CharacterInfo");
        cx.visit::<LPCharacterInfo, _>(info, |i, cx| i.set_data(cx, c, None, false));
    }
}

impl Controller for LPPlayerCharacter {}

/// UI_LP_Player_SoftLocked: Set Data @225 -> @282 (Set Data(Character, Skin, true))
#[derive(Debug, Default)]
pub struct LPPlayerSoftLocked {
    pub player_index: i32,
}

impl LPPlayerSoftLocked {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<LPPlayerSoftLocked>::default()
    }

    pub fn update_context(&mut self, _cx: &mut Cx<'_>, _ctx: &str, player: i32) {
        self.player_index = player;
    }

    pub fn set_data(&mut self, cx: &mut Cx<'_>, c: Option<&RosterEntry>, skin: Option<&SkinInfo>) {
        let info = find(cx, "UI_LP_CharacterInfo");
        cx.visit::<LPCharacterInfo, _>(info, |i, cx| i.set_data(cx, c, skin, true));
    }
}

impl Controller for LPPlayerSoftLocked {}

const SK_READY: u32 = 1;
const SK_SELECTED: u32 = 2;

/// UI_LP_Player_Skin: the skin strip and Ready.
#[derive(Debug, Default)]
pub struct LPPlayerSkin {
    pub player_index: i32,
    /// SkinSelectedEvent(Player Index, Skin Data)
    pub skin_selected_event: Event<(i32, SkinInfo)>,
    skin_data: Option<SkinInfo>,
}

impl LPPlayerSkin {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<LPPlayerSkin>::default()
    }

    fn selector(cx: &Cx<'_>) -> WidgetId {
        find(cx, "UI_PM_SkinSelector")
    }

    fn button_ready(cx: &Cx<'_>) -> WidgetId {
        find(cx, "buttonReady")
    }

    /// Update Context @513 -> @213: the button's interactor, also the strip's Player Index and context
    pub fn update_context(&mut self, cx: &mut Cx<'_>, ctx: &str, player: i32) {
        self.player_index = player;
        let b = inter(cx, Self::button_ready(cx));
        set_interactors(cx, &[b], ctx, player);
        let s = Self::selector(cx);
        cx.view.tree_mut().set_prop(s, "Player Index", json!(player));
        let ctx = ctx.to_string();
        cx.visit::<PMSkinSelector, _>(s, |s, cx| s.update_context(cx, &ctx));
    }

    /// Set Character @572: Skin Data is the strip's focused skin after its SetCharacter (the saved or default one)
    pub fn set_character(&mut self, cx: &mut Cx<'_>, c: Option<&RosterEntry>) {
        self.skin_data = None;
        let s = Self::selector(cx);
        self.skin_data = cx
            .visit::<PMSkinSelector, _>(s, |s, cx| {
                s.set_character(cx, c);
                s.focused_skin.clone()
            })
            .flatten();
    }

    /// Focus @906 -> @51: the strip's selected tile (FocusSelected @9476: skinList.FocusIndex), or Ready without one
    pub fn focus(&mut self, cx: &mut Cx<'_>) {
        let s = Self::selector(cx);
        let list = cx.view.tree().find_in(s, "skinList");
        let player = self.player_index;
        let at = cx
            .visit::<GridItemList, _>(list, |l, _| {
                l.items().iter().position(|w| matches!(l.record(*w), Some((Some(TileData::Skin(t)), _)) if t.selected))
            })
            .flatten();
        match at {
            Some(at) => {
                run_on::<GridItemList>(cx, list, move |l, cx| l.focus_index(cx, player, at));
            }
            None => {
                let i = inter(cx, Self::button_ready(cx));
                set_focused(cx, i, false);
            }
        }
    }

    /// Ready @901 -> @755: a skin, and the step on screen
    pub fn ready(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        let Some(skin) = self.skin_data.clone() else { return };
        if !cx.view.visible_in_hierarchy(me) {
            return;
        }
        let ev = (self.player_index, skin);
        cx.emit(self, |c| &c.skin_selected_event, &ev);
    }
}

impl Controller for LPPlayerSkin {
    /// OnInitialized: the button @736 and the strip's SkinSelectedEvent @693 (a locked skin is not taken;
    /// PMSkinSelector fires only for one that is not)
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        let h = handler(cx, SK_READY);
        let b = Self::button_ready(cx);
        cx.visit::<ButtonMain, _>(b, |b, _| b.on_click.add(h));
        let h = handler(cx, SK_SELECTED);
        let s = Self::selector(cx);
        cx.visit::<PMSkinSelector, _>(s, |s, _| s.skin_selected_event.add(h));
    }

    /// UI_PM_SkinSelector PreConstruct @8539, its LocalPlaySetting true branch (@8539-9475; this instance's
    /// LocalPlaySetting is true): the four arrows not interactable, the top pair collapsed and the lower pair shown,
    /// a 24 point name, the experimental tag at (0, 275), a 400 x 80 name box.
    /// Deviation: PMSkinSelector ports the false branch only; the branch is applied here, after it (children
    /// first), until that class takes it.
    fn pre_construct(&mut self, cx: &mut Cx<'_>) {
        let s = Self::selector(cx);
        let names = ["buttonPrevious", "buttonNext", "buttonPrevious_1", "buttonNext_1"];
        for (i, n) in names.iter().enumerate() {
            let b = cx.view.tree().find_in(s, n);
            cx.visit::<InputLabelButton, _>(b, |b, cx| b.set_interactable(cx, false));
            wd(cx, b).vis = if i < 2 { Vis::Collapsed } else { Vis::SelfHitTestInvisible };
        }
        let name = cx.view.tree().find_in(s, "skinNameLabel");
        wd(cx, name).font_size = 24.0;
        let tag = cx.view.tree().find_in(s, "UI_PM_Experimental");
        wd(cx, tag).transform.translation = [0.0, 275.0];
        let bx = cx.view.tree().find_in(s, "SizeBox_0");
        let x = wd(cx, bx);
        x.w_override = 400.0;
        x.h_override = 80.0;
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        match id {
            SK_READY => self.ready(cx),
            SK_SELECTED => {
                if let Some(s) = arg.downcast_ref::<SkinInfo>() {
                    self.skin_data = Some(s.clone());
                }
            }
            _ => {}
        }
    }
}

// ---------- UI_MatchSetup_Player: a slot ----------

/// UI_MatchSetup_Player Get Selections' outputs
#[derive(Clone, Debug, Default)]
pub struct Selections {
    pub character_slug: String,
    pub skin: Option<SkinInfo>,
    pub perk_slugs: Vec<String>,
    pub ringout_slug: String,
    pub banner_slug: String,
    pub taunt_slugs: Vec<String>,
    pub username: String,
}

const S_KEY: u32 = 1;
const S_SUBMIT3: u32 = 2;
const S_CANCEL: u32 = 3;
const S_DISMISSED: u32 = 4;
const S_SKIN: u32 = 5;
const S_COS_BACK: u32 = 6;
const S_PERKS: u32 = 7;
const S_TEAM_PREV: u32 = 8;
const S_TEAM_NEXT: u32 = 9;
/// Enter's two Delays (@15871 0.1 s, @2641 the column's).
const S_ENTER_HIDE: u32 = 10;
const S_ENTER_PLAY: u32 = 11;

const STEPS: [&str; 9] = [
    "UI_LP_Player_Unavailable",
    "UI_LP_Player_Vacant",
    "UI_LP_Player_Character",
    "UI_LP_Player_Skin",
    "UI_LP_Player_SoftLocked",
    "UI_LP_Player_Cosmetics",
    "UI_LP_Player_Perks",
    "UI_LP_Player_ConfirmReady",
    "UI_LP_Player_Ready",
];

#[derive(Debug)]
pub struct MatchSetupPlayer {
    /// StateChangedEvent(Player Index, State, the time of the change): the change time is the port's own, the
    /// screen's shadow of Last State Change Time.
    pub state_changed_event: Event<(i32, i32, f64)>,
    /// OnConfirmCharacterShortcut(Player Index), TeamChangedEvent(Player Index, Team)
    pub on_confirm_character_shortcut: Event<i32>,
    pub team_changed_event: Event<(i32, i32)>,
    /// AttemptJoinSlotEvent(Player Index)
    pub attempt_join_slot_event: Event<i32>,
    /// PerksChangedEvent(Player Index): the perks step's, passed on (@18284)
    pub perks_changed_event: Event<i32>,
    /// (the port's own) Set Character's change, for the screen's shadow of the slot.
    pub character_changed_event: Event<(i32, Option<RosterEntry>)>,
    pub state: i32,
    pub previous_state: i32,
    pub last_state_change_time: f64,
    pub character: Option<RosterEntry>,
    pub skin: Option<SkinInfo>,
    pub team_index: i32,
    /// Set Ally Equipped Perks (@31511's argument), kept as well as passed to the perk widgets
    pub ally_perks: Vec<Option<Perk>>,
    context: String,
    /// the port's own timeline state: Animate Character Change (0.1 s) and Set State Height (0.45 s), < 0 = idle
    char_change_at: f64,
    height_at: f64,
}

impl MatchSetupPlayer {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(MatchSetupPlayer {
            state_changed_event: Event::default(),
            on_confirm_character_shortcut: Event::default(),
            team_changed_event: Event::default(),
            attempt_join_slot_event: Event::default(),
            perks_changed_event: Event::default(),
            character_changed_event: Event::default(),
            state: UNAVAILABLE,
            previous_state: UNAVAILABLE,
            last_state_change_time: 0.0,
            character: None,
            skin: None,
            team_index: 0,
            ally_perks: Vec::new(),
            context: String::new(),
            char_change_at: -1.0,
            height_at: -1.0,
        })
    }

    pub fn player_index(cx: &Cx<'_>) -> i32 {
        prop_f64(cx, "Player Index", 0.0) as i32
    }

    fn can_change_teams(cx: &Cx<'_>) -> bool {
        cx.view.tree().props(cx.w).get("Can Change Teams").and_then(serde_json::Value::as_bool).unwrap_or(true)
    }

    fn step(cx: &Cx<'_>, i: usize) -> WidgetId {
        find(cx, STEPS[i])
    }

    fn team_buttons(cx: &Cx<'_>) -> [WidgetId; 2] {
        [find(cx, "buttonTeamPrevious"), find(cx, "buttonTeamNext")]
    }

    /// OnModalDismissed(Modal ID) @15786: the inputSettings modal closed: Set State(State, true), the slot's step shown
    /// and focused again
    fn on_modal_dismissed(&mut self, cx: &mut Cx<'_>, id: &str) {
        // NotEqual_StriStri: no case
        if id.eq_ignore_ascii_case("inputsettings") {
            let s = self.state;
            self.set_state(cx, s, true);
        }
    }

    /// Update Context: the slot's own buttons and every state widget, with the slot's player
    pub fn update_context(&mut self, cx: &mut Cx<'_>, ctx: &str) {
        self.context = ctx.to_string();
        let player = Self::player_index(cx);
        let [tp, tn] = Self::team_buttons(cx);
        let own =
            [inter(cx, tp), inter(cx, tn), inter(cx, find(cx, "buttonMakeLeader")), inter(cx, find(cx, "buttonKick"))];
        set_interactors(cx, &own, ctx, player);
        let s: Vec<WidgetId> = (0..STEPS.len()).map(|i| Self::step(cx, i)).collect();
        cx.visit::<LPPlayerUnavailable, _>(s[0], |c, cx| c.update_context(cx, ctx, player));
        cx.visit::<LPPlayerVacant, _>(s[1], |c, cx| c.update_context(cx, ctx, player));
        cx.visit::<LPPlayerCharacter, _>(s[2], |c, cx| c.update_context(cx, ctx, player));
        cx.visit::<LPPlayerSkin, _>(s[3], |c, cx| c.update_context(cx, ctx, player));
        cx.visit::<LPPlayerSoftLocked, _>(s[4], |c, cx| c.update_context(cx, ctx, player));
        cx.visit::<LPPlayerCosmetics, _>(s[5], |c, cx| c.update_context(cx, ctx, player));
        cx.visit::<LPPlayerPerks, _>(s[6], |c, cx| c.update_context(cx, ctx, player));
        cx.visit::<LPPlayerConfirmReady, _>(s[7], |c, cx| c.update_context(cx, ctx, player));
        cx.visit::<LPPlayerReady, _>(s[8], |c, cx| c.update_context(cx, ctx, player));
    }

    /// Set State @8407: with Force or a new state
    pub fn set_state(&mut self, cx: &mut Cx<'_>, s: i32, force: bool) {
        if !force && s == self.state {
            return;
        }
        // @8927: Last State Change Time only on a new state (a forced call keeps it)
        if s != self.state {
            self.last_state_change_time = cx.now();
        }
        self.previous_state = self.state;
        self.state = s;
        // Show State Widget @15002 (SetActiveWidgetAndFocus: the switcher's child of the state), then Update Appearance
        let sc = find(cx, "stateContainer");
        wd(cx, sc).active = s;
        self.update_appearance(cx);
        let ch = self.character.clone();
        let skin = self.skin.clone();
        let step = |cx: &Cx<'_>, i: usize| Self::step(cx, i);
        match s {
            UNAVAILABLE | VACANT | INVITE => {
                self.set_character(cx, None);
                self.set_skin(cx, None);
            }
            CHARACTER => {
                let w = step(cx, 2);
                cx.visit::<LPPlayerCharacter, _>(w, |c, cx| c.set_character(cx, ch.as_ref()));
                self.set_skin(cx, None);
            }
            SKIN => {
                let w = step(cx, 3);
                cx.visit::<LPPlayerSkin, _>(w, |c, cx| {
                    c.set_character(cx, ch.as_ref());
                    c.focus(cx);
                });
            }
            SOFT_LOCKED => {
                let w = step(cx, 4);
                cx.visit::<LPPlayerSoftLocked, _>(w, |c, cx| c.set_data(cx, ch.as_ref(), skin.as_ref()));
            }
            COSMETICS => {
                // @9724
                let w = step(cx, 5);
                cx.visit::<LPPlayerCosmetics, _>(w, |c, cx| {
                    c.set_character(cx, ch.as_ref());
                    c.focus(cx);
                });
            }
            PERKS => {
                // @9642
                let w = step(cx, 6);
                cx.visit::<LPPlayerPerks, _>(w, |c, cx| {
                    c.set_character(cx, ch.as_ref());
                    c.focus(cx);
                });
            }
            CONFIRM_READY => {
                // @10064
                let perks = self.get_perks(cx);
                let w = step(cx, 7);
                cx.visit::<LPPlayerConfirmReady, _>(w, |c, cx| {
                    c.set_data(cx, ch.as_ref(), skin.as_ref(), &perks);
                    c.reset_name(cx);
                    c.focus(cx);
                });
            }
            READY => {
                // @10232
                let perks = self.get_perks(cx);
                let w = step(cx, 8);
                cx.visit::<LPPlayerReady, _>(w, |c, cx| c.set_data(cx, ch.as_ref(), skin.as_ref(), &perks));
            }
            _ => {}
        }
        self.hold_slot_pictures(cx);
        // Set State Height @16708
        self.height_at = cx.now();
        self.apply_height(cx, 0.0);
        let ev = (Self::player_index(cx), s, self.last_state_change_time);
        cx.emit(self, |c| &c.state_changed_event, &ev);
        let me = cx.w;
        cx.view.play(me, "StateChangeAnim", false, 2.0);
    }

    /// Last State Time Check(Time): more than Time since the last state change
    pub fn last_state_time_check(&self, cx: &Cx<'_>, t: f64) -> bool {
        cx.now() - self.last_state_change_time > t
    }

    /// Set Ally Equipped Perks: UI_LP_Player_Perks' UI_Perks_Equipper, then UI_LP_Player_Ready's and
    /// UI_LP_Player_ConfirmReady's UI_Perks_Loadout, SetAllyEquipped(Perks).
    pub fn set_ally_equipped_perks(&mut self, cx: &mut Cx<'_>, perks: Vec<Option<Perk>>) {
        let ids: Vec<String> = perks.iter().flatten().map(|p| p.id.clone()).collect();
        self.ally_perks = perks;
        let eq = cx.view.tree().find_in(Self::step(cx, 6), "UI_Perks_Equipper");
        let l = ids.clone();
        run_on::<PerksEquipper>(cx, eq, move |e, cx| e.set_ally_equipped(cx, &l));
        for step in [8, 7] {
            let lo = cx.view.tree().find_in(Self::step(cx, step), "UI_Perks_Loadout");
            let l = ids.clone();
            run_on::<PerksLoadout>(cx, lo, move |lo, cx| lo.set_ally_equipped(cx, &l));
        }
    }

    /// Get Perks: the perks step's
    pub fn get_perks(&self, cx: &mut Cx<'_>) -> Vec<Option<Perk>> {
        let w = Self::step(cx, 6);
        cx.visit::<LPPlayerPerks, _>(w, |p, cx| p.get_perks(cx)).unwrap_or_else(|| vec![None; 4])
    }

    /// Get Selections @0-824: what UI_LocalPlay's Save All Settings writes (the character's slug in states 3-9, else
    /// ""; the skin; the perks' slugs; the cosmetics step's slugs; the name row's glyphs). The name is the row's even
    /// for a slot that never reached the confirm step: its five "A"s (UI_GlyphEntry's first glyph), as the build has
    /// it.
    /// Unverified: the "A"s are from the live game.
    pub fn get_selections(&self, cx: &mut Cx<'_>) -> Selections {
        let cw = Self::step(cx, 5);
        let cos = cx.visit::<LPPlayerCosmetics, _>(cw, |c, cx| c.get_equipped_slugs(cx)).unwrap_or_default();
        let perks = self.get_perks(cx);
        let rw = Self::step(cx, 7);
        let glyphs = cx.view.tree().find_in(rw, "UI_GlyphEntries");
        let username = cx.visit::<GlyphEntries, _>(glyphs, |g, _| g.get_glyphs()).unwrap_or_default();
        Selections {
            character_slug: match &self.character {
                Some(c) if (CHARACTER..=READY).contains(&self.state) => c.slug.clone(),
                _ => String::new(),
            },
            skin: self.skin.clone(),
            perk_slugs: perk_slugs_of(&perks),
            ringout_slug: cos.ringout,
            banner_slug: cos.banner,
            taunt_slugs: cos.taunts,
            username,
        }
    }

    /// (the port's own) the slot's pictures past the soft-locked step, let go below it
    fn hold_slot_pictures(&self, cx: &mut Cx<'_>) {
        let id = pictures_local_slot(Self::player_index(cx));
        if self.state < COSMETICS {
            cx.view.release_pictures(&id);
            return;
        }
        let mut names: Vec<String> = self.skin.iter().filter_map(|s| s.local_play_portrait.clone()).collect();
        names.extend(perk_pictures(cx.view, self.character.as_ref().and_then(|c| c.fighter.as_deref())));
        cx.view.hold_pictures(&id, names.iter().map(String::as_str));
    }

    pub fn release_pictures(&self, cx: &mut Cx<'_>) {
        let id = pictures_local_slot(Self::player_index(cx));
        cx.view.release_pictures(&id);
    }

    /// the cosmetics step's CosmeticsStepBackEvent @17917 -> @6589: not unavailable, no dialog, Local Play or the
    /// custom game the latest modal, 0.1 s since the last change; the skin step
    fn cosmetics_step_back(&mut self, cx: &mut Cx<'_>) {
        if self.state == UNAVAILABLE || Manager::is_dialog_active(cx.view) {
            return;
        }
        if !self.modal_check(cx) || !self.last_state_time_check(cx, 0.1) {
            return;
        }
        self.set_state(cx, SKIN, false);
    }

    /// IsModalActive? and the latest modal localPlay or customGame (a screen with no modal passes, @5123)
    fn modal_check(&self, cx: &Cx<'_>) -> bool {
        if !Manager::is_modal_active(cx.view) {
            return true;
        }
        let id = Manager::latest_modal_id(cx.view);
        id == "localPlay" || id == "customGame"
    }

    /// Set Character @11015: the character step, Update Appearance, Animate Character Change
    pub fn set_character(&mut self, cx: &mut Cx<'_>, c: Option<&RosterEntry>) {
        self.character = c.cloned();
        let w = Self::step(cx, 2);
        cx.visit::<LPPlayerCharacter, _>(w, |s, cx| s.set_character(cx, c));
        self.update_appearance(cx);
        self.char_change_at = cx.now();
        self.apply_char_change(cx, 0.0);
        let ev = (Self::player_index(cx), self.character.clone());
        cx.emit(self, |c| &c.character_changed_event, &ev);
    }

    /// Selected Character @16387: a slug other than the saved one is saved (Set-LocalPlay-CharacterForPlayer @16612),
    /// and the perks (4 empty strings, @16328), the skin (null, @16212) and taunts 0..3 ("", @5826 loop) are reset
    pub fn selected_character(&mut self, cx: &mut Cx<'_>, c: &RosterEntry) {
        let i = usize::try_from(Self::player_index(cx)).unwrap_or(0).min(3);
        let p = &mut cx.prefs.local_play.players[i];
        if p.character_slug == c.slug {
            return;
        }
        p.character_slug = c.slug.clone();
        p.perk_slugs = Default::default();
        p.skin_slug.clear();
        p.skin_reference.clear();
        p.taunts = Default::default();
        self.update_appearance(cx);
    }

    /// Set Skin @14030
    pub fn set_skin(&mut self, cx: &mut Cx<'_>, s: Option<SkinInfo>) {
        self.skin = s;
        self.update_appearance(cx);
    }

    /// Set Team Index @15341 / Increment Team: Update Appearance and TeamChangedEvent
    pub fn set_team_index(&mut self, cx: &mut Cx<'_>, t: i32) {
        self.team_index = t;
        self.update_appearance(cx);
        let ev = (Self::player_index(cx), t);
        cx.emit(self, |c| &c.team_changed_event, &ev);
    }

    /// Increment Team @15373: WrapInt(Team Index, Increment, 0, TEAM_MAX[style]) (UI_Functions WrapInt: below 0 -> the
    /// maximum, above it -> 0; `team_max`)
    fn increment_team(&mut self, cx: &mut Cx<'_>, dir: i32) {
        let max = team_max(cx);
        let t = self.team_index + dir;
        self.set_team_index(
            cx,
            if t < 0 {
                max
            } else if t > max {
                0
            } else {
                t
            },
        );
    }

    /// OnKeyPressed @17039: any key of this slot's local player while the slot is Unavailable or Vacant asks to join
    /// (the key itself is not read)
    fn on_key_pressed(&mut self, cx: &mut Cx<'_>, player: i32) {
        if player == Self::player_index(cx) && (self.state == UNAVAILABLE || self.state == VACANT) {
            cx.emit(self, |c| &c.attempt_join_slot_event, &player);
        }
    }

    /// Join Slot @17201 (not Xbox: no sign-in) -> @6260: nothing when Unavailable, while a dialog is up, or under a
    /// latest modal other than localPlay / customGame; a Vacant slot goes to the character step (@6242)
    pub fn join_slot(&mut self, cx: &mut Cx<'_>, player: i32) {
        if player != Self::player_index(cx) || self.state == UNAVAILABLE {
            return;
        }
        if Manager::is_dialog_active(cx.view) {
            return;
        }
        if Manager::is_modal_active(cx.view) {
            let id = Manager::latest_modal_id(cx.view);
            if id != "localPlay" && id != "customGame" {
                return;
            }
        }
        if self.state == VACANT {
            self.set_state(cx, CHARACTER, false);
        }
    }

    /// Set Unavailable(Is Unavailable, Reason) @15926
    pub fn set_unavailable(&mut self, cx: &mut Cx<'_>, unavailable: bool, reason: &str) {
        if unavailable {
            self.set_state(cx, UNAVAILABLE, false);
            let w = Self::step(cx, 0);
            cx.visit::<LPPlayerUnavailable, _>(w, |u, cx| u.set_unavailable_text(cx, reason));
        } else {
            self.set_state(cx, VACANT, false);
        }
    }

    /// Handle Match Settings @15326: Update Team Button Visibility
    pub fn handle_match_settings(&mut self, cx: &mut Cx<'_>) {
        self.update_team_button_visibility(cx);
    }

    /// Update Team Button Visibility: the arrows with teams (style 1) in the character and skin steps
    fn update_team_button_visibility(&self, cx: &mut Cx<'_>) {
        let on = style_of(cx) == 1 && (self.state == CHARACTER || self.state == SKIN) && Self::can_change_teams(cx);
        for b in Self::team_buttons(cx) {
            wd(cx, b).vis = if on { Vis::SelfHitTestInvisible } else { Vis::Hidden };
        }
    }

    /// Get Header Text: "{username}: Team {team}" for styles 0-2 (Get Username: Use Usernames is false, so
    /// GetLocalPlayUsername's PlayerNumberShort "P{player}"). (the port's own) Then the player's keyboard while
    /// players play on more than one (`keyboard_number`).
    fn header_text(&self, cx: &Cx<'_>) -> String {
        if style_of(cx) > 2 {
            return String::new();
        }
        let p = Self::player_index(cx);
        let head = format!("P{}: Team {}", p + 1, self.team_index + 1);
        match usize::try_from(p).ok().and_then(keyboard_number) {
            Some(n) => format!("{head}   {}", custom_text::keyboard(n)),
            None => head,
        }
    }

    /// (the port's own) The header's text again: a keyboard took or left a player (`LocalPlay::timers`).
    pub fn refresh_header(&mut self, cx: &mut Cx<'_>) {
        let text = self.header_text(cx);
        let hl = find(cx, "headerLabel");
        wd(cx, hl).text = text;
    }

    /// Update Appearance @11108
    pub fn update_appearance(&mut self, cx: &mut Cx<'_>) {
        let team = team_color(cx, self.team_index);
        let s = self.state;
        let header_bg = find(cx, "headerBG");
        wd(cx, header_bg).color = team;
        let cbg = find(cx, "characterBG");
        wd(cx, cbg).color = lerp(team, CLEAR, if s == SOFT_LOCKED || s == READY { 0.65 } else { 0.8 });
        let cfg = find(cx, "characterFG");
        wd(cx, cfg).color = FG;
        let text = self.header_text(cx);
        let hl = find(cx, "headerLabel");
        wd(cx, hl).text = text;
        self.update_team_button_visibility(cx);
        let can = Self::can_change_teams(cx);
        let ph = find(cx, "panelHeader");
        wd(cx, ph).vis = if ((s == VACANT || s == INVITE) && can) || s == UNAVAILABLE {
            Vis::Collapsed
        } else {
            Vis::SelfHitTestInvisible
        };
        let li = find(cx, "leaderIndicator");
        wd(cx, li).vis = Vis::Collapsed; // (Is Leader is never set on this screen)
        // no account: the switcher shows the thumbnail (@12896)
        let sw = find(cx, "CharacterOrProfile");
        wd(cx, sw).active = 0;
        let thumb = find(cx, "characterThumbnail");
        wd(cx, thumb).vis = if [CHARACTER, SOFT_LOCKED, COSMETICS, CONFIRM_READY, READY].contains(&s) {
            Vis::SelfHitTestInvisible
        } else {
            Vis::Hidden
        };
        self.update_thumbnail(cx, thumb);
    }

    /// @13566-14025 and the load callbacks @3133 / @6918: with a skin, in the character to soft-locked steps, the
    /// skin's VariantIconMaterial; without one the default skin's, as a dynamic instance with TopLeft_X 0 and
    /// BottomRight_X 1; then characterFG's OneCoord 0.9 and ZeroCoord 0.15. In 6-9 (@3878, @4043) the skin's
    /// VariantLocalPlayPortraitMaterial, then OneCoord 0.75 and ZeroCoord 0.15.
    /// Unverified: the port's own: a fighter the port does not have has no skins, and its slot keeps the last
    /// picture; so does a skin with no portrait (two in the build).
    fn update_thumbnail(&self, cx: &mut Cx<'_>, thumb: WidgetId) {
        use crate::slate::Mid;
        let Some(c) = &self.character else { return };
        let Some(f) = c.fighter.as_ref().and_then(|f| cx.view.fighters().get(f)) else { return };
        let default_icon =
            f.skins.iter().find(|x| x.is_default).map_or_else(|| f.skin.icon.clone(), |x| x.icon.clone());
        let bundle = cx.view.bundle.clone();
        let fg = find(cx, "characterFG");
        let set_fg = |cx: &mut Cx<'_>, one: f32| {
            let tex = wd(cx, fg).tex.clone();
            let x = wd(cx, fg);
            if x.mid.is_none() {
                x.mid = tex.as_deref().filter(|t| bundle.has_material(t)).map(Mid::of);
            }
            if let Some(m) = &mut x.mid {
                m.set_scalar("OneCoord", one);
                m.set_scalar("ZeroCoord", 0.15);
            }
        };
        if let Some(skin) = &self.skin
            && self.state >= COSMETICS
        {
            let Some(lp) = skin.local_play_portrait.clone() else { return };
            let t = wd(cx, thumb);
            if t.tex.as_deref() != Some(lp.as_str()) {
                t.tex = Some(lp);
                t.mid = None;
            }
            set_fg(cx, 0.75);
            return;
        }
        match &self.skin {
            Some(skin) if (CHARACTER..=SOFT_LOCKED).contains(&self.state) => {
                let t = wd(cx, thumb);
                if t.tex.as_deref() != Some(skin.icon.as_str()) {
                    t.tex = Some(skin.icon.clone());
                    t.mid = None;
                }
            }
            None => {
                let t = wd(cx, thumb);
                // (the icon is the bundle's material name: its instance is of the object path)
                let path = bundle.material_path(&default_icon).unwrap_or(&default_icon).to_string();
                if t.tex.as_deref() != Some(path.as_str()) || (t.mid.is_none() && bundle.has_material(&path)) {
                    t.tex = Some(path.clone());
                    t.mid = bundle.has_material(&path).then(|| {
                        let mut m = Mid::of(&path);
                        m.set_scalar("TopLeft_X", 0.0);
                        m.set_scalar("BottomRight_X", 1.0);
                        m
                    });
                }
            }
            Some(_) => return,
        }
        set_fg(cx, 0.9);
    }

    fn apply_char_change(&mut self, cx: &mut Cx<'_>, t: f64) {
        let team = team_color(cx, self.team_index);
        let thumb = find(cx, "characterThumbnail");
        wd(cx, thumb).color = if t >= 1.0 { WHITE } else { lerp(team, WHITE, t) };
        let bg = find(cx, "background");
        let s = if t >= 1.0 { 1.0 } else { 1.05 + (1.0 - 1.05) * t };
        wd(cx, bg).transform.scale = [s, s];
        if t >= 1.0 {
            self.char_change_at = -1.0;
        }
    }

    fn height_of(&self, cx: &Cx<'_>, s: i32) -> f64 {
        if s == SOFT_LOCKED {
            prop_f64(cx, "SmallHeight", 490.0)
        } else if s >= COSMETICS {
            prop_f64(cx, "FullHeight", 1200.0)
        } else {
            prop_f64(cx, "MidHeight", 560.0)
        }
    }

    fn apply_height(&mut self, cx: &mut Cx<'_>, t: f64) {
        let h = ease_out(self.height_of(cx, self.previous_state), self.height_of(cx, self.state), t, 6.0);
        let b = find(cx, "SizeBox_1");
        wd(cx, b).h_override = h;
        if t >= 1.0 {
            self.height_at = -1.0;
        }
    }

    /// Step Back @10962 -> @4853: no dialog, Local Play the latest modal, 0.1 s since the last change
    fn step_back(&mut self, cx: &mut Cx<'_>, player: i32) {
        if player != Self::player_index(cx) || Manager::is_dialog_active(cx.view) {
            return;
        }
        let id = Manager::latest_modal_id(cx.view);
        if id != "localPlay" && id != "customGame" {
            return;
        }
        if !self.last_state_time_check(cx, 0.1) {
            return;
        }
        match self.state {
            CHARACTER => {
                if Self::player_index(cx) != 0 {
                    self.set_state(cx, VACANT, false);
                }
            }
            SKIN => self.set_state(cx, CHARACTER, false),
            SOFT_LOCKED => self.set_state(cx, SKIN, false),
            PERKS => self.set_state(cx, COSMETICS, false),
            CONFIRM_READY => self.set_state(cx, PERKS, false),
            READY => {
                // only while waiting for the others (Ready.Is Waiting)
                let w = Self::step(cx, 8);
                if cx.visit::<LPPlayerReady, _>(w, |r, _| r.is_waiting).unwrap_or(false) {
                    self.set_state(cx, CONFIRM_READY, false);
                }
            }
            _ => {}
        }
    }

    /// Step Forward @14088 -> @5014: not unavailable, no dialog, Local Play or the custom game the latest modal, 0.1 s
    /// since the last change (@5014-5269: the key that joined the slot steps no further); the character step's
    /// shortcut, the skin step's, cosmetics step's and confirm step's Ready
    fn step_forward(&mut self, cx: &mut Cx<'_>, player: i32) {
        let me = cx.w;
        if player != Self::player_index(cx) || !cx.view.visible_in_hierarchy(me) {
            return;
        }
        if self.state == UNAVAILABLE || Manager::is_dialog_active(cx.view) {
            return;
        }
        if !self.modal_check(cx) || !self.last_state_time_check(cx, 0.1) {
            return;
        }
        match self.state {
            CHARACTER => cx.emit(self, |c| &c.on_confirm_character_shortcut, &player),
            SKIN => {
                let w = Self::step(cx, 3);
                cx.visit::<LPPlayerSkin, _>(w, |s, cx| s.ready(cx));
            }
            COSMETICS => {
                let w = Self::step(cx, 5);
                cx.visit::<LPPlayerCosmetics, _>(w, |s, cx| s.ready(cx));
            }
            CONFIRM_READY => {
                let w = Self::step(cx, 7);
                cx.visit::<LPPlayerConfirmReady, _>(w, |s, cx| s.ready(cx));
            }
            _ => {}
        }
    }
}

impl Controller for MatchSetupPlayer {
    /// OnInitialized -> Event Bindings: the manager's OnKeyInput (OnKeyPressed @10506), OnSubmit3 (Step Forward) and
    /// OnCancelWithinModal (Step Back); the skin step's SkinSelectedEvent (Set Skin @14064), the cosmetics step's
    /// CosmeticsStepBackEvent (@17917 -> @6589), the perks step's PerksChangedEvent (@18284). Its CosmeticsDoneEvent
    /// (@15253), PerksReadyEvent (@14297) and ReadyEvent (@15870) do nothing here: UI_LocalPlay binds them. The
    /// manager's ModalDismissedEvent -> OnModalDismissed (@10395). Not bound: OnUIPrefsChanged.
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        self.state = state_of(&prop_str(cx, "State"));
        let (k, s3, c, d) =
            (handler(cx, S_KEY), handler(cx, S_SUBMIT3), handler(cx, S_CANCEL), handler(cx, S_DISMISSED));
        let m = &mut cx.view.manager;
        m.on_key_input.add(k);
        m.on_submit3.add(s3);
        m.on_cancel_within_modal.add(c);
        m.modal_dismissed.add(d);
        let h = handler(cx, S_SKIN);
        let w = Self::step(cx, 3);
        cx.visit::<LPPlayerSkin, _>(w, |s, _| s.skin_selected_event.add(h));
        let h = handler(cx, S_COS_BACK);
        let w = Self::step(cx, 5);
        cx.visit::<LPPlayerCosmetics, _>(w, |s, _| s.cosmetics_step_back_event.add(h));
        let h = handler(cx, S_PERKS);
        let w = Self::step(cx, 6);
        cx.visit::<LPPlayerPerks, _>(w, |s, _| s.perks_changed_event.add(h));
        for (n, id) in [(0, S_TEAM_PREV), (1, S_TEAM_NEXT)] {
            let h = handler(cx, id);
            let b = Self::team_buttons(cx)[n];
            cx.visit::<IconButton, _>(b, |b, _| b.on_click.add(h));
        }
        // Enter @10380 -> @15871: Delay 0.1
        cx.view.delay(0.1, handler(cx, S_ENTER_HIDE));
    }

    /// Enter's Delays: @2477 rootContainer's render opacity 0, then Delay((the grid slot's Column + 1) x 0.15)
    /// @2514-2641 (the column UI_LocalPlay's match settings gave the slot by then); @2429 PlayAnimation(EnterAnim)
    /// (rootContainer's render transform and opacity, 0.3 s, no restore).
    fn resume(&mut self, cx: &mut Cx<'_>, id: u32) {
        match id {
            S_ENTER_HIDE => {
                let root = find(cx, "rootContainer");
                wd(cx, root).opacity = 0.0;
                let col = cx.view.tree().widget(cx.w).col;
                cx.view.delay(f64::from(col + 1) * 0.15, handler(cx, S_ENTER_PLAY));
            }
            S_ENTER_PLAY => cx.view.play(cx.w, "EnterAnim", false, 1.0),
            _ => {}
        }
    }

    fn destruct(&mut self, cx: &mut Cx<'_>) {
        let (k, s3, c, d) =
            (handler(cx, S_KEY), handler(cx, S_SUBMIT3), handler(cx, S_CANCEL), handler(cx, S_DISMISSED));
        let m = &mut cx.view.manager;
        m.on_key_input.remove(k);
        m.on_submit3.remove(s3);
        m.on_cancel_within_modal.remove(c);
        m.modal_dismissed.remove(d);
    }

    /// PreConstruct @8176: Set State(State, true); the leader and kick buttons by Use Leader / Allow Kicking (both
    /// false here); Set Player Index
    fn pre_construct(&mut self, cx: &mut Cx<'_>) {
        let s = self.state;
        self.set_state(cx, s, true);
        let (ml, kick) = (find(cx, "buttonMakeLeader"), find(cx, "buttonKick"));
        wd(cx, ml).vis = if prop_bool(cx, "Use Leader") { Vis::Visible } else { Vis::Collapsed };
        wd(cx, kick).vis = if prop_bool(cx, "Allow Kicking") { Vis::Visible } else { Vis::Collapsed };
        let ctx = self.context.clone();
        self.update_context(cx, &ctx);
    }

    /// Animate Character Change @14857 -> @7270 (0.1 s, real time): the thumbnail's colour from the team's to white,
    /// the background's scale from 1.05 to 1; Set State Height @1486 (0.45 s, Ease EaseOut exponent 6) from the
    /// previous state's height to this one's
    fn timers(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        let now = cx.now();
        if self.char_change_at >= 0.0 {
            self.apply_char_change(cx, ((now - self.char_change_at) / 0.1).min(1.0));
        }
        if self.height_at >= 0.0 {
            self.apply_height(cx, ((now - self.height_at) / 0.45).min(1.0));
        }
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        match id {
            S_KEY => {
                if let Some((p, _)) = arg.downcast_ref::<(i32, String)>() {
                    self.on_key_pressed(cx, *p);
                }
            }
            S_SUBMIT3 => {
                if let Some(&p) = arg.downcast_ref::<i32>() {
                    self.step_forward(cx, p);
                }
            }
            S_CANCEL => {
                if let Some(&p) = arg.downcast_ref::<i32>() {
                    self.step_back(cx, p);
                }
            }
            S_DISMISSED => {
                if let Some(m) = arg.downcast_ref::<String>() {
                    self.on_modal_dismissed(cx, m);
                }
            }
            S_SKIN => {
                if let Some((_, s)) = arg.downcast_ref::<(i32, SkinInfo)>() {
                    self.set_skin(cx, Some(s.clone()));
                }
            }
            S_COS_BACK => self.cosmetics_step_back(cx),
            S_PERKS => {
                let p = Self::player_index(cx);
                cx.emit(self, |c| &c.perks_changed_event, &p);
            }
            S_TEAM_PREV => self.increment_team(cx, -1),
            S_TEAM_NEXT => self.increment_team(cx, 1),
            _ => {}
        }
    }
}

// ---------- UI_LocalPlay ----------
mod beta_text;
mod lobby;
mod paint;
pub(crate) use paint::LobbyLayout;
mod picker;

const L_STATE: u32 = 1;
const L_DONE: u32 = 2;
const L_DISMISSED: u32 = 3;
const L_MAPS: u32 = 4;
const L_EXIT: u32 = 5;
const L_BEGIN_FADE: u32 = 6;
const L_BEGIN_SAVE: u32 = 7;

#[derive(Debug, Default)]
pub struct LocalPlay {
    base: ModalBase,
    board: lobby::Board,
    paint: paint::Paint,
    editor: Option<(usize, i32)>,
    closing_editor: bool,
    pending: Option<Box<crate::menu::local_play_match::LocalPlayStart>>,
    config: (u8, u8),
    sounds: [Option<String>; 2],
    hovered: [Option<lobby::Action>; 4],
}

impl LocalPlay {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(Self::default())
    }
    fn slot_w(cx: &Cx<'_>, i: usize) -> WidgetId {
        find(cx, &format!("UI_LP_Player{i}"))
    }

    fn init(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        let h = |id| Handler { owner: me, id };
        for i in 0..4 {
            let slot = Self::slot_w(cx, i);
            cx.visit::<MatchSetupPlayer, _>(slot, |s, _| s.state_changed_event.add(h(L_STATE)));
            let cs = cx.view.tree().find_in(slot, "UI_LP_Player_Cosmetics");
            cx.visit::<LPPlayerCosmetics, _>(cs, |s, _| s.cosmetics_done_event.add(h(L_DONE)));
            let pk = cx.view.tree().find_in(slot, "UI_LP_Player_Perks");
            cx.visit::<LPPlayerPerks, _>(pk, |s, _| s.perks_ready_event.add(h(L_DONE)));
            let cf = cx.view.tree().find_in(slot, "UI_LP_Player_ConfirmReady");
            cx.visit::<LPPlayerConfirmReady, _>(cf, |s, _| s.ready_event.add(h(L_DONE)));
        }
        cx.view.manager.modal_dismissed.add(h(L_DISMISSED));
    }
    fn remove_bindings(&mut self, cx: &mut Cx<'_>) {
        let h = handler(cx, L_DISMISSED);
        cx.view.manager.modal_dismissed.remove(h);
        listen_pads(false);
    }

    /// The original panels are optional editors. Only the owner has a focusable panel.
    fn open_editor(&mut self, cx: &mut Cx<'_>, id: usize, i: usize, step: i32) {
        let seat = &self.board.seats[i];
        let Some(fighter) = seat.fighter else { return };
        let c = cx.view.local_roster()[fighter].clone();
        let skin = seat.skin.clone();
        let team = seat.team;
        let ally = self
            .board
            .seats
            .iter()
            .enumerate()
            .find(|(j, s)| style_of(cx) == 1 && *j != i && s.team == team && s.locked)
            .map(|(_, s)| super::local_play_steps::perk_data_from_slugs(cx.view, &s.perks))
            .unwrap_or_default();
        seat.write(cx, id);
        cx.view.local_editor = true;
        self.editor = Some((id, step));
        let w = Self::slot_w(cx, id);
        self.paint.edit(cx, w, id, step);
        self.paint.draw(cx, &self.board);
        cx.visit::<MatchSetupPlayer, _>(w, |p, cx| {
            p.set_team_index(cx, i32::from(team));
            p.set_character(cx, Some(&c));
            p.set_skin(cx, skin);
            p.set_ally_equipped_perks(cx, ally);
            p.set_state(cx, step, true);
            let name = step == CONFIRM_READY;
            let panel = MatchSetupPlayer::step(cx, if name { 7 } else { 5 });
            paint::editor::arrange(cx, w, panel, name);
            let done = cx.view.tree().find_in(panel, if name { "buttonReady" } else { "UI_ButtonMain" });
            let label = cx.view.game_text(beta_text::DONE).to_owned();
            cx.visit::<ButtonMain, _>(done, |b, cx| b.set_label(cx, &label));
        });
    }

    fn finish_editor(&mut self, cx: &mut Cx<'_>) {
        self.closing_editor = false;
        let Some((id, step)) = self.editor.take() else { return };
        let slot = Self::slot_w(cx, id);
        if let Some(i) = self.board.index(id)
            && let Some(s) = cx.visit::<MatchSetupPlayer, _>(slot, |p, cx| p.get_selections(cx))
        {
            let p = &mut cx.prefs.local_play.players[id];
            match step {
                PERKS => {
                    p.perk_slugs = std::array::from_fn(|j| s.perk_slugs.get(j).cloned().unwrap_or_default());
                    self.board.seats[i].perks.clone_from(&p.perk_slugs);
                }
                COSMETICS => {
                    p.ringout_slug = s.ringout_slug;
                    p.banner_slug = s.banner_slug;
                    p.taunts = std::array::from_fn(|j| s.taunt_slugs.get(j).cloned().unwrap_or_default());
                }
                _ => self.board.seats[i].name.clone_from(&p.username),
            }
        }
        Manager::unfocus_all(cx, id as i32);
        let grid = find(cx, "playersGrid");
        cx.view.tree_mut().add(grid, slot);
        self.paint.close_editor(cx);
        cx.view.local_editor = false;
    }

    fn teams_line(&self, cx: &Cx<'_>) -> String {
        let n = cx.prefs.local_play.team_count().min(4);
        self.board.counts()[..n].iter().map(usize::to_string).collect::<Vec<_>>().join(" vs ")
    }

    /// Set State(2) @8782: ShowModal-Generic(UI_LAB_MapSelector, "mapSelector"); SelectedRotation {6,5,7,12}[style]
    /// (@9185: CustomSolos, CustomDuos, CustomFreeForAll, Default; read on the online path only); forced offline (the
    /// port's, as everywhere) the soft maps are Get Offline Soft Maps(LocalPlay true) @275; Init(SoftMaps,
    /// MapSlugsToData(Maps, Get-LocalPlay-Maps), {2,4,4,0}[style], true, true) @724: the saved maps selected, the
    /// player count label, multi select, no dismiss at Accept (LabMapSelector.init); then MultiSelectedEvent ->
    /// OnMapsSelected @865, CanceledEvent -> OnMapSelectionCanceled @929. The maps outside the style's rotation are
    /// closed and a saved pick of them not ticked (IsMapAvailable?, `Bundle::map_fits`), as on the connected path.
    /// (the port's own big matches) A match of more than four seats closes the maps whose stage has no start for each
    /// (`local_map_plays`), the maps its start would pass over.
    /// Deviation: forced offline the build makes every map available, and a Free For All on a 1 vs 1 map loses
    /// players 3 and 4 off its edges.
    /// Deviation: the port's stage select screen stands in for UI_LAB_MapSelector, the picked stage drawn behind it;
    /// its Start button is the build's Accept and its Back the build's cancel.
    fn show_map_selector(&mut self, cx: &mut Cx<'_>) {
        let prefs = &cx.prefs.local_play;
        let ids = self.board.humans();
        let big = crate::menu::local_play_match::lineup_seats(prefs, &ids) > mvs_settings::LOCAL_PLAY_PADS;
        let soft = if big { cx.view.multiplayer_maps() } else { cx.view.offline_maps_local().to_vec() };
        let plays = |n: &&String| crate::menu::local_play_match::lineup_map_plays(&cx.view.bundle, prefs, &ids, n);
        let closed = soft.iter().filter(|n| !plays(n)).cloned().collect();
        // MapSlugsToData: the soft maps whose slug was saved
        let saved: indexmap::IndexSet<_> = cx.prefs.local_play.maps.iter().collect();
        let selected: Vec<String> =
            soft.iter().filter(|n| cx.view.map(n).is_some_and(|m| saved.contains(&m.data.slug))).cloned().collect();
        let spec = StageSpec {
            maps: soft,
            big,
            closed,
            picked: selected,
            multi: true,
            max_picks: None,
            accept: Some(custom_text::START_WORD),
            stay_open: true,
            rules: if style_of(cx) == 1 { self.teams_line(cx) } else { custom_text::RULES_FFA.to_string() },
            backdrop: true,
            weather: true,
        };
        let h1 = handler(cx, L_MAPS);
        let Some(w) = stage_select::open(cx, spec) else { return };
        cx.visit::<StageSelect, _>(w, |m, _| {
            m.accepted_event.add(h1);
        });
    }
    /// Begin Match @28801, with every slot Ready: Remove Bindings, then two Delays from the same moment (the
    /// sequence @28864-28944): 0.1 s -> @2961 Transition UIManager("", type 0, delay 0, force false, instant false,
    /// levelOptions alias): the fade to black that stays black (an empty nextLevel opens and dismisses nothing);
    /// 1.25 s -> @2631 Save All Settings, RequestDismiss("", false), RemoveFromParent, BPI_RemoveMainMenu,
    /// BPI_LocalPlayBegin.
    fn begin_match(&mut self, cx: &mut Cx<'_>) {
        if self.pending.is_some() {
            return;
        }
        let devices = local_player_devices();
        let r = cx.view.manager.random();
        let Some(start) = begin_local_lineup(cx.view, cx.prefs, &devices, &self.board.humans(), &mut || r) else {
            Manager::dismiss_modal(cx, "mapSelector");
            return;
        };
        self.pending = Some(Box::new(start));
        self.remove_bindings(cx);
        let me = cx.w;
        cx.view.delay(0.1, Handler { owner: me, id: L_BEGIN_FADE });
        cx.view.delay(1.25, Handler { owner: me, id: L_BEGIN_SAVE });
    }

    /// BPI_LocalPlayBegin (PGI @35771): AddToHomescreenQueue(14), BPI_SetIsLocalPlay(true), "Local Play Begin Match":
    /// LocalPlayFacilitator.BeginMatch, whose map load ends in Transition(level, type 2
    /// InToCountdown, levelOptions alias) @3275.
    /// Deviation: type 2 (from black, UI_Countdown_C added at ZOrder 4000, a 0.3 s fade 1 -> 0, then OpenLevel(level,
    /// "game=" + alias)) is not ported (`Manager::transition` refuses it): a type 3 (Black) with a 0.3 s delay stands
    /// in, the fader black until the level opens at its end (complete_transition: DismissAllModals, then the level),
    /// with no countdown widget over a fade; whether UI_Countdown_C outlives the OpenLevel is open (the match's own
    /// countdown card is the program's).
    fn local_play_begin(&mut self, cx: &mut Cx<'_>) {
        cx.view.session.add_to_homescreen_queue(HOMESCREEN_LOCAL_PLAY, false);
        cx.view.session.set_is_local_play(true);
        let Some(start) = self.pending.take() else { return };
        let next = if start.level.is_empty() { start.map.clone() } else { start.level.clone() };
        let alias = start.alias;
        // OnLoad @1877: the match for the program when the level is up
        cx.view.session.started = Some(start);
        Manager::transition(
            cx,
            TransitionParams {
                next_level: next,
                kind: 3,
                delay: 0.3,
                force: false,
                instant: false,
                level_options: format!("game={alias}"),
            },
        );
    }
    fn show_match_settings(&mut self, cx: &mut Cx<'_>) {
        if self.pending.is_some()
            || Manager::is_dialog_active(cx.view)
            || cx.view.manager.get_modal("localPlayMatchSettings").is_some()
        {
            return;
        }
        show_modal_generic(cx, false, "UI_QuickMatchSettings", "localPlayMatchSettings", "");
    }
    fn exit_or_ask(&mut self, cx: &mut Cx<'_>) {
        if self.board.humans().len() <= 1 {
            self.exit(cx);
            return;
        }
        let d = Manager::show_dialog(
            cx,
            DialogParams {
                title: "Really exit?".into(),
                body: "Are you sure you want to exit local play?".into(),
                button_left_label: "Yes".into(),
                button_right_label: "No".into(),
                ..DialogParams::default()
            },
        );
        let h = handler(cx, L_EXIT);
        if let Some(dialog) = cx.view.dialog(d) {
            dialog.button_left_clicked().add(h);
        }
    }

    /// Exit @19645: ToggleMultiInput(false) @19691 (the devices table), BPI_SetIsLocalPlay(false) @19828,
    /// DismissModal, and the matchmaking handler's EOGDataCache = [] @19595 (the port keeps no end-of-game cache:
    /// nothing to clear)
    fn exit(&mut self, cx: &mut Cx<'_>) {
        cx.prefs.local_play.new_lobby();
        toggle_multi_input(false);
        cx.view.session.set_is_local_play(false);
        let id = self.base.modal_id.clone();
        Manager::dismiss_modal(cx, &id);
    }
}

impl Modal for LocalPlay {
    fn pre_show(&mut self, cx: &mut Cx<'_>, id: &str) {
        self.base.pre_show(cx, id);
    }

    fn post_show(&mut self, cx: &mut Cx<'_>, _instructions: &str, _extra_data: &str) {
        let guid = cx.view.manager.new_guid();
        self.base.context = guid.clone();
        let button = inter(cx, find(cx, "buttonMatchSettings"));
        if let Some(state) = cx.view.manager.interactor(button) {
            self.sounds = [state.hover_sound.clone(), state.confirm_sound.clone()];
        }
        let ci = find(cx, "contextInteractor");
        batch_set_context(cx, &[ci], &guid);
        set_focused(cx, ci, false);
        for i in 0..4 {
            let w = Self::slot_w(cx, i);
            cx.visit::<MatchSetupPlayer, _>(w, |p, cx| p.update_context(cx, &guid));
        }
        for n in ["playersGrid", "buttonMatchSettings", "CharacterGrid", "WBP_GlobalNav_LocalPlay", "validationWarning"]
        {
            let w = find(cx, n);
            wd(cx, w).vis = Vis::Collapsed;
        }
        let names = roster_pictures(cx.view);
        cx.view.hold_pictures(PICTURES_LOCAL, names.iter().map(String::as_str));

        toggle_multi_input(true);
        listen_pads(true);
        self.board = lobby::Board::restore(cx);
        self.config = (style_of(cx), config_teams(cx));
        cx.view.local_pad = matches!(local_player_devices().first(), Some(Some(Device::Pad(_))));
        for (i, d) in local_player_devices().iter().take(4).enumerate() {
            let kind = i32::from(!matches!(d, Some(Device::Pad(_))));
            cx.view.manager.last_interaction_type[i] = kind;
            cx.view.manager.input_type[i] = kind;
        }
        cx.view.local_joined = self.board.pointers.map(|v| v.is_some());
        self.paint.draw(cx, &self.board);
    }
    fn pre_dismiss(&mut self, cx: &mut Cx<'_>) {
        cx.view.local_editor = false;
        cx.view.local_joined = [false; 4];
        self.remove_bindings(cx);
    }
    fn post_dismiss(&mut self, cx: &mut Cx<'_>) {
        cx.view.release_pictures(PICTURES_LOCAL);

        self.paint.release(cx);
        for i in 0..4 {
            let w = Self::slot_w(cx, i);
            cx.visit::<MatchSetupPlayer, _>(w, |p, cx| p.release_pictures(cx));
        }
    }

    fn request_dismiss(&mut self, cx: &mut Cx<'_>, reason: &str, from_cancel: bool) {
        if from_cancel || reason == "globalnavstepback" {
            if self.editor.is_none() && self.board.picker.is_none() {
                self.exit_or_ask(cx);
            }
        } else {
            let id = self.base.modal_id.clone();
            Manager::dismiss_modal(cx, &id);
        }
    }
    fn get_modal_context(&self) -> String {
        self.base.get_modal_context()
    }
}

impl Controller for LocalPlay {
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        self.init(cx);
    }

    /// Deviation: the 16:9 box follows the page
    fn construct(&mut self, cx: &mut Cx<'_>) {
        let b = find(cx, "SizeBox_1");
        fill_page(cx, b);
    }

    fn tick(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        let b = find(cx, "SizeBox_1");
        fill_page(cx, b);
    }

    fn timers(&mut self, cx: &mut Cx<'_>, dt: f64) {
        if self.pending.is_some() || self.base.modal_id.is_empty() {
            return;
        }
        if self.closing_editor {
            self.finish_editor(cx);
        }
        self.poll(cx, dt);
    }
    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        match id {
            L_DONE => self.closing_editor = self.editor.is_some(),
            L_STATE => {
                if let Some(&(p, state, _)) = arg.downcast_ref::<(i32, i32, f64)>()
                    && self.editor.is_some_and(|(i, step)| p == i as i32 && step != state)
                {
                    self.closing_editor = true;
                }
            }
            L_DISMISSED if arg.downcast_ref::<String>().is_some_and(|s| s == "localPlayMatchSettings") => {
                let config = (style_of(cx), config_teams(cx));
                if config != self.config {
                    self.config = config;
                    let prefs = &mut cx.prefs.local_play;
                    if prefs.team_style == 1 {
                        // Retire old team numbers even for players who haven't joined this lobby.
                        for i in 0..prefs.players.len() {
                            prefs.players[i].team_index = prefs.seat_team(i);
                        }
                    }
                    let mut n = 0;
                    for seat in &mut self.board.seats {
                        if seat.cpu || seat.human.is_some() {
                            seat.team = n % config.1.max(2);
                            if let Some(id) = seat.human {
                                prefs.players[id].team_index = seat.team;
                            }
                            n += 1;
                        }
                    }
                    self.board.seats.retain(|s| s.cpu || s.human.is_some());
                    self.board.seats.resize_with(self.board.seats.len().max(2), Default::default);
                    self.board.options = None;
                    self.board.editing_bot = None;
                }
            }
            L_MAPS => {
                if let Some(picks) = arg.downcast_ref::<Vec<StagePick>>() {
                    cx.prefs.local_play.maps = picks.iter().map(|p| p.map.data.slug.clone()).collect();
                    self.begin_match(cx);
                }
            }
            L_EXIT => self.exit(cx),
            _ => {}
        }
    }

    fn resume(&mut self, cx: &mut Cx<'_>, id: u32) {
        match id {
            L_BEGIN_FADE => {
                let style = style_of(cx);
                Manager::transition(
                    cx,
                    TransitionParams {
                        next_level: String::new(),
                        kind: 0,
                        delay: 0.0,
                        force: false,
                        instant: false,
                        level_options: team_style_alias(style).to_string(),
                    },
                );
            }
            L_BEGIN_SAVE => {
                self.request_dismiss(cx, "", false);
                // (RemoveFromParent: the dismiss took the widget; BPI_RemoveMainMenu: the main menu screen goes as
                // the level opens)
                self.local_play_begin(cx);
            }
            _ => {}
        }
    }

    fn as_modal(&mut self) -> Option<&mut dyn Modal> {
        Some(self)
    }
}

/// The keyboard and mouse as a source of the last menu input, for the app's call sites (`InputSource`).
pub const fn kbm_source() -> InputSource {
    InputSource::Kbm
}

/// The device a table slot holds, for the app's call sites.
pub const fn kbm_device() -> Device {
    Device::Kbm
}
