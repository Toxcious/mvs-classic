//! The custom game lobby: WBP_CustomGame over the offline `LocalLobby`
//! (menu/lobby), its team columns (WBP_CustomGameTeam), their player rows and empty slots (WBP_CustomGamePlayer) and
//! the maps' thumbnails (WBP_CustomGameMapThumbnail).
//!
//! The lobby is the CustomGame's own (`LocalLobby`). Its requests answer with echoes, which the
//! widget drains in its Tick (`LocalLobby::take_events`: a Delay(0)). The rows of a column know what
//! they read of the lobby through `Facts`.
//!
//! The spectator block (WBP_CustomGame's SpectatorDivider and AddSpectatorsBox: the Join Spectators / Join Players
//! switch and one UI_LobbySpectator a slot, `lobby_spectator.rs`) shows in an online lobby, where a member can
//! take the other side of it.
//!
//! Start: after the 1.0 s of the build's rematch start the modals are dismissed and the PreMatch level is opened
//! (`MenuExit::PreMatch`) with the set-up of the lobby, the lobby going with it to take the picks and show again at
//! the match's end. A spectator's start opens its own screen over the lobby instead (`spectate_pre_match.rs`).

use std::any::Any;

use mvs_protocol::lobby_rules::{
    BLOCKER_NOT_READY, BOT_DIFFICULTY_EXPERT, LobbyPlayer, LobbyRules, LobbyStyle, MAX_SPECTATORS, MatchShape,
    OptionKey, OptionValue, versus_cap,
};
use mvs_protocol::weather::{SkyPick, TimePick, Weather};
use serde_json::{Value, json};

use super::super::screens::lab_selectors::{LabCharacterSelector, LabSkinSelector};
use super::super::screens::stage_select::{self, StagePick, StageSelect, StageSpec};
use super::common::{ModalBase, fill_page, palette_entry};
use super::controls::bar_buttons::P_ID;
use super::controls::buttons::{ButtonMain, ButtonSecondary, ButtonSecondaryVertical, IconButton, ToggleSwitch};
use super::controls::drop_menu::{DropMenu, own_item};
use super::controls::interactor::{self, batch_set_context, batch_set_scroll_box};
use super::controls::tooltip::{TooltipTarget, tooltip_params};
use super::controls::{bind, find, focus_frame, slot_z_order, wd};
use super::custom_settings::{CustomGameSettings, LobbyView};
use super::dialogs::SetUsername;
use super::home::Homescreen;
use super::lobby_chat::{self, ChatAction, LobbyChat};
use super::lobby_fighters::ModsView;
use super::lobby_spectator::{LobbySpectator, MIN_SLOTS, SLOT_PADDING};
use super::nav::{GlobalNav, live};
use super::social::{SocialInviteModal, SocialPanel};
use crate::bundle::Rgba;
use crate::bundle::{MapInfo, RosterEntry, SkinInfo};
use crate::menu::connection_line::{self, LineState};
use crate::menu::controller::{Controller, Cx, Event, Handler};
use crate::menu::custom_text;
use crate::menu::hydra::picture_name;
use crate::menu::lobby::loadout::{BotPool, picked_skin, skin_by_name};
use crate::menu::lobby::net::{NetLobby, Say, note_text};
use crate::menu::lobby::{self, Lobby, LobbyEvent, LocalLobby, SetupSource};
use crate::menu::manager::{DialogParams, Manager, Modal, NotificationParams, TransitionParams};
use crate::menu::online::{OfflineWhy, OnlineCmd, OnlineLine, OnlineView, PartyCmd, SessionLink};
use crate::menu::own_profile::{my_profile_icon_asset, profile_icon_by_asset, watch_profile_icon};
use crate::menu::screens::pre_match::setup::PreMatchStart;
use crate::menu::view::MenuView;
use crate::slate::{HAlign, Margin, RenderTransform, VAlign, Vis, WidgetId};

mod compatibility;
mod player;
mod team;
mod thumbnail;
pub use player::*;
pub use team::*;
pub use thumbnail::*;

/// (the port's own) the space between the two columns of the free-for-all grid (CustomGameTeam.asGrid).
const GRID_GAP: f64 = 40.0;
/// (the port's own) The height of a player's row or an empty slot and the space under it.
#[derive(Clone, Copy, Debug)]
struct Cell {
    height: f64,
    gap: f64,
}

/// Four of them fit above the lobby's chat (the build's rows are 135 pixels high at 1080p with 30 under them, two to a
/// column).
const CELL: Cell = Cell { height: 132.0, gap: 20.0 };
/// Two rows of teams of two fit in the same height.
const LOW_CELL: Cell = Cell { height: 126.0, gap: 12.0 };
/// (the port's own) The space between the lobby's chat and the spectator block beside it.
const CHAT_GAP: f64 = 40.0;
/// The chat's share of the row under the cards beside the chat: it ends short of Leave Lobby.
const CHAT_SHARE: f64 = 0.38;
/// The spectator switch's height on its own row beside the chat.
const JOIN_HEIGHT: f64 = 52.0;
/// The spectator slots in a row beside the chat, and the space between them.
const SLOTS_BESIDE_CHAT: usize = 2;
const SLOT_GAP: f64 = 12.0;
/// The spectator block's box beside the chat: the space inside its edge, and under it over the error line.
const PANEL_INSET: f64 = 16.0;
const PANEL_GAP: f64 = 4.0;
/// The spectator box's outline width (unscaled).
const PANEL_LINE: f64 = 2.0;
/// (the port's own) Seconds the leader's start waits for the lobby's answer before the lobby fades back in.
const START_WAIT: f64 = 10.0;

/// (the port's own) The lobby's difficulty of the Expert bot, after EBotDifficulty's Hard (5), offline and online:
/// its match level is the Expert level (lobby_rules' difficulty - 2).
const EXPERT_DIFFICULTY: i32 = BOT_DIFFICULTY_EXPERT;
const _: () = assert!(EXPERT_DIFFICULTY - 2 == mvs_sim::ai::expert::EXPERT_LEVEL);
/// The difficulty drop's Expert id.
const EXPERT_ID: &str = "expert";

/// EBotDifficulty of the difficulty drop's rows (EXPERT_DIFFICULTY the port's own).
fn bot_difficulty_id(d: i32) -> &'static str {
    match d {
        2 => "very_easy",
        3 => "easy",
        4 => "medium",
        5 => "hard",
        EXPERT_DIFFICULTY => EXPERT_ID,
        _ => "",
    }
}

const EDIT_FOCUSED: Rgba = [0.89627, 0.973446, 0.871367, 1.0];
const EDIT_IDLE: Rgba = [0.194618, 0.571125, 0.552012, 1.0];
/// (the port's own) A slot's ready tag: the rematch vote's green (UI_EOG_RematchStatus) and the icon buttons'
/// DisabledColor (#8CA3A9).
pub(super) const READY_GREEN: Rgba = [0.008023, 0.693872, 0.258183, 1.0];
const READY_GREY: Rgba = [0.262251, 0.366253, 0.396755, 1.0];

/// The row of the page's top-right buttons (the browser's REFRESH and ENTER ROOM CODE): in Overlay_128 over the header,
/// centred on the title's line and ending where the bottom row's buttons do (VerticalBox_101's right offset, 200),
/// TOP_GAP apart.
pub const TOP_BUTTONS_PAD: Margin = Margin { l: 0.0, t: 58.0, r: 200.0, b: 0.0 };
/// (the port's own) The connection line, a subtitle under the page's title in the header band: its left edge on the
/// title text's (WBP_MenuHeader: CollectionHomeHeader's Left 100, the 64 icon and its Right 4), its top under the
/// title's row (Top 40). The face and weight of the build's subtitles under a page title (UI_LocalPlay settingsLabel,
/// NormsCond-ExtraBoldItalic), a size that keeps the longest line above the band's slanted edge. The state word in
/// the state's colour: a good round trip's green (hud::ping) online and on a local network,
/// the build's orange text (UI_Homescreen_v2 TextBlock_66) offline. The rest in the title's cream, LINK_GAP after
/// the state word.
const LINK_FACE: &str = "NormsCond-ExtraBoldItalic";
const LINK_SIZE: f64 = 20.0;
const LINK_LEFT: f64 = 168.0;
const LINK_TOP: f64 = 132.0;
const LINK_GAP: f64 = 6.0;
const LINK_ONLINE: Rgba = crate::hud::ping::GREEN;
pub(super) const LINK_LOCAL: Rgba = [0.982251, 0.558341, 0.056128, 1.0];
const LINK_TEXT: Rgba = EDIT_FOCUSED;

/// (the port's own) What the lobby's connection line says: its session's link once the session opened; a lobby with no
/// net service in this run (a UI-only local lobby) is local for the menus' reason.
pub fn lobby_link(lobby: &Lobby, online: &OnlineView) -> Option<SessionLink> {
    match lobby {
        Lobby::Local(_) => Some(SessionLink::Local(crate::menu::online::LocalReason::Offline(match &online.line {
            OnlineLine::Offline(why) => why.clone(),
            OnlineLine::Online | OnlineLine::Slower => OfflineWhy::Other,
        }))),
        Lobby::Net(n) if n.is_open() => online.session.as_ref().and_then(|s| s.link.clone()),
        Lobby::Net(_) => None,
    }
}

/// The connection line's widgets and what they show.
#[derive(Debug)]
struct LinkLine {
    root: WidgetId,
    head: WidgetId,
    detail: WidgetId,
    tip: WidgetId,
    shown: Option<SessionLink>,
}
pub const TOP_GAP: f64 = 24.0;

/// What a row reads of the lobby.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub my_id: String,
    pub am_leader: bool,
    pub busy: bool,
    /// ReadyUsers (lobby_rules ready).
    pub ready: Vec<String>,
    /// Players ready up in this lobby (an online one): the rows show their ready tags, to every member.
    pub ready_tags: bool,
}

impl Facts {
    fn as_row(&self) -> Facts {
        self.clone()
    }
}

fn set_vis(cx: &mut Cx<'_>, name: &str, v: Vis) {
    let w = find(cx, name);
    wd(cx, w).vis = v;
}

// ---------- WBP_CustomGame ----------

/// The owner of the pictures the lobby holds ahead.
const PICTURES_LOBBY: &str = "lobby";
/// Keep every online candidate visible. Larger offline rotations keep their
/// full list in the selector without asking the GPU for the entire library.
const MAP_THUMBNAILS: usize = mvs_protocol::agreement::MAX_STAGES;
/// EMapRotation names of the three custom rotations: the maps the lobby's picker shows (the lobby's style says which
/// of them are available: `lobby_map_fits`).
const LOBBY_MAP_ROTATIONS: [&str; 3] = ["CustomSolos", "CustomDuos", "CustomFreeForAll"];

/// Whether the lobby's map picker makes the MapData `map` available to a lobby of `style` (`Bundle::map_fits`): Free
/// For All, CustomFreeForAll's maps; Versus, those of either split's match (1 vs 1 or teams).
/// Deviation: the build's lobby has a style per split (1 vs 1: CustomSolos, 2 vs 2: CustomDuos); the port's Versus
/// takes both, and its start draws from those that fit the split it starts with (`map_plays`).
pub fn lobby_map_fits(bundle: &crate::Bundle, map: &str, style: LobbyStyle) -> bool {
    use mvs_sim::setup::TeamStyle;
    match style {
        LobbyStyle::Versus => bundle.map_fits(map, TeamStyle::OneVsOne) || bundle.map_fits(map, TeamStyle::TwoVsTwo),
        LobbyStyle::FreeForAll => bundle.map_fits(map, TeamStyle::FreeForAll),
    }
}

/// The lobby checks rotation for up to four players and stage capacity for larger matches.
pub fn map_plays(bundle: &crate::Bundle, map: &str, shape: MatchShape) -> bool {
    use mvs_sim::setup::TeamStyle;
    let style = match shape.team_style {
        mvs_protocol::setup::ONE_VS_ONE => TeamStyle::OneVsOne,
        mvs_protocol::setup::TWO_VS_TWO => TeamStyle::TwoVsTwo,
        _ => TeamStyle::FreeForAll,
    };
    bundle.match_map_fits(map, style, shape.big)
}
/// How far a lobby scroll box's clip reaches past its sides: room for a hover outline.
const CLIP_BLEED: f64 = 16.0;
const LOBBY_DROPS: [&str; 4] = ["UI_DropGameMode", "UI_DropRingouts", "UI_DropTime", "UI_DropMatches"];
const LOBBY_TEAMS: [&str; 3] = ["WBP_CustomGameTeam", "WBP_CustomGameTeam_1", "WBP_CustomGameTeam_ffa"];
pub(super) const SETTINGS_MODAL: &str = "customGameSettings";

const G_SUBMIT3: u32 = 1;
const G_DROP_MODE: u32 = 2;
const G_DROP_RINGOUTS: u32 = 3;
const G_DROP_TIME: u32 = 4;
const G_HAZARDS: u32 = 5;
const G_LEAVE: u32 = 7;
const G_SELECT_MAPS: u32 = 8;
const G_START: u32 = 9;
const G_LEAVE_CONFIRMED: u32 = 10;
const G_OPTION: u32 = 11;
const G_CUSTOM_RULES: u32 = 38;
const G_COPY_CODE: u32 = 12;
const G_ROOM_SETTINGS: u32 = 13;
const G_INVITED: u32 = 14;
const G_KEY: u32 = 15;
const G_MAPS_SELECTED: u32 = 16;
/// The spectator block's Join Spectators / Join Players buttons and the slots' events.
const G_JOIN_SPECTATORS: u32 = 19;
const G_JOIN_PLAYERS: u32 = 20;
const G_SPEC_INVITE: u32 = 21;
const G_SPEC_KICK: u32 = 22;
const G_SPEC_PROMOTE: u32 = 23;
const G_MAPS_CANCELED: u32 = 24;
/// (the port's own) The name pencil beside the title, and the name box's answer.
const G_GAME_NAME: u32 = 25;
const G_NAME_ENTERED: u32 = 26;
/// (the port's own) Winner Stays On's SIT OUT / JOIN THE LINE button.
const G_SIT_OUT: u32 = 27;
const G_MOD_CHANGED: u32 = 29;
/// The Game target's keys of the two switch buttons' labels (spec 55 section 5).
const KEY_JOIN_SPECTATORS: &str = "84F484F74EE15D116732858CAC064148";
const KEY_JOIN_PLAYERS: &str = "1EA53EC9462B23A7BF042AAFCEA8B711";
/// The modal of a spectator's pre-match (the build's `spectateLobby`) and its class.
pub const SPECTATE_MODAL: &str = "spectateLobby";
pub const SPECTATE_CLASS: &str = "UI_SpectatorPreMatch";
/// (the port's own) The eye beside the room code: shows or masks it.
const G_EYE: u32 = 17;
/// The chat input's events (lobby_chat::H_*) arrive under these ids.
const G_CHAT: u32 = 0x200;
/// (the port's own) The space over the third and fourth teams' row, beside what the rows above leave under them.
const MORE_TEAMS_GAP: f64 = 14.5;
/// A team's events: `G_TEAM + team * 16 + kind`.
const G_TEAM: u32 = 0x100;
const K_KICK: u32 = 0;
const K_PROMOTE: u32 = 1;
const K_BOT_SETTINGS: u32 = 2;
const K_SWITCH: u32 = 3;
const K_ADD_BOT: u32 = 4;
const K_INVITE: u32 = 5;
const R_UNFOCUS_MODE: u32 = 1;
const R_LOADING_WAIT: u32 = 2;
const R_START: u32 = 3;
/// The code button's label and icon after its click (the button's controller is busy in its own click).
const R_SHOW_CODE: u32 = 4;

// the code button: CODE_TEXT is the port's own (asked for by the user)
const CODE_ICON: &str = "ui_icons_hyperlink";
const SETTINGS_ICON: &str = "ui_icons_settings";
const NAME_ICON: &str = "ui_icons_edit";
/// (the port's own) The name pencil's square side (profile.rs's rename button's).
const NAME_SIZE: f64 = 64.0;
const NAME_MODAL: &str = "lobbyName";
/// (the port's own) A game's name of up to this many characters shows at the title's own size; a longer one shrinks.
const TITLE_FULL: usize = 15;
const CODE_BUTTON_H: f64 = 72.0;
/// (the port's own) The room code button's icon (the port's own pictures, the build having no eye): the eye struck
/// through while the code is masked, open while shown.
const CODE_HIDDEN_ICON: &str = "port_icon_eye_off";
pub(super) const CODE_SHOWN_ICON: &str = "port_icon_eye";
/// (the port's own) The gap between the code and the eye (Slate units).
const CODE_EYE_GAP: f64 = 8.0;

/// (the port's own) The ring-out drop's highest count (the build's lists stop at 4).
const MAX_RINGOUTS: u32 = 8;

/// (the port's own) A ring-out drop's counts past the build's 1 to 4: 5 to 8, for the matches of up to eight and
/// the stock rule's lives. Each item is labelled by its count, as the build's are. The custom lobby's and Local
/// Play's drops take them.
pub(crate) fn offer_more_ringouts(cx: &mut Cx<'_>, menu: WidgetId) {
    for n in 5..=MAX_RINGOUTS {
        let id = n.to_string();
        DropMenu::offer_own_item(cx, menu, &id, &id);
    }
}

fn team_h(team: usize, kind: u32) -> u32 {
    G_TEAM + team as u32 * 16 + kind
}

/// WBP_CustomGame (modal customGame) over the lobby.
#[derive(Debug)]
pub struct CustomGame {
    base: ModalBase,
    lobby: Option<Lobby>,
    /// The page's top-right row (the room code and settings buttons), made once.
    top_row: Option<WidgetId>,
    code_button: Option<WidgetId>,
    /// (the port's own) The room code's button beside its copy button: the code masked until clicked, an eye icon.
    code_view: Option<WidgetId>,
    /// (the port's own) The code is shown, not masked: off each time the lobby opens.
    code_shown: bool,
    settings_button: Option<WidgetId>,
    settings_dot: Option<WidgetId>,
    last_settings: Option<LobbyView>,
    settings_seen: Option<f64>,
    /// (the port's own) The leader's GAME NAME button, left of the settings button.
    name_button: Option<WidgetId>,
    /// (the port's own) The title the header shows now (the game's name, or the page's own title), and the page's
    /// own title.
    title_shown: Option<String>,
    page_title: String,
    page_title_size: f64,
    /// (the port's own) The GAME NAME button as last shown.
    name_shown: Option<bool>,
    /// (the port's own) The connection line left of the room code's buttons.
    link_line: Option<LinkLine>,
    /// (the port's own) The lobby is local as the controls last showed it (None: not shown yet).
    local_shown: Option<bool>,
    /// An online lobby's chat.
    chat: Option<LobbyChat>,
    /// online.connected as the last frame saw it (acted on at a change).
    was_connected: bool,
    loaded: bool,
    is_loading: bool,
    hiding: bool,
    map_thumbs: Vec<WidgetId>,
    /// CachedSelectedMaps.
    cached_selected_maps: Vec<String>,
    stage_edit: Option<compatibility::StageEdit>,
    maps_confirmed_at: Option<f64>,
    /// The ring-out drop's heading (CustomGames_2) as the tree has it (the stock rule shows its own).
    ringouts_label: String,
    /// The original time choices while the score-only rule hides the untimed one.
    all_times: Option<Vec<Value>>,
    /// The spectator block's slots, in order (UpdateSpectators clears and makes them each time).
    spectator_slots: Vec<WidgetId>,
    /// The invite modal in flight was asked from a spectator slot (IsSpectator of its invites).
    invite_spectator: bool,
    /// (the port's own) A refused start's fade in waits for the fade out of its click (fade_back_in).
    fade_in_owed: bool,
    /// (the port's own) The menu time the leader's start went out, until the lobby's answer.
    start_wait: Option<f64>,
    /// (the port's own) The maps and weather picks this page last sent (`sync_weathers` sends a list once).
    weathers_sent: Vec<(String, mvs_protocol::weather::Weather)>,
    /// (the port's own) The third and fourth teams' columns (`add_team_columns`), the row under the first two that
    /// holds them, and the space that keeps a third team's column at half the row.
    more_teams: Vec<WidgetId>,
    more_row: Option<WidgetId>,
    more_rest: Option<WidgetId>,
    /// (the port's own) Winner Stays On's SIT OUT button, and the menu time its stop ends (the lobby's `stop` as
    /// it came, None: no stop) with the stop's words last shown.
    sit_button: Option<WidgetId>,
    mods_view: Option<ModsView>,
    stop_ends: Option<f64>,
    stop_shown: Option<(String, String)>,
    /// (the port's own) ErrorInfoText's own style, kept while the stop's next pair takes the invites line's.
    error_style: Option<TextStyle>,
}

/// A TextBlock's look: colour, typeface, size, outline, capitals.
type TextStyle = (Rgba, Option<String>, f64, f64, bool);

fn text_style(cx: &Cx<'_>, w: WidgetId) -> TextStyle {
    let x = cx.view.tree().widget(w);
    (x.color, x.typeface.clone(), x.font_size, x.outline, x.upper)
}

fn set_text_style(cx: &mut Cx<'_>, w: WidgetId, s: TextStyle) {
    let x = wd(cx, w);
    (x.color, x.typeface, x.font_size, x.outline, x.upper) = s;
}

impl CustomGame {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(CustomGame {
            base: ModalBase::default(),
            lobby: None,
            top_row: None,
            code_button: None,
            code_view: None,
            code_shown: false,
            settings_button: None,
            settings_dot: None,
            last_settings: None,
            settings_seen: None,
            name_button: None,
            title_shown: None,
            page_title: String::new(),
            page_title_size: 0.0,
            name_shown: None,
            link_line: None,
            local_shown: None,
            chat: None,
            was_connected: false,
            loaded: false,
            is_loading: false,
            hiding: false,
            map_thumbs: Vec::new(),
            cached_selected_maps: Vec::new(),
            stage_edit: None,
            maps_confirmed_at: None,
            ringouts_label: String::new(),
            all_times: None,
            spectator_slots: Vec::new(),
            invite_spectator: false,
            fade_in_owed: false,
            start_wait: None,
            weathers_sent: Vec::new(),
            more_teams: Vec::new(),
            more_row: None,
            more_rest: None,
            sit_button: None,
            mods_view: None,
            stop_ends: None,
            stop_shown: None,
            error_style: None,
        })
    }

    /// The lobby's state of this moment, which the rows read.
    fn facts(&self) -> Facts {
        let l = self.lobby();
        Facts {
            my_id: l.my_id().to_string(),
            am_leader: self.can_edit(),
            busy: self.busy(),
            ready: l
                .players()
                .into_iter()
                .chain(l.spectators())
                .filter(|p| l.is_ready(&p.account_id))
                .map(|p| p.account_id.clone())
                .collect(),
            ready_tags: l.online(),
        }
    }

    fn busy(&self) -> bool {
        self.lobby().net().is_some_and(|n| n.busy)
    }

    fn can_edit(&self) -> bool {
        self.lobby().am_i_leader() && !self.busy()
    }

    /// During a match only spectators can change their place in the Winner Stays On line.
    fn can_sit_out(&self) -> bool {
        !self.busy() || self.lobby().rules().is_spectator(self.lobby().my_id())
    }

    fn lobby(&self) -> &Lobby {
        self.lobby.as_ref().expect("the lobby is made at OnInitialized and kept until the match starts")
    }

    fn lobby_mut(&mut self) -> &mut Lobby {
        self.lobby.as_mut().expect("the lobby is made at OnInitialized and kept until the match starts")
    }

    /// (the port's own) An invite from outside the page (the social panel's "+"): the lobby's own invite, as the
    /// invite modal's choice makes it (its keeper message and the online invite).
    pub fn invite(&mut self, id: &str) {
        if let Some(l) = self.lobby.as_mut() {
            l.invite(id, false);
        }
    }

    /// The page's top-right row (TOP_BUTTONS_PAD), made once.
    fn top_row(&mut self, cx: &mut Cx<'_>) -> WidgetId {
        if let Some(r) = self.top_row {
            return r;
        }
        let p = TOP_BUTTONS_PAD;
        let row = lobby_chat::plain(
            cx,
            "HorizontalBox",
            "LobbyTopButtons",
            json!({}),
            json!({
                "HorizontalAlignment": "HAlign_Right",
                "VerticalAlignment": "VAlign_Top",
                "Padding": { "Left": p.l, "Top": p.t, "Right": p.r, "Bottom": p.b },
            }),
            "OverlaySlot",
        );
        let overlay = find(cx, "Overlay_128");
        MenuView::add_child(cx, overlay, row, None);
        self.top_row = Some(row);
        row
    }

    /// A ButtonSecondary of the lobby's top row, made like LEAVE (the code's and the settings'), collapsed until the
    /// lobby has a code.
    #[allow(clippy::too_many_arguments)] // the code and settings buttons: one body, the fields differ.
    fn top_button(
        &mut self,
        cx: &mut Cx<'_>,
        name: &str,
        label: &str,
        icon: &str,
        at: usize,
        gap: f64,
        click: u32,
    ) -> WidgetId {
        let w = MenuView::create(cx, "UI_ButtonSecondary");
        let leave = find(cx, "CancelCustomGameButton");
        // (the button's own class defaults, LEAVE's font size and sounds: only these are assigned)
        let leave_props = cx.view.tree().props(leave).clone();
        let mut set = vec![
            ("icon", json!(icon)),
            ("IsMirrored", json!(true)),
            ("buttonLabel", json!({ "CultureInvariantString": label })),
            ("LabelPadding", json!({ "Left": 20, "Top": 0, "Right": 20, "Bottom": 0 })),
        ];
        for k in ["FontSize", "Hover Sound Override", "Confirm Sound Override"] {
            if let Some(v) = leave_props.get(k) {
                set.push((k, v.clone()));
            }
        }
        for (k, v) in set {
            cx.view.tree_mut().set_prop(w, k, v);
        }
        {
            let x = wd(cx, w);
            x.name = name.to_string();
            x.v_align = VAlign::Top;
            x.pad = Margin { l: gap, t: 0.0, r: 0.0, b: 0.0 };
            x.vis = Vis::Collapsed;
        }
        let row = self.top_row(cx);
        MenuView::add_child(cx, row, w, Some(at));
        let sb = cx.view.tree().find_in(w, "SizeBox_0");
        wd(cx, sb).h_override = CODE_BUTTON_H;
        let me = cx.w;
        cx.visit::<ButtonSecondary, _>(w, |b, cx| {
            b.set_label(cx, label);
            b.on_click.add(Handler { owner: me, id: click });
        });
        w
    }

    fn add_code_button(&mut self, cx: &mut Cx<'_>) {
        self.code_button =
            Some(self.top_button(cx, "LobbyCodeButton", custom_text::COPY_ROOM_CODE, CODE_ICON, 0, 0.0, G_COPY_CODE));
    }

    /// (the port's own) The room code's button beside its copy button, made like it: the code masked as one dot a
    /// character and a struck-through eye, a click shows it in capitals with the eye open (the code is a key to the
    /// room: it stays off a streamed or shared screen until asked for).
    fn add_code_view(&mut self, cx: &mut Cx<'_>) {
        let b = self.top_button(cx, "LobbyCodeView", "", CODE_HIDDEN_ICON, 1, TOP_GAP, G_EYE);
        // (a mirrored ButtonSecondary collapses both icon spacers: the eye gets its gap from the code here)
        let icon = cx.view.tree().find_in(b, "IconSize_R");
        wd(cx, icon).pad.l = CODE_EYE_GAP;
        self.code_view = Some(b);
    }

    /// (the port's own) The code button's label, masked or shown, and its eye.
    fn show_code_text(&mut self, cx: &mut Cx<'_>) {
        let Some(b) = self.code_view else { return };
        let code = self.lobby().net().map_or("", NetLobby::code).to_uppercase();
        let shown = self.code_shown;
        let label = if shown { code } else { "\u{2022}".repeat(code.chars().count()) };
        let icon = if shown { CODE_SHOWN_ICON } else { CODE_HIDDEN_ICON };
        cx.visit::<ButtonSecondary, _>(b, |b, cx| {
            b.set_label(cx, &label);
            b.set_icon(cx, Some(icon.to_string()));
        });
    }

    /// Open the same settings board in online and local games.
    fn add_settings_button(&mut self, cx: &mut Cx<'_>) {
        self.settings_button = Some(self.top_button(
            cx,
            "LobbySettingsButton",
            custom_text::ROOM_SETTINGS,
            SETTINGS_ICON,
            2,
            TOP_GAP,
            G_ROOM_SETTINGS,
        ));
        // Overlay the mark inside the button so it never shifts the room code or the other controls.
        if let Some(b) = self.settings_button {
            let mut parent = cx.view.tree().widget(cx.view.tree().find_in(b, "iconImage_Mirror")).parent;
            while let Some(w) = parent {
                if w == b {
                    break;
                }
                if cx.view.tree().widget(w).kind == "Overlay" {
                    let dot = crate::menu::list_look::label(
                        cx,
                        "SettingsChanged",
                        crate::menu::list_look::TITLE_FACE,
                        36.,
                        crate::menu::screens::stage_select::tree::col(0xffdf2d),
                    );
                    let mark = wd(cx, dot);
                    mark.h_align = HAlign::Right;
                    mark.v_align = VAlign::Top;
                    mark.text = "\u{2022}".into();
                    mark.vis = Vis::Collapsed;
                    MenuView::add_child(cx, w, dot, None);
                    self.settings_dot = Some(dot);
                    break;
                }
                parent = cx.view.tree().widget(w).parent;
            }
        }
    }

    /// (the port's own) The leader's pencil after the header's title (profile.rs's rename button's make), shown to
    /// the leader of an online lobby: the top row keeps its room only for the code, however long a relay's code is.
    fn add_name_button(&mut self, cx: &mut Cx<'_>) {
        let w = MenuView::create(cx, "UI_ButtonSecondary");
        let header = find(cx, "WBP_MenuHeader");
        let row = cx.view.tree().find_in(header, "CollectionHomeHeader");
        let t = cx.view.tree_mut();
        t.set_prop(w, "buttonLabel", json!({ "CultureInvariantString": "" }));
        t.set_prop(w, "Tooltip", json!({ "CultureInvariantString": custom_text::GAME_NAME }));
        t.set_prop(w, "icon", json!(NAME_ICON));
        t.set_prop(w, "IconSizeW", json!(40));
        t.set_prop(w, "IconSizeH", json!(40));
        t.set_prop(w, "OverrideSize", json!({ "X": NAME_SIZE, "Y": NAME_SIZE }));
        t.set_prop(w, "LabelPadding", json!({ "Left": 0, "Top": 0, "Right": 0, "Bottom": 0 }));
        {
            let x = wd(cx, w);
            x.name = "LobbyNameButton".to_string();
            x.h_align = HAlign::Left;
            x.v_align = VAlign::Center;
            x.fill = 0.0;
            x.pad = Margin { l: TOP_GAP, ..Margin::default() };
            x.vis = Vis::Collapsed;
        }
        MenuView::add_child(cx, row, w, None);
        let h = Handler { owner: cx.w, id: G_GAME_NAME };
        cx.visit::<ButtonSecondary, _>(w, |b, _| b.on_click.add(h));
        self.name_button = Some(w);
    }

    /// (the port's own) The header's title is the game's name while it has one (every member sees it), else the page's
    /// own title; the name pencil after it is the leader's alone.
    fn show_title(&mut self, cx: &mut Cx<'_>) {
        // (the header is touched only when the game's name changes: `title_shown` is the name last drawn)
        if self.title_shown.as_deref() != Some(self.lobby().rules().name.as_str()) {
            let name = self.lobby().rules().name.clone();
            let header = find(cx, "WBP_MenuHeader");
            let pt = cx.view.tree().find_in(header, "txt_PageTitle");
            if self.title_shown.is_none() {
                self.page_title = wd(cx, pt).text.clone();
                self.page_title_size = wd(cx, pt).font_size;
            }
            // (a long name shrinks so that the widest letters end before the top buttons)
            let units = name.encode_utf16().count();
            let shrink = if units > TITLE_FULL { TITLE_FULL as f64 / units as f64 } else { 1.0 };
            let t = wd(cx, pt);
            t.font_size = (self.page_title_size * shrink).floor();
            t.text = if name.is_empty() { self.page_title.clone() } else { name.clone() };
            self.title_shown = Some(name);
        }
        if let Some(b) = self.name_button {
            let has_code = self.lobby().net().is_some_and(|n| !n.code().is_empty());
            let on = self.can_edit() && has_code && !self.local();
            if self.name_shown != Some(on) {
                self.name_shown = Some(on);
                wd(cx, b).vis = if on { Vis::Visible } else { Vis::Collapsed };
                let i = cx.view.tree().find_in(b, "UI_Interactor");
                interactor::set_interactable(cx, i, on);
            }
        }
    }

    /// (the port's own) The box of the game's name, over the lobby.
    fn show_name_box(&mut self, cx: &mut Cx<'_>) {
        if !self.can_edit() {
            return;
        }
        let current = format!("name:{}", self.lobby().rules().name);
        let title = custom_text::GAME_NAME_TITLE;
        let Some(b) = Manager::show_modal(cx, "UI_SetUsername", NAME_MODAL, title, &current) else { return };
        let me = cx.w;
        cx.visit::<SetUsername, _>(b, |b, _| b.code_entered.add(Handler { owner: me, id: G_NAME_ENTERED }));
    }

    /// (the port's own) The connection line under the page's title: one row of runs (the state, what the lobby is
    /// connected through or why a local lobby is local), and over it a tooltip
    /// target whose tip says what to do for a local lobby to be online.
    /// Deviation: the build's lobby shows no connection (WBP_CustomGame has the room code alone); the port says it,
    /// as a lobby may be local, on a player's game or on the relay.
    fn add_link_line(&mut self, cx: &mut Cx<'_>) {
        let header = find(cx, "WBP_MenuHeader");
        let banner = cx.view.tree().find_in(header, "HeaderBanner");
        let root = lobby_chat::plain(
            cx,
            "Overlay",
            "LobbyConnection",
            json!({}),
            json!({
                "HorizontalAlignment": "HAlign_Left",
                "VerticalAlignment": "VAlign_Top",
                "Padding": { "Left": LINK_LEFT, "Top": LINK_TOP, "Right": 0, "Bottom": 0 },
            }),
            "OverlaySlot",
        );
        MenuView::add_child(cx, banner, root, None);
        let bundle = cx.view.bundle.clone();
        let t = cx.view.tree_mut();
        let row = t.create_plain(&bundle, "HorizontalBox", "LobbyConnectionRow");
        let runs = ["LobbyConnectionHead", "LobbyConnectionDetail"].map(|n| t.create_plain(&bundle, "TextBlock", n));
        for (i, &w) in runs.iter().enumerate() {
            let x = t.widget_mut(w);
            x.typeface = Some(LINK_FACE.to_owned());
            x.font_size = LINK_SIZE;
            x.color = LINK_TEXT;
            x.v_align = VAlign::Bottom;
            x.pad = Margin { l: if i == 0 { 0.0 } else { LINK_GAP }, t: 0.0, r: 0.0, b: 0.0 };
            x.vis = Vis::HitTestInvisible;
            t.add(row, w);
        }
        t.widget_mut(row).vis = Vis::HitTestInvisible;
        t.add(root, row);
        t.widget_mut(root).vis = Vis::Collapsed;
        let tip = MenuView::create(cx, "UI_TooltipTarget");
        {
            let x = wd(cx, tip);
            x.name = "LobbyConnectionTip".to_owned();
            x.h_align = HAlign::Fill;
            x.v_align = VAlign::Fill;
        }
        MenuView::add_child(cx, root, tip, None);
        let [head, detail] = runs;
        self.link_line = Some(LinkLine { root, head, detail, tip, shown: None });
    }

    /// (the port's own) The connection line as the session has it now, and the code and invites disabled offline.
    fn show_link(&mut self, cx: &mut Cx<'_>) {
        if self.lobby.is_none() {
            return;
        }
        let o = &cx.view.session.online;
        let link = lobby_link(self.lobby(), o);
        let local = matches!(link, Some(SessionLink::Local(_)));
        if self.local_shown != Some(local) {
            let changed = self.local_shown.is_some();
            self.local_shown = Some(local);
            self.show_code(cx);
            if cx.view.manager.get_modal(SETTINGS_MODAL).is_some() {
                self.refresh_settings(cx);
            }
            if changed && !self.lobby().selected_rules().is_empty() {
                self.update_start_match_enabled(cx);
            }
        }
        let Some(l) = self.link_line.as_mut() else { return };
        if l.shown == link {
            return;
        }
        l.shown.clone_from(&link);
        let (root, head, detail, tip) = (l.root, l.head, l.detail, l.tip);
        let Some(link) = link else {
            wd(cx, root).vis = Vis::Collapsed;
            return;
        };
        wd(cx, root).vis = Vis::SelfHitTestInvisible;
        let line = connection_line::line(&link);
        let h = wd(cx, head);
        h.text = line.head.to_owned();
        h.color = match line.state {
            LineState::Online | LineState::LocalNetwork => LINK_ONLINE,
            LineState::Offline => LINK_LOCAL,
        };
        wd(cx, detail).text = line.detail;
        // the tip: what to do, for a local lobby alone (an online lobby's target takes no hover)
        let how = line.how.unwrap_or_default();
        wd(cx, tip).vis = if how.is_empty() { Vis::Collapsed } else { Vis::Visible };
        cx.visit::<TooltipTarget, _>(tip, |t, _| t.params = tooltip_params(&how, !how.is_empty(), 0.0, 8.0, 0));
    }

    /// (the port's own) The lobby is local: its code and invites are off.
    fn local(&self) -> bool {
        self.local_shown == Some(true)
    }

    /// The lobby-code hook for the menu tapes: the code button shown with `text` as its label.
    #[doc(hidden)]
    pub fn force_code(&mut self, cx: &mut Cx<'_>, text: &str) {
        let Some(b) = self.code_button else { return };
        cx.visit::<ButtonSecondary, _>(b, |b, cx| b.set_label(cx, text));
        wd(cx, b).vis = Vis::Visible;
    }

    fn show_code(&mut self, cx: &mut Cx<'_>) {
        let Some(code) = self.code_button else { return };
        // A local lobby has no code to copy, but its match settings still apply.
        let local = self.local();
        let has = local || self.lobby().net().is_some_and(|n| !n.code().is_empty());
        let vis = if has { Vis::Visible } else { Vis::Collapsed };
        wd(cx, code).vis = vis;
        let i = cx.view.tree().find_in(code, "UI_Interactor");
        interactor::set_interactable(cx, i, !local);
        if let Some(b) = self.settings_button {
            wd(cx, b).vis = Vis::Visible;
        }
        if let Some(b) = self.code_view {
            wd(cx, b).vis = if has && !local { Vis::Visible } else { Vis::Collapsed };
        }
        for team in self.columns(cx) {
            for slot in slots_of(cx, team) {
                let b = cx.view.tree().find_in(slot, "btn_InvitePlayer");
                let b = cx.view.tree().find_in(b, "UI_Interactor");
                interactor::set_interactable(cx, b, !local);
            }
        }
        self.show_code_text(cx);
    }

    /// The chat under the player cards, which give up the room they do not fill.
    fn add_chat(&mut self, cx: &mut Cx<'_>) {
        let log: Vec<_> = self.lobby().net().map(|n| n.chat.clone()).unwrap_or_default();
        let bx = find(cx, "VerticalBox_0");
        let players = find(cx, "AddPlayerScrollContainer");
        wd(cx, players).fill = 0.0;
        let chat = LobbyChat::new(cx, &log);
        let at = cx.view.tree().widget(bx).children.iter().position(|&c| c == players).map(|i| i + 1);
        // Deviation: the chat (the port's own) on the left of a row under the cards, down to the foot beside Leave
        // Lobby, and on its right a column of the spectator block over the error line and the buttons, where the
        // build's block and buttons span the column under the cards; the chat keeps its room in a lobby with
        // spectators.
        let row = lobby_chat::plain(
            cx,
            "HorizontalBox",
            "ChatSpectatorRow",
            json!({}),
            json!({ "Size": { "SizeRule": "ESlateSizeRule::Fill" } }),
            "VerticalBoxSlot",
        );
        MenuView::add_child(cx, bx, row, at);
        cx.view.tree_mut().add(row, chat.root);
        {
            let c = wd(cx, chat.root);
            c.fill = CHAT_SHARE;
            c.pad.r = CHAT_GAP / 2.0;
        }
        let side = lobby_chat::plain(
            cx,
            "VerticalBox",
            "SpectatorColumn",
            json!({}),
            json!({ "Size": { "SizeRule": "ESlateSizeRule::Fill" }, "Padding": { "Left": CHAT_GAP / 2.0 } }),
            "HorizontalBoxSlot",
        );
        cx.view.tree_mut().add(row, side);
        wd(cx, side).fill = 1.0 - CHAT_SHARE;
        // (no divider or EXPERIMENTAL tag beside the chat: the switch heads the column, the slots under it, both in a
        // box of the chat's own background whose top is the chat's, over the error line and the buttons)
        let panel = lobby_chat::plain(
            cx,
            "Border",
            "SpectatorPanel",
            json!({ "Background": {}, "BrushColor": lobby_chat::linear(lobby_chat::box_background()) }),
            json!({
                "Size": { "SizeRule": "ESlateSizeRule::Fill" },
                "Padding": { "Top": lobby_chat::CHAT_TOP, "Bottom": PANEL_GAP },
            }),
            "VerticalBoxSlot",
        );
        cx.view.tree_mut().add(side, panel);
        // (an overlay over the box's fill: the slots' column and a thin outline, one edge a side)
        let frame = lobby_chat::plain(
            cx,
            "Overlay",
            "SpectatorPanelFrame",
            json!({}),
            json!({ "HorizontalAlignment": "HAlign_Fill", "VerticalAlignment": "VAlign_Fill" }),
            "BorderSlot",
        );
        cx.view.tree_mut().add(panel, frame);
        let inner = lobby_chat::plain(
            cx,
            "VerticalBox",
            "SpectatorPanelBox",
            json!({}),
            json!({
                "Padding": { "Left": PANEL_INSET, "Top": PANEL_INSET, "Right": PANEL_INSET, "Bottom": PANEL_INSET },
                "HorizontalAlignment": "HAlign_Fill",
                "VerticalAlignment": "VAlign_Fill",
            }),
            "OverlaySlot",
        );
        cx.view.tree_mut().add(frame, inner);
        for (k, (h, v, size)) in [
            ("HAlign_Fill", "VAlign_Top", [1.0, PANEL_LINE]),
            ("HAlign_Fill", "VAlign_Bottom", [1.0, PANEL_LINE]),
            ("HAlign_Left", "VAlign_Fill", [PANEL_LINE, 1.0]),
            ("HAlign_Right", "VAlign_Fill", [PANEL_LINE, 1.0]),
        ]
        .into_iter()
        .enumerate()
        {
            let edge = lobby_chat::plain(
                cx,
                "Border",
                &format!("SpectatorPanelEdge{k}"),
                json!({ "Background": {}, "BrushColor": lobby_chat::linear(lobby_chat::box_outline()) }),
                json!({ "HorizontalAlignment": h, "VerticalAlignment": v }),
                "OverlaySlot",
            );
            cx.view.tree_mut().add(frame, edge);
            let spacer = lobby_chat::plain(
                cx,
                "Spacer",
                &format!("SpectatorPanelEdgeSize{k}"),
                json!({ "Size": { "X": size[0], "Y": size[1] } }),
                json!({}),
                "BorderSlot",
            );
            cx.view.tree_mut().add(edge, spacer);
        }
        // (the heading with the count and the switch on one line, the slots in the rest)
        let head = lobby_chat::plain(
            cx,
            "HorizontalBox",
            "SpectatorHead",
            json!({}),
            json!({ "Padding": { "Bottom": SLOT_GAP } }),
            "VerticalBoxSlot",
        );
        cx.view.tree_mut().add(inner, head);
        let heading = lobby_chat::plain(
            cx,
            "TextBlock",
            "SpectatorHeading",
            json!({
                "Text": { "CultureInvariantString": "" },
                "Font": { "FontObject": "PFG", "TypefaceFontName": "NormsCond-ExtraBoldItalic", "Size": 22 },
                "TextTransformPolicy": "ETextTransformPolicy::ToUpper",
            }),
            json!({
                "Size": { "SizeRule": "ESlateSizeRule::Fill" },
                "HorizontalAlignment": "HAlign_Left",
                "VerticalAlignment": "VAlign_Center",
            }),
            "HorizontalBoxSlot",
        );
        wd(cx, heading).color = LINK_TEXT;
        cx.view.tree_mut().add(head, heading);
        let sw = find(cx, "JoinSpectatorOrPlayer");
        cx.view.tree_mut().add(head, sw);
        let block = find(cx, "AddSpectatorsBox");
        cx.view.tree_mut().add(inner, block);
        let divider = find(cx, "SpectatorDivider");
        wd(cx, divider).vis = Vis::Collapsed;
        (wd(cx, block).fill, wd(cx, block).v_align) = (1.0, VAlign::Fill);
        // (the error line and the buttons: the cards' column's children after the row)
        let below: Vec<WidgetId> =
            cx.view.tree().widget(bx).children.iter().skip_while(|&&c| c != row).skip(1).copied().collect();
        for w in below {
            cx.view.tree_mut().add(side, w);
        }
        {
            let j = wd(cx, sw);
            j.h_align = HAlign::Right;
            j.fill = 0.0;
            j.v_align = VAlign::Center;
            j.pad = Margin::default();
            // (the build turns the switch on its side at the row's end; on a row of its own it stands upright)
            j.transform = RenderTransform::default();
        }
        // (its buttons took their height from the build's row; on their own they get a set one)
        let boxes: Vec<WidgetId> = cx
            .view
            .tree()
            .widget(sw)
            .children
            .iter()
            .filter_map(|b| cx.view.tree().widget(*b).children.first().copied())
            .collect();
        for b in boxes {
            if let Some(button) = cx.view.tree().widget(b).parent {
                wd(cx, button).pad = Margin::default();
            }
            let x = wd(cx, b);
            x.h_override = JOIN_HEIGHT;
            x.w_override = f64::NAN;
        }
        // Deviation: the slots two to a row, each the width of half the box, where the build has one row of them scaled
        // to its room; they keep their size in every lobby.
        let bundle = cx.view.bundle.clone();
        let grid = cx.view.tree_mut().create_plain(&bundle, "UniformGridPanel", "SpectatorHorizontalBox");
        {
            let g = wd(cx, grid);
            (g.h_align, g.v_align, g.fill) = (HAlign::Fill, VAlign::Fill, 1.0);
            // (the space between them; the outer ones reach the box's inset)
            let half = SLOT_GAP / 2.0;
            g.pad = Margin { l: -half, t: -half, r: -half, b: -half };
            g.slot_pad = Margin { l: half, t: half, r: half, b: half };
        }
        let scale = find(cx, "SpectatorScaleBox");
        cx.view.tree_mut().remove(scale);
        cx.view.tree_mut().add(block, grid);
        self.chat = Some(chat);
        let ctx = self.base.context.clone();
        self.update_context(cx, &ctx);
    }

    /// Enter opens the chat's input (the menu's Enter, a click of the focused button, is not the lobby's while it
    /// has a chat: Space still clicks). Not while a modal is over the lobby or a box has the keys.
    fn open_chat(&mut self, cx: &mut Cx<'_>) {
        let Some(c) = self.chat.take() else { return };
        let latest = Manager::latest_modal_id(cx.view);
        let blocked = (!latest.is_empty() && latest != self.base.modal_id) || c.typing(cx);
        if !blocked {
            c.open(cx);
        }
        self.chat = Some(c);
    }

    /// The input committed `text` with Enter: the lobby's gate says if it goes. The gate's time is online play's
    /// clock: the lobby and its budget outlive this page (a match, then a new menu whose clock starts again).
    fn send_chat(&mut self, cx: &mut Cx<'_>, chat: &mut LobbyChat, text: &str) {
        let now = cx.view.session.online.now;
        let Some(n) = self.lobby_mut().net_mut() else { return };
        match n.say(text, now) {
            Say::Sent(_) | Say::Nothing => chat.sent(cx),
            Say::TooFast => chat.shake(),
        }
    }

    /// ShowInviteDialog: the invite modal over the lobby; each selected player is invited (BPI_InviteToCustomGame:
    /// InvitePlayerToCurrentCustomGameLobby, with nothing shown to the sender on success).
    /// `spectator`: asked from a spectator slot (Show Invite Dialog(IsSpectator = true)): its invites are to the
    /// spectators; a team slot's are not.
    fn show_invite_dialog(&mut self, cx: &mut Cx<'_>, spectator: bool) {
        if cx.view.manager.get_modal("socialInvite").is_some() {
            return;
        }
        self.invite_spectator = spectator;
        let Some(w) = Manager::show_modal(cx, "UI_SocialInviteModal", "socialInvite", "customGame", "") else {
            return;
        };
        // (the port's) the lobby's members, the spectators too, are not listed
        let ids: Vec<String> = self
            .lobby()
            .teams()
            .iter()
            .flatten()
            .chain(self.lobby().spectators())
            .filter(|p| !p.is_bot)
            .map(|p| p.account_id.clone())
            .collect();
        let me = cx.w;
        cx.visit::<SocialInviteModal, _>(w, |m, cx| {
            m.configure(cx, ids, spectator);
            m.selections_made_event.add(Handler { owner: me, id: G_INVITED });
        });
    }

    /// PGI OnJoinCustomLobbyResult @109848-110106: a full party (GetPartyData.IsPartyFull) is left
    /// (PartyManager.RemakeParty) before the lobby's setup, with no dialog; the party ends for the other member,
    /// who is told "Party Disbanded" (hub.rs).
    fn leave_full_party(cx: &mut Cx<'_>) {
        if cx.view.session.online.party_full() {
            cx.online(OnlineCmd::Party(PartyCmd::Leave));
        }
    }

    fn drop_menu(cx: &Cx<'_>, name: &str) -> WidgetId {
        find(cx, name)
    }

    fn main_interactor(cx: &Cx<'_>, drop: &str) -> WidgetId {
        cx.view.tree().find_in(Self::drop_menu(cx, drop), "mainInteractor")
    }

    fn start_interactor(cx: &Cx<'_>) -> WidgetId {
        cx.view.tree().find_in(find(cx, "Btn_StartMatch"), "UI_Interactor")
    }

    fn hazards_interactor(cx: &Cx<'_>) -> WidgetId {
        cx.view.tree().find_in(find(cx, "Toggle_Hazards"), "UI_Interactor")
    }

    fn set_start_interactable(cx: &mut Cx<'_>, on: bool) {
        let i = Self::start_interactor(cx);
        interactor::set_interactable(cx, i, on);
    }

    /// (the port's own, a script's `do lobby`) the lobby as the Start button sees it, one line.
    pub fn probe(&self, cx: &Cx<'_>) -> String {
        let Some(l) = self.lobby.as_ref() else { return "no lobby".into() };
        let i = Self::start_interactor(cx);
        let start = cx.view.manager.interactor(i).is_some_and(|s| s.get_interactable());
        let team = |t: &[LobbyPlayer]| t.iter().map(|p| p.account_id.as_str()).collect::<Vec<_>>().join(",");
        let teams: Vec<String> = l.teams().iter().map(|t| format!("[{}]", team(t))).collect();
        format!(
            "me={} leader={} style={} teams={} ready=[{}] maps={} blockers={:?} can={} start_on={start}",
            l.my_id(),
            l.leader_id(),
            l.team_style().id(),
            teams.join(" "),
            l.rules().ready.join(","),
            l.enabled_maps().len(),
            l.get_start_match_blockers(),
            l.can_start_match(),
        )
    }

    /// (the port's own) `do spectators` of an input script: spectators in a local lobby, for a picture of the block.
    pub fn script_spectators(&mut self, names: &[String]) {
        if let Some(Lobby::Local(l)) = self.lobby.as_mut() {
            for (i, n) in names.iter().enumerate() {
                l.add_spectator(&format!("spectator{i}"), n);
            }
        }
    }

    /// (the port's own) A script's picture of a local lobby of `n` teams with `bots` bots (`LocalLobby::script_teams`).
    pub fn script_teams(&mut self, n: u8, bots: usize, fighters: &[String], ring_outs: Option<u32>) {
        if let Some(Lobby::Local(l)) = self.lobby.as_mut() {
            l.script_teams(n, bots, fighters, ring_outs);
        }
    }

    /// (the port's own) A script's change of one of the lobby's options, as the settings page makes it (a local
    /// lobby or the leader's online one): a test run's way to the Teams, Winner Stays On and Friendly Fire rows.
    pub fn script_option(&mut self, key: OptionKey, value: OptionValue) {
        if let Some(l) = self.lobby.as_mut() {
            l.set_option(key, value);
        }
    }

    /// A preview of the online host or guest controls. Only the local lobby can stand in for the room.
    pub fn script_settings(&mut self, cx: &mut Cx<'_>, guest: bool) {
        if !matches!(self.lobby.as_ref(), Some(Lobby::Local(_))) {
            return;
        }
        self.show_settings(cx);
        if let Some(w) = cx.view.manager.get_modal(SETTINGS_MODAL) {
            let view = LobbyView { leader: !guest, online: true, ..self.lobby_view() };
            cx.visit::<CustomGameSettings, _>(w, |s, cx| s.refresh(cx, Some(view)));
        }
    }

    /// (the port's own) A script's match length, in seconds (any the host core takes: a short one ends an online test
    /// match on its own, in step on every game).
    pub fn script_duration(&mut self, sec: u32) {
        if let Some(l) = self.lobby.as_mut() {
            l.set_match_duration(sec);
        }
    }

    /// (the port's own) A script's picture of Winner Stays On's stop (`LocalLobby::script_rotation`).
    pub fn script_rotation(&mut self, names: &[String]) {
        if let Some(Lobby::Local(l)) = self.lobby.as_mut() {
            l.script_rotation(names);
        }
    }

    fn team(cx: &Cx<'_>, i: usize) -> WidgetId {
        find(cx, LOBBY_TEAMS[i])
    }

    /// The column of the lobby's team `t` (a third or fourth team's: `add_team_columns`).
    fn column(&self, cx: &Cx<'_>, t: usize) -> WidgetId {
        if t < 2 { Self::team(cx, t) } else { self.more_teams[t - 2] }
    }

    /// Every column: the two teams', the free-for-all one, the third and fourth teams'.
    fn columns(&self, cx: &Cx<'_>) -> Vec<WidgetId> {
        let mut all: Vec<WidgetId> = (0..LOBBY_TEAMS.len()).map(|i| Self::team(cx, i)).collect();
        all.extend(&self.more_teams);
        all
    }

    /// A column's events' index (`team_h`): the two teams' 0 and 1, the free-for-all column's 2, a third and fourth
    /// team's 3 and 4; and back to the lobby's team (None: the free-for-all column).
    fn event_index(t: usize) -> usize {
        if t < 2 { t } else { t + 1 }
    }

    /// (the port's own) A row's switch: the next team after `from` with room (a Versus team takes its share of the lobby's 8), round the
    /// columns; none has room: the next (the lobby refuses it and the row comes back).
    pub fn switch_to(teams: &[Vec<LobbyPlayer>], from: usize) -> usize {
        let n = teams.len().max(2);
        (1..n)
            .map(|i| (from + i) % n)
            .find(|&t| teams.get(t).is_none_or(|t| t.len() < versus_cap(n)))
            .unwrap_or((from + 1) % n)
    }

    fn team_of_event(e: usize) -> Option<usize> {
        match e {
            0 | 1 => Some(e),
            2 => None,
            e => Some(e - 1),
        }
    }

    /// (the port's own) The third and fourth teams' columns, made like the second's (its instance's props, its
    /// slot) with TeamIndex 2 and 3, in a row of their own under the first two: every column has the width of the
    /// build's two, and the teams go right, then down.
    /// Collapsed until the lobby has that many teams.
    /// Deviation: the build's lobby has two team columns; the port's Versus takes up to four teams.
    fn add_team_columns(&mut self, cx: &mut Cx<'_>) {
        let (first, second) = (Self::team(cx, 0), Self::team(cx, 1));
        let Some(row) = cx.view.tree().widget(second).parent else { return };
        let Some(scroll) = cx.view.tree().widget(row).parent else { return };
        let gap = cx.view.tree().find_opt(row, "Spacer_103").map_or(0.0, |s| cx.view.tree().widget(s).brush_w);
        let first_pad = cx.view.tree().widget(first).pad;
        let props = cx.view.tree().props(second).clone();
        let (fill, pad, h, v) = {
            let x = cx.view.tree().widget(second);
            (x.fill, x.pad, x.h_align, x.v_align)
        };
        let more = lobby_chat::plain(cx, "HorizontalBox", "MoreTeamsRow", json!({}), json!({}), "ScrollBoxSlot");
        {
            let (rpad, rh, rv) = {
                let r = cx.view.tree().widget(row);
                (r.pad, r.h_align, r.v_align)
            };
            let x = wd(cx, more);
            x.pad = Margin { t: rpad.t + MORE_TEAMS_GAP, ..rpad };
            (x.h_align, x.v_align) = (rh, rv);
            x.vis = Vis::Collapsed;
        }
        let at = cx.view.tree().widget(scroll).children.iter().position(|c| *c == row).map(|i| i + 1);
        MenuView::add_child(cx, scroll, more, at);
        let me = cx.w;
        for t in 2..mvs_protocol::lobby_rules::MAX_TEAMS {
            let w = MenuView::create(cx, "WBP_CustomGameTeam");
            if let Value::Object(m) = &props {
                for (k, v) in m {
                    cx.view.tree_mut().set_prop(w, k, v.clone());
                }
            }
            cx.view.tree_mut().set_prop(w, "TeamIndex", json!(t));
            {
                let x = wd(cx, w);
                x.name = format!("WBP_CustomGameTeam_{t}");
                (x.fill, x.h_align, x.v_align) = (fill, h, v);
                x.pad = if t == 2 { first_pad } else { Margin { l: pad.l + gap, ..pad } };
                x.vis = Vis::Collapsed;
            }
            MenuView::add_child(cx, more, w, None);
            let e = Self::event_index(t);
            cx.visit::<CustomGameTeam, _>(w, |c, _| {
                c.on_kick_player_clicked.add(Handler { owner: me, id: team_h(e, K_KICK) });
                c.on_promote_new_leader_clicked.add(Handler { owner: me, id: team_h(e, K_PROMOTE) });
                c.on_bot_settings_change_requested.add(Handler { owner: me, id: team_h(e, K_BOT_SETTINGS) });
                c.on_join_team_clicked.add(Handler { owner: me, id: team_h(e, K_SWITCH) });
            });
            for s in slots_of(cx, w) {
                cx.visit::<CustomGamePlayer, _>(s, |p, _| {
                    p.add_bot_dispatch.add(Handler { owner: me, id: team_h(e, K_ADD_BOT) });
                    p.invite_player_clicked.add(Handler { owner: me, id: team_h(e, K_INVITE) });
                });
            }
            self.more_teams.push(w);
        }
        // (three teams: the fourth's place kept empty)
        let rest = lobby_chat::plain(cx, "Spacer", "MoreTeamsRest", json!({}), json!({}), "HorizontalBoxSlot");
        {
            let x = wd(cx, rest);
            x.fill = fill;
            x.pad = Margin { l: pad.l + gap, ..pad };
            x.vis = Vis::Collapsed;
        }
        MenuView::add_child(cx, more, rest, None);
        (self.more_row, self.more_rest) = (Some(more), Some(rest));
    }

    /// (the port's own) Winner Stays On's button in the top row: SIT OUT while the member is in the rotation, JOIN
    /// THE LINE while it sits out; shown while the rule is on.
    fn add_sit_button(&mut self, cx: &mut Cx<'_>) {
        let b = self.top_button(cx, "LobbySitOutButton", custom_text::SIT_OUT, SETTINGS_ICON, 3, TOP_GAP, G_SIT_OUT);
        // (a label alone: no icon)
        cx.visit::<ButtonSecondary, _>(b, |b, cx| b.set_icon(cx, None));
        self.sit_button = Some(b);
    }

    /// (the port's own) A state's stop: its end on the menu's clock, from the milliseconds the host core counts down
    /// in each state (None: no stop).
    fn take_stop(&mut self, cx: &Cx<'_>) {
        self.stop_ends = self.lobby().rules().stop.as_ref().map(|s| cx.now() + f64::from(s.ms) / 1000.0);
    }

    /// The member sits out of the line now.
    fn sits_out(&self) -> bool {
        let l = self.lobby();
        l.spectators().iter().any(|p| p.account_id == l.my_id() && p.sits_out)
    }

    /// (the port's own) Winner Stays On on the lobby screen: the SIT OUT button while the rule is on; in its stop,
    /// the next pair over the Start button, whose label counts the stop down (no start of the leader's).
    fn show_rotation(&mut self, cx: &mut Cx<'_>) {
        let (on, stop) = {
            let r = self.lobby().rules();
            (r.options.rotation, r.stop.clone())
        };
        if let Some(b) = self.sit_button {
            let label = if self.sits_out() { custom_text::JOIN_LINE } else { custom_text::SIT_OUT };
            wd(cx, b).vis = if on && self.can_sit_out() { Vis::Visible } else { Vis::Collapsed };
            cx.visit::<ButtonSecondary, _>(b, |b, cx| b.set_label(cx, label));
        }
        let Some(stop) = stop else {
            if let Some(s) = self.error_style.take() {
                let error = find(cx, "ErrorInfoText");
                set_text_style(cx, error, s);
            }
            if self.stop_shown.take().is_some() {
                self.stop_ends = None;
                self.update_start_match_enabled(cx);
                self.update_is_leader(cx);
            }
            return;
        };
        let name = |id: &str| self.lobby().rules().find(id).map_or_else(String::new, |p| p.username.clone());
        let pair = if let Some(reason) = self.lobby().net().and_then(NetLobby::content_blocker) {
            reason
        } else {
            match stop.pair.as_slice() {
                [a, b] => custom_text::next_pair(&name(a), &name(b)),
                _ => String::new(),
            }
        };
        let left = self.stop_ends.map_or(0.0, |t| (t - cx.now()).max(0.0));
        let count =
            if left > 0.0 { custom_text::next_game_in(left.ceil() as u32) } else { custom_text::NEXT_GAME.into() };
        if self.stop_shown.as_ref() == Some(&(pair.clone(), count.clone())) {
            return;
        }
        // (the pair is news, not an error: the lobby's ordinary text, the invites line's, over the button)
        let error = find(cx, "ErrorInfoText");
        if self.error_style.is_none() {
            self.error_style = Some(text_style(cx, error));
            let plain = text_style(cx, find(cx, "CustomGamesLabel"));
            set_text_style(cx, error, plain);
        }
        let w = wd(cx, error);
        w.vis = Vis::SelfHitTestInvisible;
        w.text.clone_from(&pair);
        let b = find(cx, "Btn_StartMatch");
        cx.visit::<ButtonMain, _>(b, |b, cx| b.set_label(cx, &count));
        Self::set_start_interactable(cx, false);
        self.stop_shown = Some((pair, count));
    }

    /// A leader request: the Start button off until the lobby's echo (update_start_match_enabled).
    /// Deviation: the build puts the loading cover up until the echo (ToggleLoading(true, true)), whose LoadingDone
    /// fades the whole lobby in again on every change; here the lobby stays as it is and only the rows the echo
    /// changes are redrawn (user request).
    fn action(cx: &mut Cx<'_>) {
        Self::set_start_interactable(cx, false);
    }

    // ---- the echo ----

    fn on_event(&mut self, cx: &mut Cx<'_>, e: LobbyEvent) {
        if self.last_settings.is_some_and(|last| last.revision != self.lobby().rules().revision)
            || matches!(
                &e,
                LobbyEvent::TeamStyleUpdated(_)
                    | LobbyEvent::MatchDurationUpdated(_)
                    | LobbyEvent::AllowHazardsUpdated(_)
                    | LobbyEvent::EnabledMapsUpdated(_)
                    | LobbyEvent::NumRingoutsForWinUpdated(_)
            )
        {
            self.take_stop(cx);
            self.refresh_settings(cx);
        }

        match e {
            LobbyEvent::LobbyStarted => {
                self.last_settings = Some(self.lobby_view());
                self.keep_fitting_maps(cx);
                self.update_teams(cx);
                self.update_start_match_enabled(cx);
                self.update_is_leader(cx);
            }
            LobbyEvent::TeamsUpdated => {
                self.take_stop(cx);
                self.update_teams(cx);
                self.update_start_match_enabled(cx);
                if cx.view.manager.get_modal(SETTINGS_MODAL).is_some() {
                    self.refresh_settings(cx);
                }
                // A renamed player keeps their file checks, but the stage hint names them.
                self.refresh_compatibility(cx);
            }
            LobbyEvent::TeamStyleUpdated(style) => {
                self.keep_fitting_maps(cx);
                self.update_ringouts(cx, Some(style == LobbyStyle::FreeForAll));
                self.update_time(cx);
                let d = Self::drop_menu(cx, "UI_DropGameMode");
                cx.visit::<DropMenu, _>(d, |d, cx| d.set_active_by_id(cx, style.id()));
                self.apply_team_caps(cx);
                self.update_teams(cx);
                self.update_start_match_enabled(cx);
                let ctx = self.base.context.clone();
                self.update_context(cx, &ctx);
                self.update_is_leader(cx);
            }
            LobbyEvent::MatchDurationUpdated(_) => {
                self.update_time(cx);
                self.update_start_match_enabled(cx);
            }
            LobbyEvent::NumRingoutsForWinUpdated(_) => self.update_ringouts(cx, None),
            LobbyEvent::AllowHazardsUpdated(b) => {
                let t = find(cx, "Toggle_Hazards");
                cx.visit::<ToggleSwitch, _>(t, |t, cx| t.set_on(cx, b));
            }
            LobbyEvent::EnabledMapsUpdated(maps) => {
                self.update_maps(cx, &maps);
                self.refresh_compatibility(cx);
                if !self.lobby().net().is_some_and(NetLobby::has_proposal) {
                    self.sync_weathers(cx);
                }
                self.update_start_match_enabled(cx);
            }
            LobbyEvent::OptionsUpdated => {
                self.refresh_settings(cx);
                self.update_ringouts(cx, None);
                self.update_time(cx);
                // (the port's own team count and Winner Stays On change the columns and the Start button)
                self.take_stop(cx);
                self.apply_team_caps(cx);
                self.update_teams(cx);
                self.update_start_match_enabled(cx);
                self.update_is_leader(cx);
            }
            LobbyEvent::StartMatchFailed => self.start_failed(cx),
            // The match start. Every client's Matchmaking_HandleOnRematchStarted (PGI_MatchmakingHandler
            // MH@40271): CleanupForRematch, Delay(1.0) MH@29602, then MH@562 UnfocusAll(0) and Disable All
            // Interactors, BPI_OpenLevel(PreMatch) MH@2015 and BPI_RemoveCustomGameUI MH@3220 (DismissModal
            // customGame). Not ported: Disable All Interactors (the Start button is off since its click).
            // The Delay(1.0) runs on the menu's clock.
            LobbyEvent::MatchStarting => {
                (self.start_wait, self.fade_in_owed) = (None, false);
                let me = cx.w;
                cx.view.delay(1.0, Handler { owner: me, id: R_START });
            }
            LobbyEvent::ReadyPlayersUpdated => {
                self.take_stop(cx);
                self.update_teams(cx);
                self.update_start_match_enabled(cx);
            }
            LobbyEvent::AgreementUpdated => {
                self.update_start_match_enabled(cx);
                self.refresh_compatibility(cx);
                self.refresh_settings(cx);
            }
            LobbyEvent::NewLeader(id) => {
                if id == self.lobby().my_id() {
                    Self::note(cx, custom_text::NOTE_NEW_LEADER, "");
                }
                self.update_is_leader(cx);
                self.update_teams(cx);
                self.update_start_match_enabled(cx);
                self.refresh_compatibility(cx);
                self.refresh_settings(cx);
            }
            LobbyEvent::PlayerKicked(p) => {
                if !p.is_bot {
                    Self::note(cx, custom_text::NOTE_PLAYER_KICKED, "");
                }
                self.update_teams(cx);
                self.update_start_match_enabled(cx);
            }
            LobbyEvent::Kicked => {
                Self::note(cx, custom_text::NOTE_KICKED, "");
                let id = self.base.modal_id.clone();
                Manager::dismiss_modal(cx, &id);
            }
            // OnCustomGameError: DisplayError(Text, true), a notification titled "Error!". An error before the
            // lobby's first answer (an invitation that no longer stands) leaves no lobby to show.
            LobbyEvent::Error(n) => {
                let title = cx.view.game_text(super::main_menu::NOTICE_TITLE).to_string();
                Self::note(cx, &title, &note_text(&n));
                if self.start_wait.is_some() {
                    self.start_failed(cx);
                }
                if self.loaded {
                    self.update_teams(cx);
                    self.update_start_match_enabled(cx);
                } else {
                    let id = self.base.modal_id.clone();
                    Manager::dismiss_modal(cx, &id);
                }
            }
            // Deviation: the build's handling of a lost connection is native; the text is the port's.
            LobbyEvent::Closed => {
                let title = cx.view.game_text(super::main_menu::NOTICE_TITLE).to_string();
                Self::note(cx, &title, custom_text::LOST_CONNECTION);
                let id = self.base.modal_id.clone();
                Manager::dismiss_modal(cx, &id);
            }
            LobbyEvent::Chat(line) => {
                let kept = self.lobby().net().map_or(0, |n| n.chat.len());
                if let Some(c) = self.chat.as_mut() {
                    c.add(cx, &line, kept);
                }
            }
        }
    }

    /// OnStartMatchResult false (CG@23044-23174) and the failed party call (CG@22531-22695): the fade back in, the
    /// Game Mode drop on again.
    /// (the port's own) Also a start the lobby did not answer within START_WAIT, or answered with an error.
    fn start_failed(&mut self, cx: &mut Cx<'_>) {
        (self.start_wait, self.fade_in_owed) = (None, true);
        self.fade_back_in(cx);
        let leader = self.can_edit();
        let m = Self::main_interactor(cx, "UI_DropGameMode");
        interactor::set_interactable(cx, m, leader);
        self.update_start_match_enabled(cx);
    }

    /// (the port's own) The fade in of a refused start, once the fade out of its click is over: a transition that
    /// runs drops another (Manager::transition), and a refusal that comes back within the fade's 0.3 s (the host
    /// core answers at once) left the lobby black under a fader nothing cleared.
    fn fade_back_in(&mut self, cx: &mut Cx<'_>) {
        if !self.fade_in_owed || cx.view.manager.transition_running() {
            return;
        }
        self.fade_in_owed = false;
        Manager::transition(
            cx,
            TransitionParams { kind: 1, level_options: "Lobby".into(), ..TransitionParams::default() },
        );
    }

    fn note(cx: &mut Cx<'_>, title: &str, body: &str) {
        Manager::show_notification(
            cx,
            NotificationParams { title: title.to_string(), body: body.to_string(), ..NotificationParams::default() },
        );
    }

    /// The commands the lobby queued, to the program.
    fn flush(&mut self, cx: &mut Cx<'_>) {
        if let Some(l) = self.lobby.as_mut() {
            for c in l.take_cmds() {
                cx.online(c);
            }
        }
    }

    /// The pre-match screen handed to the program, the lobby with it (m.openLevelEvent.fire('PreMatch', 'Lobby')).
    fn begin_match(&mut self, cx: &mut Cx<'_>) {
        Manager::unfocus_all(cx, 0);
        // An online lobby's start is the server's pre-match begin: the lobby is kept for the screen and its return,
        // the picks and the match are the net session's (the program's).
        if let Some(Lobby::Net(mut n)) = self.lobby.take_if(|l| l.online()) {
            n.detach();
            let watching = n.watch_begin.take().map(|begin| {
                let start = super::spectate_pre_match::SpectatePreMatchStart { begin: *begin, leader: n.am_i_leader() };
                serde_json::to_string(&start).unwrap_or_default()
            });
            lobby::keep_net(n);
            // A spectator has no pre-match level: the screen of UI_SpectatorPreMatch over the lobby (the build's
            // `spectateLobby` modal), which the lobby page leaves up under it.
            if let Some(start) = watching {
                Manager::show_modal(cx, SPECTATE_CLASS, SPECTATE_MODAL, "", &start);
                return;
            }
            Manager::dismiss_all_modals(cx);
            Manager::open_level_now(cx, "PreMatch", "Lobby");
            return;
        }
        if let Some(Lobby::Local(mut lobby)) = self.lobby.take() {
            let mut state = (cx.view.manager.random() * 4_294_967_296.0) as u64 | 1;
            let mut random = move || {
                state ^= state >> 12;
                state ^= state << 25;
                state ^= state >> 27;
                (state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
            };
            let pool = cx.view.bundle.menu.as_ref().map(|m| BotPool::of(&m.cosmetics)).unwrap_or_default();
            let drawable = |c: &str| cx.view.fighters().contains_key(c);
            let src = SetupSource {
                drawable: &drawable,
                hydra: &cx.prefs.hydra,
                input: &cx.prefs.input,
                roster: cx.view.roster(),
                bot_pool: &pool,
            };
            let setup = lobby.pre_match_setup(&src, &mut random);
            lobby.detach();
            lobby::with_carry(|c| c.pre_match = Some(Box::new(PreMatchStart { setup, lobby: Some(lobby) })));
        }
        Manager::open_level_now(cx, "PreMatch", "Lobby");
    }

    // ---- the page ----

    fn fill(cx: &mut Cx<'_>) {
        let b = find(cx, "SizeBox_242");
        fill_page(cx, b);
    }

    /// UpdateContext.
    pub fn update_context(&mut self, cx: &mut Cx<'_>, ctx: &str) {
        self.base.context = ctx.to_string();
        let mut list = Vec::new();
        for n in ["CancelCustomGameButton", "SelectMapsButton", "Button_JoinSpectators", "Button_JoinPlayers"] {
            let b = find(cx, n);
            list.push(cx.view.tree().find_in(b, "UI_Interactor"));
        }
        for n in LOBBY_DROPS {
            let d = Self::drop_menu(cx, n);
            if let Some(v) = cx.visit_dyn(d, |_, cx| DropMenu::interactors(cx)) {
                list.extend(v);
            }
        }
        let own = [self.code_button, self.code_view, self.sit_button, self.name_button];
        for b in own.into_iter().flatten() {
            list.push(cx.view.tree().find_in(b, "UI_Interactor"));
        }
        if let Some(c) = &self.chat {
            list.push(c.interactor(cx));
        }
        list.push(Self::start_interactor(cx));
        list.push(Self::hazards_interactor(cx));
        batch_set_context(cx, &list, ctx);
        let nav = find(cx, "WBP_GlobalNav_CustomGame");
        if cx.view.manager.get_modal(SETTINGS_MODAL).is_none() {
            self.header_context(cx, ctx);
            cx.visit::<GlobalNav, _>(nav, |n, cx| n.update_context_global_nav(cx, ctx, true, false));
        }
        let social = find(cx, "UI_SocialPanel_CustomGame");
        cx.visit::<SocialPanel, _>(social, |p, cx| p.update_context(cx, ctx));
        for other in live(cx, "WBP_GlobalNav").into_iter().filter(|&o| o != nav) {
            cx.visit::<GlobalNav, _>(other, |n, _| n.refresh_context_paused = true);
        }
        // (the third and fourth teams' columns too: a pad reaches only the interactors of the page's context)
        for t in self.columns(cx) {
            cx.visit::<CustomGameTeam, _>(t, |t, cx| t.update_context(cx, ctx));
        }
        for w in self.spectator_slots.clone() {
            cx.visit::<LobbySpectator, _>(w, |s, cx| s.update_context(cx, ctx));
        }
    }

    fn set_ringouts_label(cx: &mut Cx<'_>, t: &str) {
        let d = Self::drop_menu(cx, "UI_DropRingouts");
        for n in ["WrapSelectionLabel", "AutoWrapSelectionLabel"] {
            let l = cx.view.tree().find_in(d, n);
            wd(cx, l).text = t.to_string();
        }
    }

    /// The ring-out drop for the lobby's style and rules: Free For All's "Highest Score Wins", locked, or the count.
    /// (the port's own) Under the experimental stock rule the count is each player's lives in every style, Free For
    /// All too, and the drop's label is the rule's word.
    fn update_ringouts(&mut self, cx: &mut Cx<'_>, ffa: Option<bool>) {
        let (style, stocks, count, leader) = {
            let l = self.lobby();
            (l.team_style(), l.options().stocks, l.num_ringouts_for_win(), self.can_edit())
        };
        let ffa = ffa.unwrap_or(style == LobbyStyle::FreeForAll);
        let heading = find(cx, "CustomGames_2");
        if self.ringouts_label.is_empty() {
            self.ringouts_label = cx.view.tree().widget(heading).text.clone();
        }
        wd(cx, heading).text = if stocks { custom_text::STOCKS.to_string() } else { self.ringouts_label.clone() };
        if ffa && !stocks {
            Self::set_ringouts_label(cx, custom_text::HIGHEST_SCORE_WINS);
        } else {
            let d = Self::drop_menu(cx, "UI_DropRingouts");
            cx.visit::<DropMenu, _>(d, |d, cx| d.set_active_by_id(cx, &count.to_string()));
        }
        let m = Self::main_interactor(cx, "UI_DropRingouts");
        interactor::set_interactable(cx, m, leader && (!ffa || stocks));
    }

    /// The clock is the only end to Free For All without stocks. A style or stock change can also reset the
    /// lobby's time, without a separate matchDuration event.
    fn update_time(&mut self, cx: &mut Cx<'_>) {
        let rules = self.lobby().rules();
        let timed = rules.requires_time_limit();
        let selected = rules.match_duration.to_string();
        let d = Self::drop_menu(cx, "UI_DropTime");
        let changed = timed != self.all_times.is_some();
        if changed {
            let items = if let Some(all) = self.all_times.take() {
                all
            } else {
                let mut all =
                    cx.view.tree().props(d).get("Items").and_then(Value::as_array).cloned().unwrap_or_default();
                self.all_times = Some(all.clone());
                all.retain(|i| i.get(P_ID).and_then(Value::as_str) != Some("0"));
                all
            };
            cx.view.tree_mut().set_prop(d, "Items", Value::Array(items));
        }
        cx.visit::<DropMenu, _>(d, |m, cx| {
            if changed {
                m.initialize(cx);
                DropMenu::update_context(cx, &self.base.context, None);
            }
            m.set_active_by_id(cx, &selected);
        });
    }

    fn set_game_mode_from_dropdown(&mut self, cx: &mut Cx<'_>, id: &str) {
        let Some(style) = LobbyStyle::from_id(id) else { return };
        if style != self.lobby().team_style() {
            self.lobby_mut().set_team_style(style);
        }
        self.update_ringouts(cx, Some(style == LobbyStyle::FreeForAll));
        self.apply_team_caps(cx);
    }

    /// The columns' MaxPlayers and every column's empty slots: on the drop's click and on every style the lobby
    /// applies (a member's lobby follows the leader's pick).
    /// Deviation: the port's big matches; the build's team columns take 2 (its 1 vs 1 had 1) and its free-for-all
    /// column 4. Each column shows every place its team can take, empty ones included: 4 a team of two, 2 a team
    /// of three or four (`versus_cap`).
    fn apply_team_caps(&self, cx: &mut Cx<'_>) {
        let cap = versus_cap(self.lobby().teams().len());
        // (the third and fourth teams' columns are named after the row's own: `add_team_columns`)
        let more: Vec<WidgetId> =
            (2..4).filter_map(|t| cx.view.tree().find_opt(cx.w, &format!("WBP_CustomGameTeam_{t}"))).collect();
        let all: Vec<(WidgetId, usize)> = (0..3)
            .map(|i| (Self::team(cx, i), if i < 2 { cap } else { LobbyStyle::FreeForAll.cap() }))
            .chain(more.into_iter().map(|w| (w, cap)))
            .collect();
        for &(t, cap) in &all {
            cx.view.tree_mut().set_prop(t, "MaxPlayers", json!(cap));
        }
        for &(t, _) in &all {
            cx.visit::<CustomGameTeam, _>(t, |t, cx| t.update_empty_slot_visibility(cx, false, None));
        }
    }

    /// (the port's own) The Game Mode drop's items: Versus, the port's own, and the build's Free For All; the build's
    /// 1 vs 1 and Teams are left out (Versus holds both).
    fn offer_styles(cx: &mut Cx<'_>) {
        let d = Self::drop_menu(cx, "UI_DropGameMode");
        let items = cx.view.tree().props(d).get("Items").and_then(Value::as_array).cloned().unwrap_or_default();
        let versus = LobbyStyle::Versus.id();
        if items.iter().any(|i| i.get(P_ID).and_then(Value::as_str) == Some(versus)) {
            return;
        }
        let ffa = LobbyStyle::FreeForAll.id();
        let mut list = vec![own_item(custom_text::VERSUS, versus)];
        list.extend(items.into_iter().filter(|i| i.get(P_ID).and_then(Value::as_str) == Some(ffa)));
        cx.view.tree_mut().set_prop(d, "Items", Value::Array(list));
        cx.visit::<DropMenu, _>(d, |m, cx| {
            let selected = m.current_selected_id.clone();
            m.initialize(cx);
            m.set_active_by_id(cx, &selected);
        });
    }

    fn update_is_leader(&mut self, cx: &mut Cx<'_>) {
        let leader = self.can_edit();
        let join = cx.view.tree().find_in(find(cx, "Button_JoinPlayers"), "UI_Interactor");
        interactor::set_interactable(cx, join, !self.busy());
        for n in ["UI_DropGameMode", "UI_DropTime"] {
            let m = Self::main_interactor(cx, n);
            interactor::set_interactable(cx, m, leader);
        }
        let h = Self::hazards_interactor(cx);
        interactor::set_interactable(cx, h, leader);
        self.update_ringouts(cx, None);
        set_vis(cx, "SelectMapsButton", if leader { Vis::SelfHitTestInvisible } else { Vis::Collapsed });
        set_vis(cx, "ResetToDefaultsButton", Vis::Collapsed);
        let label = self.start_label();
        let b = find(cx, "Btn_StartMatch");
        cx.visit::<ButtonMain, _>(b, |b, cx| b.set_label(cx, &label));
        // Deviation: the leader's Start follows the start test here too (the build's turns it on and a later
        // UpdateStartMatchEnabled turns it off, which a local lobby's start order never reaches).
        let on = if leader { self.can_start(cx) } else { !self.busy() && self.lobby().has_ready_button() };
        Self::set_start_interactable(cx, on);
        let ctx = self.base.context.clone();
        self.update_context(cx, &ctx);
    }

    fn update_teams(&mut self, cx: &mut Cx<'_>) {
        self.hold_pictures(cx); // (the rows' cards follow the lobby)
        // UpdateTeams @5952: ToggleLoading(false, false), which plays LoadingDone from its start (the column fades
        // in again) on every native event.
        // Deviation: only while the cover is up (the lobby's first answer); any other change (a team switch, an
        // icon, a ready, a bot) redraws the rows it touches and nothing else (user request).
        if self.is_loading {
            self.toggle_loading(cx, false, false);
        }
        self.show_code(cx);
        let facts = self.facts();
        let (ffa, leader, slots, leader_id, players, teams) = {
            let l = self.lobby();
            (
                l.team_style() == LobbyStyle::FreeForAll,
                self.can_edit(),
                // (the port's own) Winner Stays On's seats take nobody but the line's: no empty slot
                if l.rules().options.rotation { 0 } else { l.get_available_player_slot_count() },
                l.leader_id().to_string(),
                l.players().into_iter().cloned().collect::<Vec<_>>(),
                l.teams().to_vec(),
            )
        };
        let tf = Self::team(cx, 2);
        wd(cx, tf).vis = if ffa { Vis::Visible } else { Vis::Collapsed };
        // (a block a team: the port's own third and fourth teams' in the row under the build's two)
        let more = !ffa && teams.len() > 2;
        if let (Some(row), Some(rest)) = (self.more_row, self.more_rest) {
            wd(cx, row).vis = if more { Vis::SelfHitTestInvisible } else { Vis::Collapsed };
            wd(cx, rest).vis = if more && teams.len() == 3 { Vis::Visible } else { Vis::Collapsed };
        }
        for t in 0..2 + self.more_teams.len() {
            let c = self.column(cx, t);
            let shown = !ffa && t < teams.len();
            wd(cx, c).vis = if shown { Vis::Visible } else { Vis::Collapsed };
            if shown {
                let (team, i) = (&teams[t], i32::try_from(t).expect("a team"));
                cx.view.tree_mut().set_prop(c, "MaxPlayers", json!(versus_cap(teams.len())));
                cx.visit::<CustomGameTeam, _>(c, |c, cx| {
                    c.set_low(cx, more);
                    c.populate(cx, leader, &leader_id, team, i, slots, &facts);
                });
            }
        }
        if ffa {
            cx.visit::<CustomGameTeam, _>(tf, |t, cx| t.populate(cx, leader, &leader_id, &players, -1, slots, &facts));
        }
        self.update_spectators(cx);
        self.show_rotation(cx);
        let ctx = self.base.context.clone();
        self.update_context(cx, &ctx);
    }

    /// UpdateSpectators: the block's slots (one UI_LobbySpectator each, `max(4, n)` of them, spectators first, the slot
    /// padding 20) and the switch (JoinSpectatorOrPlayer: Join Spectators while the local member is on a team or in the
    /// free-for-all, Join Players while a spectator; otherwise the last one stays).
    /// Deviation: the build shows the block when its native `IsSpectatorModeEnabled` says so; the port shows it in
    /// every online lobby (and in an offline one that holds a spectator), the lobby that can have them.
    fn update_spectators(&mut self, cx: &mut Cx<'_>) {
        let (show, spectators, leader_id, am_leader, my_id, on_team) = {
            let l = self.lobby();
            let my = l.my_id().to_string();
            let on_team = l.players().iter().any(|p| p.account_id == my);
            (
                l.online() || !l.spectators().is_empty(),
                l.spectators().to_vec(),
                l.leader_id().to_string(),
                self.can_edit(),
                my,
                on_team,
            )
        };
        let vis = if show { Vis::SelfHitTestInvisible } else { Vis::Collapsed };
        let beside_chat = self.chat.is_some();
        // (beside the chat the divider stays hidden and the switch shows with the box)
        set_vis(cx, "AddSpectatorsBox", vis);
        set_vis(cx, "SpectatorDivider", if beside_chat { Vis::Collapsed } else { vis });
        if beside_chat {
            set_vis(cx, "JoinSpectatorOrPlayer", vis);
            set_vis(cx, "SpectatorPanel", vis);
            let heading = find(cx, "SpectatorHeading");
            wd(cx, heading).text = custom_text::spectators_heading(spectators.len(), MAX_SPECTATORS);
        }
        // (WCG @21261: the divider's EXPERIMENTAL tag shows under the same test as the divider and the box)
        set_vis(cx, "UI_PM_Experimental", vis);
        let sw = find(cx, "JoinSpectatorOrPlayer");
        if on_team {
            wd(cx, sw).active = 0;
        } else if spectators.iter().any(|p| p.account_id == my_id) {
            wd(cx, sw).active = 1;
        }
        for w in std::mem::take(&mut self.spectator_slots) {
            MenuView::discard(cx, w);
        }
        if !show {
            return;
        }
        let at = find(cx, "SpectatorHorizontalBox");
        let me = cx.w;
        for i in 0..spectators.len().max(MIN_SLOTS) {
            let w = MenuView::create(cx, "UI_LobbySpectator");
            {
                let x = wd(cx, w);
                x.pad = Margin { l: SLOT_PADDING, t: SLOT_PADDING, r: SLOT_PADDING, b: SLOT_PADDING };
                if beside_chat {
                    x.row = (i / SLOTS_BESIDE_CHAT) as i32;
                    x.col = (i % SLOTS_BESIDE_CHAT) as i32;
                    (x.h_align, x.v_align) = (HAlign::Fill, VAlign::Fill);
                }
            }
            MenuView::add_child(cx, at, w, None);
            if beside_chat {
                cx.visit::<LobbySpectator, _>(w, |c, cx| c.as_bar(cx));
            }
            let s = spectators.get(i).cloned();
            cx.visit::<LobbySpectator, _>(w, |c, cx| {
                c.populate(cx, s.as_ref(), &leader_id, am_leader);
                c.invite_clicked.add(Handler { owner: me, id: G_SPEC_INVITE });
                c.kick_clicked.add(Handler { owner: me, id: G_SPEC_KICK });
                c.promote_clicked.add(Handler { owner: me, id: G_SPEC_PROMOTE });
            });
            self.spectator_slots.push(w);
        }
    }

    /// The Join Spectators / Join Players buttons (@28034 / @27911): JoinTeam(4) / JoinTeam(GetAvailableTeamIndex),
    /// then Start is not interactable and ToggleLoading(true, true) until the lobby answers.
    fn join_other_side(&mut self, cx: &mut Cx<'_>, spectators: bool) {
        let id = self.lobby().my_id().to_string();
        if spectators {
            self.lobby_mut().join_spectators(&id);
        } else {
            self.lobby_mut().join_players(&id);
        }
        Self::set_start_interactable(cx, false);
        self.toggle_loading(cx, true, true);
    }

    /// Btn_StartMatch of a player who is not the leader. The build: "Waiting for Lobby Leader", never interactable
    /// (UpdateIsLeader), and nothing in WBP_CustomGame makes a player ready.
    /// (the port's own) On an online lobby that button is the player's READY button; a local lobby has no such
    /// player.
    fn start_label(&self) -> String {
        let l = self.lobby();
        if self.waiting_to_watch() {
            custom_text::WAIT_TO_WATCH.into()
        } else if self.busy() {
            custom_text::MATCH_IN_PROGRESS.into()
        } else if l.am_i_leader() {
            "Start Match".into()
        } else if !l.has_ready_button() {
            "Waiting for Lobby Leader".into()
        } else if l.is_ready(l.my_id()) {
            "Cancel Ready".into()
        } else {
            "Ready".into()
        }
    }

    /// Recheck the enabled maps when starting: the split or player count may have changed since selection.
    fn start_maps(&self, cx: &Cx<'_>) -> Vec<String> {
        if self.lobby().net().is_some_and(NetLobby::has_proposal) {
            // The checks cover the whole rotation. A leader in the spectator seats may lack a stage.
            return self.lobby().enabled_maps().to_vec();
        }
        let bundle = &cx.view.bundle;
        Self::fitting_maps(self.lobby().rules(), &|m, s| map_plays(bundle, m, s))
    }

    /// Keep the build's filtering for standard maps. A downloaded stage can lose its last
    /// free start when another player joins. Leave that pick visible and require an edit.
    fn fitting_maps(rules: &LobbyRules, plays: &dyn Fn(&str, MatchShape) -> bool) -> Vec<String> {
        let maps = rules.match_maps(plays);
        let packages = |list: &[String]| list.iter().filter(|m| mvs_protocol::agreement::package_map(m)).count();
        if maps.len() < rules.enabled_maps.len() && packages(&maps) != packages(&rules.enabled_maps) {
            return Vec::new();
        }
        maps
    }

    /// (the port's own) The leader's game sends the enabled maps the lobby's style makes available (`lobby_map_fits`)
    /// where some are not: after a team style change (a Free For All drops the 1 vs 1 maps), and as the lobby starts
    /// (a lobby made before this rule). None left: the lobby's first map (`LobbyRules::default`), when it fits.
    /// Each kept map keeps its weather pick.
    /// Unverified: the build's lobby leaves the maps to the backend (SetTeamStyle sends the style alone), whose
    /// rule is not in the build.
    fn keep_fitting_maps(&mut self, cx: &Cx<'_>) {
        let Some(l) = self.lobby.as_ref().filter(|l| l.am_i_leader()) else { return };
        if l.net().is_some_and(NetLobby::has_proposal)
            || l.enabled_maps().iter().any(|m| mvs_protocol::agreement::package_map(m))
        {
            // Missing or incompatible picks stay visible until the leader explicitly edits the rotation.
            return;
        }
        let style = l.team_style();
        let bundle = &cx.view.bundle;
        let enabled = l.enabled_maps();
        let shape = l.rules().match_shape();
        let mut kept: Vec<String> = enabled
            .iter()
            .filter(|m| lobby_map_fits(bundle, m, style) || (shape.big && map_plays(bundle, m, shape)))
            .cloned()
            .collect();
        if kept.len() == enabled.len() {
            return;
        }
        if kept.is_empty() {
            kept =
                LobbyRules::default().enabled_maps.into_iter().filter(|m| lobby_map_fits(bundle, m, style)).collect();
        }
        let picks: Vec<_> = kept.iter().map(|m| (m.clone(), l.weather_of(m))).collect();
        self.set_map_picks(&picks);
    }

    /// (the port's own) The start blockers of the port's own with the lobby's, in the order shown (the last one):
    /// a match with no enabled map that holds it (`start_maps`) first, so it shows once the build's are gone; a match with no
    /// human player last, over the build's. A lobby whose humans all joined the spectators would start a match of
    /// bots with no peer to run it (the host core refuses that start too).
    fn start_blockers(&self, cx: &Cx<'_>) -> Vec<&'static str> {
        let l = self.lobby();
        let mut out = Vec::new();
        if self.start_maps(cx).is_empty() && !l.enabled_maps().is_empty() {
            out.push(custom_text::BLOCKER_NO_BIG_MAP);
        }
        out.extend(l.get_start_match_blockers());
        // The network service also hosts offline rooms. Only a connected room may skip
        // rules that the seated players do not share.
        if self.local()
            && let Some(problem) = cx.view.rule_library.blocker(l.selected_rules(), l.rules())
        {
            out.push(problem);
        }
        if l.players().iter().all(|p| p.is_bot) {
            out.push(custom_text::BLOCKER_NO_PLAYER);
        }
        out
    }

    /// The leader's start may go out: the lobby's own test and no blocker of the port's.
    fn can_start(&self, cx: &Cx<'_>) -> bool {
        self.lobby().can_start_match() && self.start_blockers(cx).is_empty()
    }

    /// Who the start waits for: the players not ready.
    fn waiting_line(&self) -> String {
        let l = self.lobby();
        let players = l.players();
        let names: Vec<&str> =
            players.iter().filter(|p| !p.is_bot && !l.is_ready(&p.account_id)).map(|p| p.username.as_str()).collect();
        custom_text::waiting_for(&names)
    }

    /// The last blocker of the list is the one shown.
    fn update_start_match_enabled(&mut self, cx: &mut Cx<'_>) {
        // (Winner Stays On's stop: its own words over the Start button, `show_rotation`)
        if self.lobby().rules().stop.is_some() {
            self.stop_shown = None;
            return self.show_rotation(cx);
        }
        let label = self.start_label();
        let b = find(cx, "Btn_StartMatch");
        cx.visit::<ButtonMain, _>(b, |b, cx| b.set_label(cx, &label));
        if self.busy() {
            set_vis(cx, "ErrorInfoText", Vis::Hidden);
            Self::set_start_interactable(cx, false);
            return;
        }
        let (leader, ready_button) = (self.lobby().am_i_leader(), self.lobby().has_ready_button());
        let (blockers, can) = (self.start_blockers(cx), self.can_start(cx));
        if leader {
            // Deviation: the players not ready are named, where the build says "Not all players are ready".
            let line = self.lobby().net().and_then(NetLobby::content_blocker).or_else(|| {
                blockers.last().map(|b| if *b == BLOCKER_NOT_READY { self.waiting_line() } else { (*b).to_string() })
            });
            let error = find(cx, "ErrorInfoText");
            let w = wd(cx, error);
            match line {
                Some(t) => {
                    w.vis = Vis::SelfHitTestInvisible;
                    w.text = t;
                }
                None => w.vis = Vis::Hidden,
            }
            Self::set_start_interactable(cx, can);
        } else {
            // (the line of one who led the lobby until now)
            let error = find(cx, "ErrorInfoText");
            wd(cx, error).vis = Vis::Hidden;
            Self::set_start_interactable(cx, ready_button);
        }
        let ctx = self.base.context.clone();
        self.update_context(cx, &ctx);
    }

    fn toggle_loading(&mut self, cx: &mut Cx<'_>, is_loading: bool, force: bool) {
        if !force && is_loading && self.loaded {
            return;
        }
        self.is_loading = is_loading;
        let indicator = find(cx, "LoadingIndicator");
        if is_loading {
            let w = wd(cx, indicator);
            w.opacity = 1.0;
            w.vis = Vis::Visible;
            return;
        }
        let me = cx.w;
        cx.view.play(me, "LoadingDone", false, 1.0);
        if self.hiding {
            return;
        }
        self.hiding = true;
        cx.view.delay(0.0, Handler { owner: me, id: R_LOADING_WAIT });
    }

    /// The `wait` loop of ToggleLoading's end.
    fn loading_wait(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        if cx.view.is_animation_playing(me, "LoadingDone") {
            cx.view.delay(0.0, Handler { owner: me, id: R_LOADING_WAIT });
            return;
        }
        self.hiding = false;
        let indicator = find(cx, "LoadingIndicator");
        wd(cx, indicator).vis = Vis::Collapsed;
        let v = find(cx, "VerticalBox_101");
        wd(cx, v).opacity = 1.0;
        if !self.is_loading {
            self.loaded = true;
        }
    }

    /// (the port's own; pictures.rs) While the lobby is up: the tiles of what it leads to (the bot's character
    /// selector and the pre-match screen: the roster's portraits; the map selector's maps, the thumbnails among
    /// them). Let go when the lobby goes (destruct).
    fn hold_pictures(&mut self, cx: &mut Cx<'_>) {
        let mut names: Vec<String> = Vec::new();
        let l = self.lobby();
        for p in l.players() {
            if p.is_bot
                && let Some(f) = cx.view.fighters().get(&p.character)
            {
                names.push(skin_by_name(Some(f), &p.skin).map_or(&f.skin.icon, |s| &s.icon).clone());
            }
        }
        names.extend(cx.view.roster().iter().map(|r| r.portrait.clone()));
        let selected =
            l.enabled_maps().iter().take(MAP_THUMBNAILS).filter(|n| n.starts_with(mvs_stage::package::MAP_PREFIX));
        for m in cx.view.offline_maps().iter().chain(selected) {
            if let Some(i) = cx.view.map(m) {
                names.push(i.data.texture);
            }
        }
        names.retain(|n| !n.is_empty());
        cx.view.hold_pictures(PICTURES_LOBBY, names.iter().map(String::as_str));
    }

    /// UpdateMaps @15118 -> UpdateMapGrid(EnabledMaps, GetAllMapsForContext, AmILeader): the grid is made anew, a
    /// thumbnail per enabled map. (the port's own) Each tells the leader's weather pick of its map: a change of the
    /// picks comes with the same `EnabledMapsUpdated` as a change of the maps.
    fn update_maps(&mut self, cx: &mut Cx<'_>, enabled: &[String]) {
        for w in std::mem::take(&mut self.map_thumbs) {
            MenuView::discard(cx, w);
        }
        self.cached_selected_maps.clear();
        self.hold_pictures(cx);
        let bx = find(cx, "MapWrapBox");
        for (index, name) in enabled.iter().enumerate() {
            if index >= MAP_THUMBNAILS {
                if cx.view.bundle.menu.as_ref().is_some_and(|m| m.maps.contains_key(name)) {
                    self.cached_selected_maps.push(name.clone());
                }
                continue;
            }
            let m = cx.view.map(name);
            let weather = self.lobby.as_ref().map(|l| l.weather_of(name)).unwrap_or_default();
            let w = MenuView::create(cx, "WBP_CustomGameMapThumbnail");
            let known = m.is_some();
            let missing = self
                .lobby()
                .net()
                .and_then(|l| l.proposed_stage(name))
                .map(|s| s.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| name.clone());
            cx.visit::<CustomGameMapThumbnail, _>(w, |t, _| {
                t.map_data = m;
                t.missing_name = missing;
                t.weather = weather;
            });
            MenuView::add_child(cx, bx, w, None);
            self.map_thumbs.push(w);
            if known {
                self.cached_selected_maps.push(name.clone());
            }
        }
        if enabled.len() > MAP_THUMBNAILS {
            let w = MenuView::create(cx, "WBP_CustomGameMapThumbnail");
            cx.visit::<CustomGameMapThumbnail, _>(w, |t, _| {
                t.missing_name = custom_text::stage_more(enabled.len() - MAP_THUMBNAILS);
            });
            MenuView::add_child(cx, bx, w, None);
            self.map_thumbs.push(w);
        }
    }

    /// SelectMapsButton OnClick @15203: the map picker in its multi select mode, over the maps of the three custom
    /// rotations (GetSoftMaps([6, 5, 7])); the rotation of the lobby's style (SelectedRotation) says which are
    /// available (`lobby_map_fits`), the others shown and closed, a pick of them not ticked (UI_LAB_MapSelector
    /// OnMapGridPopulated @5119). Accept -> SetMaps; the echo redraws the grid.
    /// Deviation: the port's stage select screen stands in for UI_LAB_MapSelector, the picked stage drawn behind it;
    /// its Confirm button is the build's Accept and its Back the build's cancel.
    /// (the port's own big matches) A lobby of more than four players closes the maps whose stage has no start for
    /// each (`map_plays`), the maps its start would pass over; the start still checks the lobby it has then.
    fn select_maps(&mut self, cx: &mut Cx<'_>) {
        let style = self.lobby().team_style();
        let shape = self.lobby().rules().match_shape();
        let maps = if shape.big { cx.view.multiplayer_maps() } else { cx.view.soft_maps(&LOBBY_MAP_ROTATIONS) };
        let fits = |m: &String| {
            // Online the room can skip a rule that the seated players do not share.
            if self.local()
                && !self.lobby().selected_rules().is_empty()
                && !(cx.view.rule_library.supports)(self.lobby().selected_rules(), m)
            {
                return false;
            }
            if shape.big || m.starts_with(mvs_stage::package::MAP_PREFIX) {
                map_plays(&cx.view.bundle, m, shape)
            } else {
                lobby_map_fits(&cx.view.bundle, m, style)
            }
        };
        let closed = maps.iter().filter(|m| !fits(m)).cloned().collect();
        let spec = StageSpec {
            maps,
            closed,
            picked: self.cached_selected_maps.clone(),
            big: shape.big,
            multi: true,
            max_picks: self.lobby().online().then_some(mvs_protocol::agreement::MAX_STAGES),
            rules: Self::rules_line(self.lobby().rules()),
            accept: Some(custom_text::CONFIRM_WORD),
            backdrop: true,
            weather: true,
            ..StageSpec::default()
        };
        let me = cx.w;
        let Some(w) = stage_select::open(cx, spec) else { return };
        let skipped = self.skipped_stages();
        cx.visit::<StageSelect, _>(w, |m, cx| {
            m.set_skipped(cx, skipped);
            self.stage_edit = m.board().and_then(|b| self.hidden_stages(b));
            m.accepted_event.add(Handler { owner: me, id: G_MAPS_SELECTED });
            m.canceled_event.add(Handler { owner: me, id: G_MAPS_CANCELED });
        });
    }

    /// The stage select screen shows what decides the match, including shared lives for three or four teams.
    fn rules_line(r: &LobbyRules) -> String {
        let style = match r.team_style {
            LobbyStyle::FreeForAll => custom_text::RULES_FFA.to_string(),
            LobbyStyle::Versus => r.teams.iter().map(|t| t.len().max(1).to_string()).collect::<Vec<_>>().join(" vs "),
        };
        let count = r.num_ringouts_for_win;
        let objective = if r.requires_time_limit() {
            custom_text::HIGHEST_SCORE_WINS.to_string()
        } else if r.options.stocks {
            custom_text::stocks(count)
        } else if r.team_count() > 2 {
            custom_text::team_lives(count)
        } else {
            custom_text::ringouts(count)
        };
        custom_text::rules_line(&[style, objective, custom_text::match_time(r.match_duration)])
    }

    /// The settings modals' state.
    fn lobby_view(&self) -> LobbyView {
        let l = self.lobby();
        // The settings modal's art is by ETeamStyle; the lobby's own style picks it, as the match's is only known at
        // the start.
        // Deviation: a Versus lobby shows the Teams art (1) whatever its split; the build's 1 vs 1 lobby showed its
        // own (0).
        let art = match l.team_style() {
            LobbyStyle::Versus => 1,
            LobbyStyle::FreeForAll => 2,
        };
        LobbyView {
            revision: l.rules().revision,
            players: super::custom_settings::players(l.rules()),
            ringouts: l.num_ringouts_for_win(),
            seconds: l.rules().match_duration,
            hazards: l.rules().allow_hazards,
            stages: l.enabled_maps().len(),
            timed: l.rules().requires_time_limit(),
            leader: self.can_edit(),
            team_style: art,
            options: mvs_protocol::lobby_rules::LobbyOptions {
                physics: l.net().map_or(l.options().physics, NetLobby::shown_physics),
                ..*l.options()
            },
            online: l.online() && !self.local(),
        }
    }

    /// The player inventory can arrive separately from the settings echo.
    fn sync_mods(&mut self, cx: &Cx<'_>, settings: &mut CustomGameSettings) -> bool {
        let Some((lobby, session)) =
            self.lobby().net().zip(cx.view.session.online.session.as_ref()).filter(|_| self.loaded && !self.local())
        else {
            if self.mods_view.take().is_none() {
                return false;
            }
            settings.mods.clear();
            settings.mod_notice = None;
            return true;
        };
        if self.mods_view.as_ref().is_some_and(|v| v.matches(session, lobby)) {
            return false;
        }
        let report = ModsView::new(session, lobby);
        settings.mods = report.rows();
        settings.mod_notice = report.notice();
        self.mods_view = Some(report);
        true
    }

    fn header_context(&self, cx: &mut Cx<'_>, ctx: &str) {
        if let Some(b) = self.settings_button {
            let hit = cx.view.tree().find_in(b, "UI_Interactor");
            batch_set_context(cx, &[hit], ctx);
            // The pointer stays on the opener. Let the first D-pad press start on Overview.
            if let Some(state) = cx.view.manager.interactor_mut(hit) {
                state.navigable = ctx == self.base.context;
            }
        }
    }

    fn show_settings(&mut self, cx: &mut Cx<'_>) {
        if cx.view.manager.get_modal(SETTINGS_MODAL).is_some() {
            Manager::dismiss_modal(cx, SETTINGS_MODAL);
            return;
        }
        let Some(w) = Manager::show_modal(cx, "CustomGameSettings", SETTINGS_MODAL, "", "") else { return };
        // Keep the entire lobby shell in place, including the header, global nav and backdrop.
        // Leave VerticalBox_101 to the loading animation and swap just the controls inside it.
        set_vis(cx, "HorizontalBox_281", Vis::Hidden);
        self.settings_seen = Some(cx.now());
        self.mods_view = None;
        if let Some(mark) = self.settings_dot {
            wd(cx, mark).vis = Vis::Collapsed;
        }
        let view = self.lobby_view();
        let me = cx.w;
        cx.visit::<CustomGameSettings, _>(w, |s, cx| {
            self.header_context(cx, &s.get_modal_context());
            s.on_option.add(Handler { owner: me, id: G_OPTION });
            s.on_mod.add(Handler { owner: me, id: G_MOD_CHANGED });
            self.sync_mods(cx, s);
            s.rules.sync(self.lobby());
            s.rules.changed.add(Handler { owner: me, id: G_CUSTOM_RULES });
            s.bind(cx, view);
        });
    }

    /// Refresh the settings board (an options change, a new leader).
    fn refresh_settings(&mut self, cx: &mut Cx<'_>) {
        let view = self.lobby_view();
        let changed = self.last_settings.replace(view).is_some_and(|old| old != view);
        if let Some(mark) = self.settings_dot {
            if self.lobby().am_i_leader() || cx.view.manager.get_modal(SETTINGS_MODAL).is_some() {
                wd(cx, mark).vis = Vis::Collapsed;
            } else if changed {
                wd(cx, mark).vis = Vis::HitTestInvisible;
            }
        }
        if let Some(w) = cx.view.manager.get_modal(SETTINGS_MODAL) {
            cx.visit::<CustomGameSettings, _>(w, |s, cx| {
                self.sync_mods(cx, s);
                s.rules.sync(self.lobby());
                s.refresh(cx, Some(view));
            });
        }
    }

    /// The Leave button: a confirmation while others are in the lobby, then LeaveConfirmed (the lobby is left as the
    /// widget goes). Unverified: the player count the dialog starts at is not decoded; here it is two.
    fn leave(&mut self, cx: &mut Cx<'_>) {
        if self.lobby().players().len() + self.lobby().spectators().len() < 2 {
            let id = self.base.modal_id.clone();
            Manager::dismiss_modal(cx, &id);
            return;
        }
        if Manager::is_dialog_active(cx.view) {
            return;
        }
        let d = Manager::show_dialog(
            cx,
            DialogParams {
                title: "Are you sure you want to leave the lobby?".into(),
                button_left_label: "Yes".into(),
                button_right_label: "No".into(),
                ..DialogParams::default()
            },
        );
        let me = cx.w;
        if let Some(dl) = cx.view.dialog(d) {
            dl.button_left_clicked().add(Handler { owner: me, id: G_LEAVE_CONFIRMED });
        }
    }

    /// The Start (or READY) button's click.
    pub fn start_clicked(&mut self, cx: &mut Cx<'_>) {
        let i = Self::start_interactor(cx);
        if self.busy() || !cx.view.manager.interactor(i).is_some_and(|s| s.get_interactable()) {
            return;
        }
        for n in LOBBY_DROPS {
            let d = Self::drop_menu(cx, n);
            cx.visit::<DropMenu, _>(d, |d, cx| d.close(cx));
        }
        Self::set_start_interactable(cx, false);
        // not the leader: the READY button, off until the lobby's answer (update_start_match_enabled)
        if self.lobby().has_ready_button() {
            let on = !self.lobby().is_ready(self.lobby().my_id());
            self.lobby_mut().set_ready(on);
            return;
        }
        let maps = self.start_maps(cx);
        if !self.can_start(cx) || maps.is_empty() {
            return;
        }
        // A spectating leader may wait for picks or miss this round. Keep the lobby visible until
        // the host admits this watcher, the same as for a spectator who does not lead.
        if self.lobby().online() && self.lobby().rules().is_spectator(self.lobby().my_id()) {
            self.sync_weathers(cx);
            self.lobby_mut().start_match(maps);
            return;
        }
        // CG@17287: the Game Mode drop off; CG@17346-17556: the fade to black, which stays over the 1.0 s before the
        // match opens
        let m = Self::main_interactor(cx, "UI_DropGameMode");
        interactor::set_interactable(cx, m, false);
        Manager::transition(
            cx,
            TransitionParams { kind: 0, level_options: "Lobby".into(), ..TransitionParams::default() },
        );
        self.sync_weathers(cx);
        self.lobby_mut().start_match(maps);
        self.start_wait = Some(cx.now());
    }

    fn on_team_event(&mut self, cx: &mut Cx<'_>, team: usize, kind: u32, arg: &dyn Any) {
        if self.busy() && kind != K_INVITE {
            return;
        }
        match kind {
            K_KICK => {
                if let Some(id) = arg.downcast_ref::<String>() {
                    Self::action(cx);
                    self.lobby_mut().kick_player(id);
                    // (WCG @28094-28153) ToggleLoading(true, true) as a join's
                    self.toggle_loading(cx, true, true);
                }
            }
            K_PROMOTE => {
                if let Some(id) = arg.downcast_ref::<String>() {
                    Self::action(cx);
                    self.lobby_mut().promote_new_leader(id);
                    // (WCG @28189)
                    self.toggle_loading(cx, true, true);
                }
            }
            K_BOT_SETTINGS => {
                if let Some((id, character, difficulty, skin)) = arg.downcast_ref::<(String, String, i32, String)>() {
                    self.lobby_mut().update_settings_for_bot(id, character, *difficulty, skin);
                }
            }
            // SwitchTo1 @9904 / SwitchTo0 @10521: JoinTeam, then the row goes to the other column's box at once
            // (@9919 / @10536, padding Bottom 40), the two CachedNumPlayers follow and both columns redo their empty
            // slots without the bot buttons; Btn_StartMatch off, with no ToggleLoading (the cover is for kick,
            // promote, the bots and the Join buttons). The row stays in the old column's rows: at the echo that
            // column removes it and the new one makes its own. The free-for-all column's rows have no handler here.
            // (the port's own) of three or four teams, the next team's column (the last's: the first's)
            K_SWITCH => {
                let Some((id, row)) = arg.downcast_ref::<(String, WidgetId)>() else { return };
                let Some(from) = Self::team_of_event(team) else { return };
                let to = Self::switch_to(self.lobby().teams(), from);
                self.lobby_mut().join_team(id, to);
                let (this, other) = (self.column(cx, from), self.column(cx, to));
                cx.view.tree_mut().remove(*row);
                if let Some(cell) = cx.visit::<CustomGameTeam, _>(other, |t, _| t.cell()) {
                    fit_cell(cx, *row, cell);
                }
                let bx = cx.view.tree().find_in(other, "CustomGamePlayers");
                cx.view.tree_mut().add(bx, *row);
                cx.visit::<CustomGameTeam, _>(this, |t, cx| {
                    t.cached_num_players = t.cached_num_players.saturating_sub(1);
                    t.update_empty_slot_visibility(cx, false, None);
                });
                cx.visit::<CustomGameTeam, _>(other, |t, cx| {
                    t.cached_num_players += 1;
                    t.update_empty_slot_visibility(cx, false, None);
                });
                Self::set_start_interactable(cx, false);
            }
            K_ADD_BOT => {
                if let Some((character, skin)) = arg.downcast_ref::<(String, String)>() {
                    Self::action(cx);
                    // (the free-for-all column's: the second team's list, as the build's)
                    self.lobby_mut().add_bot(Self::team_of_event(team).unwrap_or(1), character, skin, 4);
                }
            }
            K_INVITE if !self.local() => self.show_invite_dialog(cx, false),
            _ => {}
        }
    }
}

impl Modal for CustomGame {
    fn pre_show(&mut self, cx: &mut Cx<'_>, id: &str) {
        self.base.pre_show(cx, id);
        // (the port's own) the room code masked again each time the lobby opens
        self.code_shown = false;
        Self::set_start_interactable(cx, false);
        self.toggle_loading(cx, true, false);
        let v = find(cx, "VerticalBox_101");
        wd(cx, v).opacity = 0.0;
    }

    fn post_show(&mut self, cx: &mut Cx<'_>, _instructions: &str, _extra_data: &str) {
        let me = cx.w;
        Self::offer_styles(cx);
        let d = Self::drop_menu(cx, "UI_DropRingouts");
        offer_more_ringouts(cx, d);
        let scroll = find(cx, "scrollContainer");
        let mut list: Vec<WidgetId> = LOBBY_DROPS.iter().map(|n| Self::main_interactor(cx, n)).collect();
        list.push(Self::hazards_interactor(cx));
        let sm = find(cx, "SelectMapsButton");
        list.push(cx.view.tree().find_in(sm, "UI_Interactor"));
        batch_set_scroll_box(cx, &list, scroll);
        let guid = cx.view.manager.new_guid();
        self.update_context(cx, &guid);
        for (n, id) in
            [("UI_DropGameMode", G_DROP_MODE), ("UI_DropRingouts", G_DROP_RINGOUTS), ("UI_DropTime", G_DROP_TIME)]
        {
            let d = Self::drop_menu(cx, n);
            cx.visit::<DropMenu, _>(d, |d, _| d.on_click.add(Handler { owner: me, id }));
        }
        let h = find(cx, "Toggle_Hazards");
        cx.visit::<ToggleSwitch, _>(h, |t, _| t.on_toggle_changed.add(Handler { owner: me, id: G_HAZARDS }));
        for (n, id) in [("CancelCustomGameButton", G_LEAVE), ("SelectMapsButton", G_SELECT_MAPS)] {
            let b = find(cx, n);
            cx.visit::<ButtonSecondary, _>(b, |b, _| b.on_click.add(Handler { owner: me, id }));
        }
        for (n, id, key) in [
            ("Button_JoinSpectators", G_JOIN_SPECTATORS, KEY_JOIN_SPECTATORS),
            ("Button_JoinPlayers", G_JOIN_PLAYERS, KEY_JOIN_PLAYERS),
        ] {
            let label = cx.view.game_text(key).to_string();
            let b = find(cx, n);
            cx.visit::<ButtonSecondary, _>(b, |b, cx| {
                b.init(cx, &label);
                b.on_click.add(Handler { owner: me, id });
            });
        }
        let st = find(cx, "Btn_StartMatch");
        cx.visit::<ButtonMain, _>(st, |b, _| b.on_click.add(Handler { owner: me, id: G_START }));
        for i in 0..3 {
            let t = Self::team(cx, i);
            cx.visit::<CustomGameTeam, _>(t, |t, _| {
                t.on_kick_player_clicked.add(Handler { owner: me, id: team_h(i, K_KICK) });
                t.on_promote_new_leader_clicked.add(Handler { owner: me, id: team_h(i, K_PROMOTE) });
                t.on_bot_settings_change_requested.add(Handler { owner: me, id: team_h(i, K_BOT_SETTINGS) });
                t.on_join_team_clicked.add(Handler { owner: me, id: team_h(i, K_SWITCH) });
            });
            for s in slots_of(cx, t) {
                cx.visit::<CustomGamePlayer, _>(s, |p, _| {
                    p.add_bot_dispatch.add(Handler { owner: me, id: team_h(i, K_ADD_BOT) });
                    p.invite_player_clicked.add(Handler { owner: me, id: team_h(i, K_INVITE) });
                });
            }
        }
        self.add_team_columns(cx);
        self.add_code_button(cx);
        self.add_code_view(cx);
        self.add_settings_button(cx);
        self.add_sit_button(cx);
        self.add_name_button(cx);
        self.add_link_line(cx);
        self.show_link(cx);
        if self.lobby().online() {
            self.add_chat(cx);
        }
        cx.view.delay(0.2, Handler { owner: me, id: R_UNFOCUS_MODE });
        // a lobby made or joined (not the return to an open one after its match) ends a full party
        // Deviation: the build leaves the party only on an invite's join (PGI OnJoinCustomLobbyResult @109848
        // RemakeParty); the port leaves on making a lobby too (the user's rule; native StartCustomGameLobby unread).
        if self.lobby().net().is_some_and(|n| !n.is_open()) {
            Self::leave_full_party(cx);
        }
        self.lobby_mut().start();
        self.flush(cx);
    }

    fn pre_dismiss(&mut self, cx: &mut Cx<'_>) {
        self.base.pre_dismiss(cx);
    }

    fn post_dismiss(&mut self, cx: &mut Cx<'_>) {
        self.base.post_dismiss(cx);
    }

    /// Not a cancel (the sidebar's back button, "globalnavstepback"): straight to the leave step (@19316); a cancel
    /// would first give an open social panel its step back (not ported).
    fn request_dismiss(&mut self, cx: &mut Cx<'_>, _reason: &str, _from_cancel: bool) {
        self.leave(cx);
    }

    fn get_modal_context(&self) -> String {
        self.base.get_modal_context()
    }
}

impl Controller for CustomGame {
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        for n in ["UI_PM_Experimental", "SpectatorDivider", "AddSpectatorsBox"] {
            set_vis(cx, n, Vis::Collapsed);
        }
        let ffa = Self::team(cx, 2);
        cx.visit::<CustomGameTeam, _>(ffa, |t, cx| t.as_grid(cx));
        let sb = find(cx, "scrollContainer");
        cx.view.manager.register_scrollbox(sb);
        // Deviation: both scroll boxes clip to their bounds as the build's do, but their content (the inputs, the team
        // columns) fills the width, so a hover outline at its edge was cut. The clip reaches `CLIP_BLEED` past both
        // sides (the port's own).
        for n in ["scrollContainer", "AddPlayerScrollContainer"] {
            let b = find(cx, n);
            wd(cx, b).clip_bleed = CLIP_BLEED;
        }
        let me = cx.w;
        cx.view.manager.on_submit3.add(Handler { owner: me, id: G_SUBMIT3 });
        cx.view.manager.on_key_input.add(Handler { owner: me, id: G_KEY });
        // back from a match: the lobby it was started from (an online one only while its connection lasted)
        let kept_net = lobby::take_kept_net().filter(|k| k.alive());
        // (Lobby.kept of a local lobby: the session's, put there by the match's end or the pre-match's Back to Lobby;
        // taken, so a later main menu does not open the custom game again)
        let kept_local = cx.view.session.lobby.take();
        let join = lobby::take_pending_join();
        let (connected, my_id, can_join, compat, name) = {
            let o = &cx.view.session.online;
            (o.connected, o.me.clone(), o.can_join, o.compat.clone(), o.name.clone())
        };
        self.was_connected = connected;
        // (Lobby.kept is one lobby, local or online: the kept one is shown again unless an invitation's join waits)
        let mut chosen = match (kept_net, kept_local) {
            (Some(k), _) if join.is_none() => Lobby::Net(k),
            (None, Some(l)) if join.is_none() => Lobby::Local(l),
            (kept_net, _) => {
                if let Some(mut k) = kept_net {
                    k.leave();
                    for c in k.take_cmds() {
                        cx.online(c);
                    }
                }
                // (a code's join needs only the net process: a direct host's code is joined whatever the sign-in;
                // the port's own: so does a lobby of this player's, which the service hosts locally with no
                // connection up)
                if can_join {
                    Lobby::Net(Box::new(NetLobby::new(&my_id, join, &compat, &name)))
                } else {
                    // Unverified: the lobby's local name is the player's profile name in the build; the port has
                    // none yet (the online name stands for it when one is chosen).
                    Lobby::Local(Box::new(LocalLobby::new("Player")))
                }
            }
        };
        if let Lobby::Local(l) = &mut chosen
            && !name.is_empty()
        {
            l.set_local_name(&name);
        }
        let mut lobby = chosen;
        lobby.attach();
        self.lobby = Some(lobby);
    }

    fn construct(&mut self, cx: &mut Cx<'_>) {
        // CanvasPanel_0's slot ZOrders: the nav and the social panel 1, over the full-anchor page drawn after them
        // (at 0 the page took the social tab's clicks)
        slot_z_order(cx, &["WBP_GlobalNav_CustomGame", "UI_SocialPanel_CustomGame"], 1);
        Self::fill(cx);
    }

    fn tick(&mut self, cx: &mut Cx<'_>, dt: f64) {
        Self::fill(cx);
        if self.lobby.is_none() {
            return;
        }
        let mut state = (cx.view.manager.random() * 4_294_967_296.0) as u64 | 1;
        let mut random = move || {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            (state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
        };
        let online = self.lobby().online();
        let view = if online { cx.view.session.online.clone() } else { OnlineView::default() };
        // Online going off ends a lobby on the chosen backend.
        let lost = self.was_connected && !view.connected && online;
        self.was_connected = view.connected;
        if lost && let Some(n) = self.lobby_mut().net_mut().filter(|n| n.on_chosen()) {
            n.connection_lost();
        }
        let was_busy = self.busy();
        let events = self.lobby_mut().take_events(&view, &mut random);
        if was_busy != self.busy() {
            self.update_is_leader(cx);
        }
        for e in events {
            if self.lobby.is_none() {
                return;
            }
            self.on_event(cx, e);
        }
        self.flush(cx);
        if self.start_wait.is_some_and(|t| cx.now() - t > START_WAIT) {
            self.start_failed(cx);
        }
        self.fade_back_in(cx);
        self.show_link(cx);
        self.show_title(cx);
        if let Some(w) = cx.view.manager.get_modal(SETTINGS_MODAL) {
            self.settings_seen = Some(cx.now());
            cx.visit::<CustomGameSettings, _>(w, |s, cx| {
                if self.sync_mods(cx, s) {
                    s.refresh(cx, Some(self.lobby_view()));
                }
            });
        } else {
            self.mods_view = None;
            if let Some(seen) = self.settings_seen {
                let t = (1. - (cx.now() - seen) / 0.15).clamp(0., 1.);
                let body = find(cx, "HorizontalBox_281");
                if wd(cx, body).vis == Vis::Hidden {
                    self.header_context(cx, &self.base.context);
                }
                let w = wd(cx, body);
                w.vis = Vis::SelfHitTestInvisible;
                w.opacity = 1. - t * t;
                w.transform.translation[0] = -16. * t * t;
                if t == 0. {
                    self.settings_seen = None;
                }
            }
        }
        if self.stop_ends.is_some() {
            self.show_rotation(cx);
        }
        if let Some(mut c) = self.chat.take() {
            c.tick(cx, dt);
            self.chat = Some(c);
        }
    }

    fn destruct(&mut self, cx: &mut Cx<'_>) {
        let sb = find(cx, "scrollContainer");
        cx.view.manager.unregister_scrollbox(sb);
        let me = cx.w;
        cx.view.manager.on_submit3.remove(Handler { owner: me, id: G_SUBMIT3 });
        // The room's dialogs belong to it even when an invitation opens another room over them.
        Manager::dismiss_modal(cx, "socialInvite");
        Manager::dismiss_modal(cx, stage_select::MODAL_ID);
        Manager::dismiss_modal(cx, SPECTATE_MODAL);
        Manager::dismiss_modal(cx, SETTINGS_MODAL);
        Manager::dismiss_modal(cx, NAME_MODAL);
        // The leave prompt belongs to this lobby. Other prompts can belong to the menu.
        for id in cx.view.manager.dialog_stack.clone() {
            if let Some(d) = cx.view.dialog(id)
                && !d.is_exiting()
                && d.button_left_clicked().handlers().iter().any(|h| h.owner == me)
            {
                cx.visit_dyn(id.0, |c, cx| {
                    if let Some(d) = c.as_dialog() {
                        d.exit(cx);
                    }
                });
            }
        }
        cx.view.manager.on_key_input.remove(Handler { owner: me, id: G_KEY });
        if let Some(c) = self.chat.take() {
            c.destroy(cx);
        }
        // (the port's own) the page closed (a lost connection, a kick) while its start was unanswered or its fade in
        // owed: the menu under it is not left black
        if self.start_wait.is_some() || self.fade_in_owed {
            Manager::clear_transition(cx);
        }
        if let Some(l) = self.lobby.as_mut() {
            l.detach();
            // LeaveCustomGameLobby, unless a match is starting: the lobby is kept for the return
            l.leave();
        }
        self.flush(cx);
        cx.view.release_pictures(PICTURES_LOBBY);
        // Restore Homescreen Context
        if let Some(h) = live(cx, "UI_Homescreen_v2").pop() {
            cx.visit::<Homescreen, _>(h, |h, cx| h.update_context(cx));
        }
        Manager::unfocus_all(cx, 0);
        for n in live(cx, "WBP_GlobalNav") {
            cx.visit::<GlobalNav, _>(n, |n, _| n.refresh_context_paused = false);
        }
    }

    fn resume(&mut self, cx: &mut Cx<'_>, id: u32) {
        match id {
            R_UNFOCUS_MODE => {
                let m = Self::main_interactor(cx, "UI_DropGameMode");
                interactor::set_focused(cx, m, false);
            }
            R_LOADING_WAIT => self.loading_wait(cx),
            R_START => self.begin_match(cx),
            R_SHOW_CODE => self.show_code_text(cx),
            _ => {}
        }
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        if self.lobby.is_none() {
            return;
        }
        match id {
            // OnSubmit3: the Start button, while no other modal is over the lobby
            G_SUBMIT3 => {
                let latest = Manager::latest_modal_id(cx.view);
                // The picker handles V before the manager sends OnSubmit3 for that same press.
                if (latest.is_empty() || latest == self.base.modal_id)
                    && self.maps_confirmed_at != Some(cx.now())
                    && !Manager::is_dialog_active(cx.view)
                {
                    self.start_clicked(cx);
                }
            }
            G_DROP_MODE if self.can_edit() => {
                if let Some((_, s)) = arg.downcast_ref::<(i32, String)>() {
                    self.set_game_mode_from_dropdown(cx, s);
                }
            }
            G_DROP_RINGOUTS if self.can_edit() => {
                if let Some((_, s)) = arg.downcast_ref::<(i32, String)>() {
                    let (style, stocks) = (self.lobby().team_style(), self.lobby().options().stocks);
                    if style != LobbyStyle::FreeForAll || stocks {
                        let n = s.parse::<u32>().unwrap_or(0);
                        self.lobby_mut().set_num_ringouts_for_win(n);
                    }
                }
            }
            G_DROP_TIME if self.can_edit() => {
                if let Some((_, s)) = arg.downcast_ref::<(i32, String)>()
                    && let Ok(sec) = s.parse::<u32>()
                    && (sec != 0 || !self.lobby().rules().requires_time_limit())
                {
                    self.lobby_mut().set_match_duration(sec);
                }
            }
            G_HAZARDS if self.can_edit() => {
                let Some(&on) = arg.downcast_ref::<bool>() else { return };
                self.lobby_mut().set_allow_hazards(on);
            }
            G_LEAVE => self.leave(cx),
            G_LEAVE_CONFIRMED => {
                let id = self.base.modal_id.clone();
                Manager::dismiss_modal(cx, &id);
            }
            G_SELECT_MAPS if self.can_edit() => self.select_maps(cx),
            G_MAPS_SELECTED => {
                self.maps_confirmed_at = Some(cx.now());
                if let Some(picks) = arg.downcast_ref::<Vec<StagePick>>() {
                    // (the port's own) each map with its stage's weather pick
                    let picks: Vec<_> = picks.iter().map(|p| (p.map.name.clone(), p.weather)).collect();
                    self.confirm_maps(picks);
                }
            }
            // (the port's own) Back keeps the maps; a time or weather changed on the screen is kept all the same
            G_MAPS_CANCELED => self.sync_weathers(cx),
            G_COPY_CODE if !self.local() => {
                let code = self.lobby().net().map_or("", NetLobby::code).to_string();
                if !code.is_empty() {
                    // (the port's own) in capitals, as shown: the join path reads a code in any case
                    cx.sink.clipboard(&code.to_uppercase());
                    // (the port's own) the copy said in a note, as the lobby's other notes
                    Self::note(cx, custom_text::ROOM_CODE_COPIED, "");
                }
            }
            G_EYE => {
                self.code_shown = !self.code_shown;
                cx.view.delay(0.0, Handler { owner: cx.w, id: R_SHOW_CODE });
            }
            G_ROOM_SETTINGS => self.show_settings(cx),
            G_GAME_NAME if !self.local() => self.show_name_box(cx),
            G_NAME_ENTERED if self.can_edit() => {
                if let Some(name) = arg.downcast_ref::<String>()
                    && let Some(l) = self.lobby.as_mut()
                {
                    l.set_name(name);
                }
            }
            G_INVITED => {
                if let Some(players) = arg.downcast_ref::<Vec<super::social::SocialPlayerData>>() {
                    let spectator = self.invite_spectator;
                    for p in players {
                        self.lobby_mut().invite(&p.id, spectator);
                    }
                }
            }
            G_JOIN_SPECTATORS => self.join_other_side(cx, true),
            G_JOIN_PLAYERS if !self.busy() => self.join_other_side(cx, false),
            // the slot's Add: Show Invite Dialog(IsSpectator = true)
            G_SPEC_INVITE if !self.local() => self.show_invite_dialog(cx, true),
            // a spectator's kick has no dialog (the build's slot asks nothing); the promote is direct
            G_SPEC_KICK if self.can_edit() => {
                if let Some(id) = arg.downcast_ref::<String>() {
                    Self::action(cx);
                    self.lobby_mut().kick_player(id);
                }
            }
            G_SPEC_PROMOTE if self.can_edit() => {
                if let Some(id) = arg.downcast_ref::<String>() {
                    Self::action(cx);
                    self.lobby_mut().promote_new_leader(id);
                }
            }
            G_KEY => {
                if let Some((_, key)) = arg.downcast_ref::<(i32, String)>()
                    && (key == "Enter" || key == "NumpadEnter")
                    && !cx.view.key_repeat
                {
                    self.open_chat(cx);
                }
            }
            id if (G_CHAT..G_CHAT + 0x10).contains(&id) => {
                if let Some(mut c) = self.chat.take() {
                    let a = c.handle(cx, id, arg);
                    if let ChatAction::Send(text) = a {
                        self.send_chat(cx, &mut c, &text);
                    }
                    self.chat = Some(c);
                }
            }
            G_START => self.start_clicked(cx),
            G_SIT_OUT if self.can_sit_out() => {
                let on = !self.sits_out();
                self.lobby_mut().sit_out(on);
            }
            G_MOD_CHANGED if self.can_edit() => {
                if let Some((key, enabled)) = arg.downcast_ref::<(mvs_protocol::fighters::ModKey, bool)>()
                    && let Some(n) = self.lobby_mut().net_mut()
                    && *enabled == n.mod_disabled(key.kind, &key.id)
                {
                    n.set_mod(key.kind, &key.id, *enabled);
                }
            }
            G_CUSTOM_RULES => {
                if self.can_edit()
                    && let Some(rules) = arg.downcast_ref::<Vec<mvs_protocol::agreement::RuleRef>>()
                {
                    self.lobby_mut().set_rules(rules.clone());
                }
            }
            G_OPTION if self.can_edit() => {
                if let Some((key, value)) = arg.downcast_ref::<super::custom_settings::OptionRequest>()
                    && let Some(l) = self.lobby.as_mut()
                {
                    // (the port's own) Winner Stays On turned on in a lobby that does not hold it: why, and no request
                    if (*key, *value) == (OptionKey::Rotation, OptionValue::Bool(true)) && !l.rules().can_rotate() {
                        Self::note(cx, custom_text::WINNER_STAYS_ON, custom_text::ROTATION_NEEDS);
                        self.refresh_settings(cx);
                        return;
                    }
                    l.set_option(*key, *value);
                }
            }
            id if id >= G_TEAM => {
                let (e, kind) = (((id - G_TEAM) / 16) as usize, (id - G_TEAM) % 16);
                self.on_team_event(cx, e, kind, arg);
            }
            _ => {}
        }
    }

    fn as_modal(&mut self) -> Option<&mut dyn Modal> {
        Some(self)
    }
}

/// (the port's own) The stage select screen's side of the lobby: the maps with their weather picks.
impl CustomGame {
    /// The stage select screen's accept: the picked maps, each with its weather pick, become the lobby's (online:
    /// lobby.setMaps with its `weathers`; offline: the local lobby's rules). The leader's only: a member's is
    /// dropped (the host core would refuse it).
    pub fn set_map_picks(&mut self, picks: &[(String, mvs_protocol::weather::Weather)]) {
        let Some(l) = self.lobby.as_mut() else { return };
        if !l.am_i_leader() || l.net().is_some_and(|n| n.busy) {
            return;
        }
        let maps: Vec<String> = picks.iter().map(|(m, _)| m.clone()).collect();
        let weathers: Vec<mvs_protocol::weather::Weather> = picks.iter().map(|&(_, w)| w).collect();
        l.set_maps_with(&maps, &weathers);
        self.weathers_sent = picks.to_vec();
    }

    /// The leader's kept weather pick of each enabled map sent where the lobby's differs: a new lobby's first map
    /// has none, and the stage select screen keeps a changed pick whether or not its maps are given back. Run at
    /// each update of the maps, at the screen's cancel and before a start; a list is sent once (a pick the host
    /// does not take is not sent again).
    fn sync_weathers(&mut self, cx: &Cx<'_>) {
        let Some(l) = self.lobby.as_ref().filter(|l| l.am_i_leader()) else { return };
        if l.net().is_some_and(NetLobby::awaiting_proposal) {
            return;
        }
        let picks: Vec<(String, mvs_protocol::weather::Weather)> = l
            .enabled_maps()
            .iter()
            .map(|m| {
                if let Some(agreed) = l.net().and_then(|n| n.fixed_weather(m)) {
                    return (m.clone(), agreed);
                }
                let Some(info) = cx.view.map(m) else { return (m.clone(), l.weather_of(m)) };
                let stage = stage_select::places::weather_key(&info);
                (m.clone(), crate::menu::weather::kept(&cx.prefs.weather, &stage))
            })
            .collect();
        if picks.iter().all(|(m, w)| l.weather_of(m) == *w) || picks == self.weathers_sent {
            return;
        }
        self.set_map_picks(&picks);
    }
}

#[cfg(test)]
mod weather_tip_tests {
    use super::*;

    #[test]
    fn a_thumbnail_tells_the_weather_pick_under_the_name() {
        assert_eq!(weather_tip("Court", Weather::DEFAULT), "Court");
        assert_eq!(weather_tip("Court", Weather::new(TimePick::Night, SkyPick::Rain)), "Court\nNight, Rain");
        assert_eq!(weather_tip("Court", Weather::new(TimePick::Default, SkyPick::Snow)), "Court\nSnow");
        assert_eq!(weather_tip("Court", Weather::new(TimePick::Sunset, SkyPick::Default)), "Court\nSunset");
    }
}

#[cfg(test)]
mod switch_tests {
    use super::*;

    fn team(n: usize) -> Vec<LobbyPlayer> {
        (0..n).map(|i| LobbyPlayer { account_id: format!("p{i}"), ..LobbyPlayer::default() }).collect()
    }

    #[test]
    fn a_fifth_player_cannot_silently_drop_a_selected_stage_mod() {
        let mut r = LobbyRules::new();
        r.teams = vec![team(2), team(2)];
        r.enabled_maps = vec!["map_a".into(), "map_stage_landing".into()];
        let plays = |name: &str, shape: MatchShape| name == "map_a" || !shape.big;
        assert_eq!(CustomGame::fitting_maps(&r, &plays), r.enabled_maps);
        r.teams[0].push(LobbyPlayer::default());
        assert!(CustomGame::fitting_maps(&r, &plays).is_empty());
        r.enabled_maps[1] = "map_b".into();
        assert_eq!(CustomGame::fitting_maps(&r, &plays), ["map_a"]);
    }

    #[test]
    fn stage_select_names_the_actual_win_condition_and_time() {
        let mut r = LobbyRules::new();
        r.teams = vec![team(2), team(1)];
        assert_eq!(CustomGame::rules_line(&r), "2 vs 1 · 4 ringouts · 7 min");
        r.teams.push(team(1));
        r.num_ringouts_for_win = 1;
        r.set_match_duration(65);
        assert_eq!(CustomGame::rules_line(&r), "2 vs 1 vs 1 · 1 team life · 1:05");
        r.options.stocks = true;
        r.set_match_duration(0);
        assert_eq!(CustomGame::rules_line(&r), "2 vs 1 vs 1 · 1 stock · Unlimited");
        r.set_team_style(LobbyStyle::FreeForAll);
        r.num_ringouts_for_win = 4;
        assert_eq!(CustomGame::rules_line(&r), "Free for all · 4 stocks · Unlimited");
        r.set_option(OptionKey::Stocks, OptionValue::Bool(false));
        r.set_match_duration(150);
        assert_eq!(CustomGame::rules_line(&r), "Free for all · Highest Score Wins · 2:30");
    }

    #[test]
    fn a_switch_goes_to_the_next_team_with_room() {
        // two teams: the other, full or not (a full one refuses it)
        assert_eq!(CustomGame::switch_to(&[team(1), team(1)], 1), 0);
        assert_eq!(CustomGame::switch_to(&[team(1), team(4)], 0), 1);
        // four: the full second team is passed over, round the columns
        let teams = [team(1), team(4), team(1), team(1)];
        assert_eq!(CustomGame::switch_to(&teams, 0), 2);
        assert_eq!(CustomGame::switch_to(&teams, 3), 0);
        let teams = [team(1), team(4), team(4), team(4)];
        assert_eq!(CustomGame::switch_to(&teams, 0), 1, "none has room: the next");
    }
}
