//! (the port's own) Replays: the list of the replays in the data folder (modal id `replays`, from the home screen's
//! REPLAYS). The beta has no replays, so the screen is drawn on the tree of the build screen nearest to it, as the
//! custom game browser is: the lobby screen's page (WBP_CustomGame: its header, the team area's scroll box as the
//! list and the orange button; its BACK left out, the nav bar's back arrow and the cancel leave), with a look of its
//! own on it: the header with its accent strip and the list's count, rows on the map's picture (a result tab, the map
//! and mode, the fighters' portraits, the length and date), and beside the list the picked replay's panel (the map's
//! picture, its players, length and date) that holds the actions (WATCH, DELETE, SHOW IN FOLDER). Every replay stays:
//! the player clears the folder.
//!
//! The menus read no file: the program fills `ReplaysState` (the rows, newest first) when the screen asks
//! (`wanted`) and runs its commands (delete, open the folder) at the frame's end. Watch leaves through a
//! transition to the level `REPLAY_LEVEL` with the file's path as its options, which the program loads as the
//! replay's match; the list opens again on the main menu after it.

use std::any::Any;

use serde_json::json;

use super::controller::{Controller, Cx, Handler};
use super::custom_text;
use super::manager::{DialogParams, Manager, Modal, TransitionParams};
use super::pictures::map_pictures;
use super::view::MenuView;
use super::widgets::common::{ModalBase, fill_page, palette_entry};
use super::widgets::controls::buttons::{ButtonMain, ButtonSecondary};
use super::widgets::controls::interactor::{self, batch_set_context, batch_set_scroll_box, set_focused};
use super::widgets::controls::{bind, find, quad_color, set_id, slot_z_order, wd};
use super::widgets::nav::{GlobalNav, live};
use super::widgets::profile::character_of;
use super::widgets::social::SocialPanel;
use crate::bundle::Rgba;
use crate::slate::{HAlign, Justify, Margin, Stretch, StretchDir, VAlign, Vis, Widget, WidgetId};

/// The screen's class (drawn on WBP_CustomGame's tree, `view.rs` TREE_OF) and its modal id.
pub const CLASS: &str = "ReplaysBrowser";
pub const MODAL_ID: &str = "replays";
/// The level a replay's Watch opens: its options are the file's path.
pub const REPLAY_LEVEL: &str = "MvsReplay";

/// The match history row's Game strings: the team styles (1v1, Teams, Free For All) and the results (Victory,
/// Defeat, Draw) of UI_MatchHistoryEntry's GetMapAndModeText and GetVictoryDefeatText.
const FREE_FOR_ALL: u8 = mvs_protocol::setup::FREE_FOR_ALL;
const TEAM_STYLES: [&str; 3] =
    ["681AD7484AAEDE692897EF8A77BD8D8C", "3C0EF72945B5E7488210B38F5FC6BB8F", "0ABB0A3F43B89BD6A9FB1E8029AF6935"];
const VICTORY: &str = "05661FA34147BCA06D1E5EA30398DF7C";
const DEFEAT: &str = "45710C094051CDCEA6909C9A280217AC";
const DRAW: &str = "BC6C2BDA4AEC145828EFC7963CB845CD";

/// What kind of match a replay is of (the file's kind).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayMode {
    Versus,
    Custom,
    LocalPlay,
    Arcade,
    Waves,
    Online,
    /// An online match watched.
    Watch,
}

/// How the match ended for the player who recorded it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayResult {
    Won,
    Lost,
    Draw,
    /// Left before its end.
    Unfinished,
    /// Watched: the first winner's shown name.
    Watched {
        winner: String,
    },
    /// The file's header does not read.
    Unknown,
}

/// A replay of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplayRow {
    /// The file (the program's id of the replay).
    pub path: String,
    /// When it was played, in local time.
    pub date: String,
    /// Its MapData (None: none, or the header does not read).
    pub map: Option<String>,
    /// The fighters' keys, in slot order.
    pub fighters: Vec<String>,
    pub mode: Option<ReplayMode>,
    /// The set-up's team style (0 1v1, 1 teams, 2 free for all).
    pub team_style: u8,
    pub ticks: u32,
    pub result: ReplayResult,
    /// The winners' slots (empty: none, or the match did not end).
    pub winners: Vec<usize>,
    /// Each slot's team, in slot order (empty: not known; the fighters then show in slot order).
    pub teams: Vec<u32>,
    /// It plays on this game (made on the same version and data).
    pub playable: bool,
}

/// What the screens ask of the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayCmd {
    /// The replay to the Recycle Bin.
    Delete { path: String },
    /// The replays folder in the system's file manager (made first when it is not there), `select` (a replay's path)
    /// selected in it.
    OpenFolder { select: Option<String> },
}

/// The replays as the program hands them to the menus, and what the menus ask.
#[derive(Debug, Default)]
pub struct ReplaysState {
    /// The list, newest first.
    pub rows: Vec<ReplayRow>,
    /// Counts the lists given: the screen draws again when it moved.
    pub version: u64,
    /// The screen asks for the list (read at the frame's end).
    pub wanted: bool,
    pub cmds: Vec<ReplayCmd>,
    /// The list opens again on the next main menu (a replay was watched from it).
    pub reopen: bool,
}

impl ReplaysState {
    /// The program's list.
    pub fn set_rows(&mut self, rows: Vec<ReplayRow>) {
        self.rows = rows;
        self.version += 1;
        self.wanted = false;
    }
}

/// A length in ticks (60 a second) as m:ss.
pub fn length_text(ticks: u32) -> String {
    let s = ticks / 60;
    format!("{}:{:02}", s / 60, s % 60)
}

/// The mode's words: the kind's and the team style's.
fn mode_text(view: &MenuView, row: &ReplayRow) -> String {
    let Some(m) = row.mode else { return String::new() };
    let kind = match m {
        ReplayMode::Versus => custom_text::REPLAY_VERSUS,
        ReplayMode::Custom => custom_text::REPLAY_CUSTOM,
        ReplayMode::LocalPlay => custom_text::REPLAY_LOCAL,
        ReplayMode::Arcade => custom_text::REPLAY_ARCADE,
        ReplayMode::Waves => custom_text::REPLAY_WAVES,
        ReplayMode::Online => custom_text::REPLAY_ONLINE,
        ReplayMode::Watch => custom_text::REPLAY_WATCHED,
    };
    let style = TEAM_STYLES.get(usize::from(row.team_style)).map(|k| view.game_text(k).to_string());
    match style.filter(|s| !s.is_empty() && !matches!(m, ReplayMode::Arcade | ReplayMode::Waves)) {
        Some(s) => format!("{kind} {} {s}", custom_text::REPLAY_DOT),
        None => kind.to_string(),
    }
}

/// The result's words.
fn result_text(view: &MenuView, r: &ReplayResult) -> String {
    match r {
        ReplayResult::Won => view.game_text(VICTORY).to_string(),
        ReplayResult::Lost => view.game_text(DEFEAT).to_string(),
        ReplayResult::Draw => view.game_text(DRAW).to_string(),
        ReplayResult::Unfinished => custom_text::REPLAY_UNFINISHED.to_string(),
        ReplayResult::Watched { winner } => custom_text::replay_won_by(winner),
        ReplayResult::Unknown => String::new(),
    }
}

/// A result's tab look: its block's colour, the edge's beside its slant, its icon (a menu bundle texture).
#[derive(Clone, Copy, Debug, PartialEq)]
struct TabLook {
    fill: Rgba,
    edge: Rgba,
    icon: Option<&'static str>,
}

/// The look of a result's tab: a win and a loss in the Ally and Enemy colours with the trophies, a draw plain with
/// the accent's edge, an unfinished match dim with the clock, a watched match the accent's with the crown.
fn tab_look(cx: &Cx<'_>, r: &ReplayResult) -> Option<TabLook> {
    let lighter = |c: Rgba| [c[0] + (1.0 - c[0]) * 0.45, c[1] + (1.0 - c[1]) * 0.45, c[2] + (1.0 - c[2]) * 0.45, 1.0];
    let accent = palette_entry(cx, ACCENT);
    Some(match r {
        ReplayResult::Won => {
            let c = palette_entry(cx, 0);
            TabLook { fill: c, edge: lighter(c), icon: Some(ICON_VICTORY) }
        }
        ReplayResult::Lost => {
            let c = palette_entry(cx, 1);
            TabLook { fill: c, edge: lighter(c), icon: Some(ICON_DEFEAT) }
        }
        ReplayResult::Draw => TabLook { fill: PLAIN_BADGE, edge: accent, icon: None },
        ReplayResult::Unfinished => TabLook { fill: DIM_BADGE, edge: DIM_EDGE, icon: Some(ICON_UNFINISHED) },
        ReplayResult::Watched { .. } => TabLook { fill: BANNER_TITLE, edge: accent, icon: Some(ICON_CROWN) },
        ReplayResult::Unknown => return None,
    })
}

/// The map's shown name: its MapData's, else the name the file holds.
fn map_name(view: &MenuView, row: &ReplayRow) -> String {
    let map = row.map.as_deref().and_then(|m| view.map(m));
    map.map(|m| m.data.display_name).filter(|n| !n.is_empty()).or_else(|| row.map.clone()).unwrap_or_default()
}

/// The map's picture (None: no map, or one the bundle lacks).
fn map_texture(view: &MenuView, row: &ReplayRow) -> Option<String> {
    row.map.as_deref().and_then(|m| view.map(m)).map(|m| m.data.texture).filter(|t| !t.is_empty())
}

const PICTURES: &str = "replays";

// The look: the page is 2560 x 1440 (the lobby's), the list on the left, the panel on the right.
const TITLE_FACE: &str = "NormsCond-ExtraBoldItalic";
const BODY_FACE: &str = "NormsCond-Medium";
const STATUS_FACE: &str = "Display 1";
const CREAM: Rgba = [0.89627, 0.973446, 0.871367, 1.0];
const CREAM_DIM: Rgba = [0.89627, 0.973446, 0.871367, 0.7];
/// The tab of a draw, and of an unfinished match with its edge.
const PLAIN_BADGE: Rgba = [0.12, 0.16, 0.22, 1.0];
const DIM_BADGE: Rgba = [0.045, 0.052, 0.07, 1.0];
const DIM_EDGE: Rgba = [0.3, 0.33, 0.38, 1.0];
/// The tabs' icons (the menu bundle's): the trophies of a win and a loss, the clock, the crown.
const ICON_VICTORY: &str = "ui_icons_trophy_victory";
const ICON_DEFEAT: &str = "ui_icons_trophy_defeat";
const ICON_UNFINISHED: &str = "ui_icon_clock";
const ICON_CROWN: &str = "UI_Icon_Crown";
/// A fighter's side in a match that has winners, shown under its portrait: a glow rising from the portrait's foot
/// (the port's soft edge, `port_ramp_v`) and a thin bar along it, a winner's in the Ally colour (the VICTORY tab's),
/// a loser's in the Enemy colour (the DEFEAT tab's) and fainter. The glow's and the bar's alpha, the bar's height as a
/// share of the portrait.
const SIDE_GLOW: &str = crate::menu::weather::RAMP;
const WINNER_GLOW: f64 = 0.6;
const LOSER_GLOW: f64 = 0.32;
const WINNER_BAR: f64 = 0.95;
const LOSER_BAR: f64 = 0.6;
const SIDE_BAR_SHARE: f64 = 0.04;
/// The glow's height, a share of the portrait.
const SIDE_GLOW_SHARE: f64 = 0.55;
const ICON_SHADOW: Rgba = [0.0, 0.0, 0.0, 0.55];
const ICON_SHADOW_OFF: f64 = 2.0;
/// The shade over a tab's block (the menu bundle's gradient mask, darker toward its foot).
const TAB_SHADE: &str = "UI_GradientMask";
const TAB_SHADE_COLOR: Rgba = [0.0, 0.0, 0.0, 0.62];
const TAB_SHEEN: &str = "UI_GradientMask_White_Top";
const TAB_SHEEN_COLOR: Rgba = [1.0, 1.0, 1.0, 0.2];
const TAB_HALFTONE: &str = "halftone_jagged";
const TAB_HALFTONE_COLOR: Rgba = [1.0, 1.0, 1.0, 0.08];
/// The bright line along the face's top (the edge's colour at this alpha) and the dark one along its foot, TAB_LINE
/// thick; the dark seam between the face and the edge, TAB_SEAM_W wide.
const TAB_TOP_LINE_ALPHA: f64 = 0.85;
const TAB_FOOT_LINE: Rgba = [0.0, 0.0, 0.0, 0.4];
const TAB_LINE: f64 = 3.0;
const TAB_SEAM: Rgba = [0.0, 0.0, 0.0, 0.55];
const TAB_SEAM_W: f64 = 3.0;
/// The room kept each side of the tab's icon and word.
const TAB_PAD: f64 = 28.0;
/// A tab's slant (degrees, its right edge leaning as the header's shapes do) and its lighter edge's width.
const TAB_SLANT: f64 = 14.0;
/// The row's lean (degrees, the top to the right), the focus frame's (UI_FocusedCommon's Wobbler draws its outline
/// leaning about this much): the card and its strip and tab lean with it, the words and portraits stand upright.
const ROW_SLANT: f64 = 6.0;
const TAB_EDGE: f64 = 9.0;
const TAB_TEXT_SHADOW: Rgba = [0.0, 0.0, 0.0, 0.55];
/// A row's shade over its map's picture, and a row with no picture's own colour.
const SHADE: Rgba = [0.004, 0.006, 0.02, 0.62];
/// The selected row's shade: lighter, its map picture brighter.
const SHADE_SELECTED: Rgba = [0.004, 0.006, 0.02, 0.4];
const NO_PICTURE: Rgba = [0.03, 0.045, 0.09, 1.0];
/// The panel's backing.
const PANEL_BG: Rgba = [0.006995, 0.008023, 0.022174, 0.82];
/// The palette entry of the screen's accent (UI-Interactive1: the buttons' outline teal).
const ACCENT: u8 = 7;
/// The header banner and its big title: a deep teal in place of the lobby's blue.
const BANNER: Rgba = [0.008, 0.05, 0.062, 1.0];
const BANNER_TITLE: Rgba = [0.016, 0.1, 0.115, 1.0];

/// A row: its height, the strip on its left, the badge, the gaps.
const ROW_H: f64 = 150.0;
const ROW_GAP: f64 = 14.0;
const STRIP_W: f64 = 10.0;
/// The row's result tab: its width (with its slant) and its icon's size.
const BADGE_W: f64 = 250.0;
const BADGE_ICON: f64 = 46.0;
const ROW_PAD: f64 = 26.0;
const MAP_FONT: f64 = 46.0;
const MODE_FONT: f64 = 26.0;
const TAG_FONT: f64 = 22.0;
const BADGE_FONT: f64 = 28.0;
const LENGTH_FONT: f64 = 40.0;
const DATE_FONT: f64 = 24.0;
const WHEN_W: f64 = 210.0;
/// The portraits: the tree's 120 shrunk to fit four in a row's height; past four they go on two lines (half each),
/// smaller.
const PORTRAIT: f64 = 96.0;
const PORTRAIT_TWO_LINES: f64 = 66.0;
const PORTRAITS_W: f64 = 400.0;
const PORTRAIT_GAP: f64 = 4.0;
/// The gap between two teams on a line (their sides' colours tell them apart).
const TEAM_GAP: f64 = 16.0;
/// A row's focus frame is this much bigger on each side than its card; the room the list leaves for it.
const FOCUS_OUT: f64 = 8.0;
const FOCUS_ROOM: f64 = 25.0;
/// Another version's row.
const FADED: f64 = 0.45;

/// The panel: its width, inner padding, picture height, the players' portraits.
const PANEL_W: f64 = 700.0;
const PANEL_GAP: f64 = 40.0;
const PANEL_PAD: f64 = 32.0;
const PICTURE_H: f64 = 330.0;
const PANEL_MAP_FONT: f64 = 46.0;
const PANEL_MODE_FONT: f64 = 28.0;
const HEADING_FONT: f64 = 22.0;
const PLAYER_FONT: f64 = 26.0;
const PLAYER_PORTRAIT: f64 = 64.0;
/// A big match's players (past four): half on each line, a portrait over its name.
const BIG_PLAYER_FONT: f64 = 21.0;
const BIG_PLAYER_PORTRAIT: f64 = 58.0;
/// A big match's picture is this much lower, for the players' second lines.
const BIG_PICTURE_H: f64 = 250.0;
/// The panel picture's tab.
const PANEL_TAB_W: f64 = 300.0;
const PANEL_TAB_H: f64 = 62.0;
const PANEL_TAB_ICON: f64 = 34.0;
const FACT_FONT: f64 = 34.0;
const SECTION_GAP: f64 = 26.0;
const BUTTON_GAP: f64 = 20.0;
const BUTTON_H: f64 = 72.0;
/// The header's count: its size and its gap after the title.
const COUNT_FONT: f64 = 34.0;
const COUNT_GAP: f64 = 40.0;
/// The header's strip (WBP_MenuHeader's own, shown): its thickness and where its two quads end.
const STRIP_THICK: f64 = 14.0;
/// The empty list's lines.
const STATUS_FONT: f64 = 40.0;
const HINT_FONT: f64 = 28.0;
const LIST_FILL: f64 = 3.0;
/// The lobby page's parts the list leaves out (as the browser does).
const LEFT_OUT: [&str; 7] = [
    "SizeBox_4",
    "Image",
    "WBP_CustomGameTeam_ffa",
    "HorizontalBox_408",
    "SpectatorDivider",
    "AddSpectatorsBox",
    "LoadingIndicator",
];
const H_WATCH: u32 = 1;
const H_SHOW_IN_FOLDER: u32 = 3;
const H_DELETE: u32 = 4;
const H_SCROLL: u32 = 5;
const H_DELETE_YES: u32 = 6;
const H_ROW_CLICK: u32 = 0x1_0000;
const H_ROW_FOCUS: u32 = 0x2_0000;
const H_ROW_UNFOCUS: u32 = 0x3_0000;
const ROW_IDS: u32 = 0x1_0000;

/// A plain widget of `kind`, in no parent yet.
fn plain(cx: &mut Cx<'_>, kind: &str, name: &str) -> WidgetId {
    let b = cx.view.bundle.clone();
    let w = cx.view.tree_mut().create_plain(&b, kind, name);
    wd(cx, w).vis = Vis::HitTestInvisible;
    w
}

/// A TextBlock in `face` at `size`.
fn label(cx: &mut Cx<'_>, name: &str, face: &str, size: f64, color: Rgba) -> WidgetId {
    let w = plain(cx, "TextBlock", name);
    let x = wd(cx, w);
    x.typeface = Some(face.to_string());
    x.font_size = size;
    x.color = color;
    w
}

/// A ScaleBox that shrinks `text` to its width when the words are longer (never grows it), the words at its left.
/// The caller puts the box where the text goes; the text is already in it.
fn fit(cx: &mut Cx<'_>, text: WidgetId) -> WidgetId {
    let sb = plain(cx, "ScaleBox", "Fit");
    set(cx, sb, |x| {
        x.stretch = Stretch::ScaleToFitX;
        x.stretch_dir = StretchDir::DownOnly;
        x.h_align = HAlign::Fill;
    });
    add(cx, sb, text);
    set(cx, text, |x| {
        x.h_align = HAlign::Left;
        x.v_align = VAlign::Center;
    });
    sb
}

/// A Border of one colour (a solid brush).
fn block(cx: &mut Cx<'_>, name: &str, color: Rgba) -> WidgetId {
    let w = plain(cx, "Border", name);
    let x = wd(cx, w);
    x.solid = true;
    x.tex = None;
    x.box_margin = None;
    x.brush_color = color;
    w
}

/// A SizeBox of `w` x `h` (NaN: no override on that side).
fn sized(cx: &mut Cx<'_>, name: &str, w: f64, h: f64) -> WidgetId {
    let b = plain(cx, "SizeBox", name);
    let x = wd(cx, b);
    x.w_override = w;
    x.h_override = h;
    b
}

/// A picture that covers its box, cropped: an Image in a ScaleBox that fills (its parent clips). Its box asks for no
/// room (1 x 1): the parent's other children size it, the picture fills what they make.
fn cover_picture(cx: &mut Cx<'_>, name: &str) -> (WidgetId, WidgetId) {
    let room = sized(cx, name, 1.0, 1.0);
    let sb = plain(cx, "ScaleBox", "PictureScale");
    add(cx, room, sb);
    {
        let x = wd(cx, sb);
        x.stretch = Stretch::ScaleToFill;
        x.h_align = HAlign::Fill;
        x.v_align = VAlign::Fill;
    }
    let img = plain(cx, "Image", "Picture");
    {
        let x = wd(cx, img);
        x.brush_w = 1600.0;
        x.brush_h = 900.0;
        x.color = [1.0; 4];
        x.brush_tint = [1.0; 4];
        x.h_align = HAlign::Center;
        x.v_align = VAlign::Center;
    }
    add(cx, sb, img);
    (room, img)
}

/// A result's tab, `w` x `h`, leaning (TAB_SLANT) at its right and cut square at its left: a light edge, a dark seam,
/// then the result's face (its block, the gradient's shade, a sheen over its upper half, the bundle's halftone, a
/// bright line along its top and a dark one along its foot), and on it the icon and the word in the title's face,
/// centred in the face's room, `stacked` the icon over the word (else beside it). None for a result with no look.
fn result_tab(cx: &mut Cx<'_>, r: &ReplayResult, words: &str, size: [f64; 3], stacked: bool) -> Option<WidgetId> {
    let [w, h, icon_size] = size;
    let look = tab_look(cx, r)?;
    let run = TAB_SLANT.to_radians().tan() * h;
    // (the face's right edge at half its height; it leans run / 2 further at its top)
    let face_r = run / 2.0 + TAB_EDGE;
    let root = sized(cx, "ResultTab", w, h);
    let clip = plain(cx, "Overlay", "ResultTabClip");
    set(cx, clip, |x| x.clip = true);
    add(cx, root, clip);
    // (each slanted layer runs past the left edge, where the clip cuts it square)
    let slanted = |cx: &mut Cx<'_>, layer: WidgetId, right: f64| {
        set(cx, layer, |x| {
            x.transform.shear = [-TAB_SLANT, 0.0];
            x.pad = Margin { l: -run, t: 0.0, r: right, b: 0.0 };
        });
    };
    let edge = block(cx, "TabEdge", look.edge);
    slanted(cx, edge, run / 2.0);
    add(cx, clip, edge);
    let seam = block(cx, "TabSeam", TAB_SEAM);
    slanted(cx, seam, face_r - TAB_SEAM_W);
    add(cx, clip, seam);
    let face = plain(cx, "Overlay", "TabFace");
    slanted(cx, face, face_r);
    add(cx, clip, face);
    let fill = block(cx, "TabFill", look.fill);
    add(cx, face, fill);
    for (name, tex, color, part) in [
        ("TabShade", TAB_SHADE, TAB_SHADE_COLOR, 1.0),
        ("TabSheen", TAB_SHEEN, TAB_SHEEN_COLOR, 0.5),
        ("TabHalftone", TAB_HALFTONE, TAB_HALFTONE_COLOR, 1.0),
    ] {
        cx.view.load_texture(tex);
        let img = plain(cx, "Image", name);
        set(cx, img, |x| {
            x.tex = Some(tex.to_string());
            x.color = color;
            x.brush_tint = [1.0; 4];
        });
        if part < 1.0 {
            let b = sized(cx, "TabSheenBox", f64::NAN, h * part);
            set(cx, b, |x| x.v_align = VAlign::Top);
            add(cx, b, img);
            add(cx, face, b);
        } else {
            add(cx, face, img);
        }
    }
    let light = [look.edge[0], look.edge[1], look.edge[2], TAB_TOP_LINE_ALPHA];
    for (name, color, at) in [("TabTopLine", light, VAlign::Top), ("TabFootLine", TAB_FOOT_LINE, VAlign::Bottom)] {
        let b = sized(cx, name, f64::NAN, TAB_LINE);
        set(cx, b, |x| x.v_align = at);
        let f = block(cx, "Line", color);
        add(cx, b, f);
        add(cx, face, b);
    }
    // the icon and the word, centred in the face's room
    let content = plain(cx, if stacked { "VerticalBox" } else { "HorizontalBox" }, "TabContent");
    set(cx, content, |x| {
        x.h_align = HAlign::Center;
        x.v_align = VAlign::Center;
        x.pad = Margin { l: TAB_PAD, t: 0.0, r: face_r + TAB_PAD, b: 0.0 };
    });
    add(cx, clip, content);
    if let Some(icon) = look.icon {
        let img = shadowed_icon(cx, "TabIcon", icon, icon_size, CREAM);
        set(cx, img, |x| {
            x.h_align = HAlign::Center;
            x.v_align = VAlign::Center;
            x.pad =
                if stacked { Margin { b: 6.0, ..Margin::default() } } else { Margin { r: 12.0, ..Margin::default() } };
        });
        add(cx, content, img);
    }
    let font = if stacked { BADGE_FONT } else { BADGE_FONT * 0.95 };
    let text = label(cx, "TabWord", TITLE_FACE, font, CREAM);
    set(cx, text, |x| {
        x.text = words.to_string();
        x.upper = true;
        x.letter_spacing = -10.0;
        x.shadow_color = TAB_TEXT_SHADOW;
        x.shadow_offset = [2.0, 2.0];
        x.h_align = HAlign::Center;
        x.v_align = VAlign::Center;
        x.justify = Justify::Center;
    });
    let icon_room = if stacked || look.icon.is_none() { 0.0 } else { icon_size + 12.0 };
    // (the face's width at its foot, the narrowest it is)
    let room = w - face_r - run / 2.0 - 2.0 * TAB_PAD - icon_room;
    let fitted = sized(cx, "TabWordRoom", f64::NAN, f64::NAN);
    set(cx, fitted, |x| {
        x.max_w = room;
        x.h_align = HAlign::Center;
        x.v_align = VAlign::Center;
    });
    let f = fit(cx, text);
    set(cx, text, |x| x.h_align = HAlign::Center);
    add(cx, fitted, f);
    add(cx, content, fitted);
    Some(root)
}

/// An icon of the bundle, `size` square in `tint`, over a dark copy of it set off down and right.
fn shadowed_icon(cx: &mut Cx<'_>, name: &str, tex: &str, size: f64, tint: Rgba) -> WidgetId {
    cx.view.load_texture(tex);
    let ov = plain(cx, "Overlay", name);
    for (color, off) in [(ICON_SHADOW, ICON_SHADOW_OFF), (tint, 0.0)] {
        let img = plain(cx, "Image", "Icon");
        set(cx, img, |x| {
            x.tex = Some(tex.to_string());
            x.brush_w = size;
            x.brush_h = size;
            x.color = color;
            x.brush_tint = [1.0; 4];
            x.h_align = HAlign::Center;
            x.v_align = VAlign::Center;
            x.transform.translation = [off, off];
        });
        add(cx, ov, img);
    }
    ov
}

/// A portrait `img` (`size` square) in a cell of its own, over its side's glow and bar (`side`: Some(true) a winner,
/// Some(false) a loser, None a match with no winners). The caller puts the cell where the portrait goes.
fn portrait_cell(cx: &mut Cx<'_>, img: WidgetId, size: f64, side: Option<bool>) -> WidgetId {
    let cell = plain(cx, "Overlay", "PortraitCell");
    if let Some(won) = side {
        let mut c = palette_entry(cx, if won { 0 } else { 1 });
        cx.view.load_texture(SIDE_GLOW);
        let glow = plain(cx, "Image", if won { "WinnerGlow" } else { "LoserGlow" });
        c[3] = if won { WINNER_GLOW } else { LOSER_GLOW };
        let h = size * SIDE_GLOW_SHARE;
        set(cx, glow, |x| {
            x.tex = Some(SIDE_GLOW.to_string());
            x.brush_w = size;
            x.brush_h = h;
            x.color = c;
            x.brush_tint = [1.0; 4];
            x.vis = Vis::HitTestInvisible;
        });
        let glow_box = sized(cx, "SideGlow", f64::NAN, h);
        set(cx, glow_box, |x| {
            x.h_align = HAlign::Fill;
            x.v_align = VAlign::Bottom;
        });
        add(cx, glow_box, glow);
        add(cx, cell, glow_box);
        c[3] = if won { WINNER_BAR } else { LOSER_BAR };
        let bar = sized(cx, "SideBar", f64::NAN, (size * SIDE_BAR_SHARE).max(2.0));
        set(cx, bar, |x| {
            x.h_align = HAlign::Fill;
            x.v_align = VAlign::Bottom;
        });
        let fill = block(cx, "Bar", c);
        add(cx, bar, fill);
        add(cx, cell, bar);
    }
    add(cx, cell, img);
    cell
}

/// A fighter's side for `portrait_cell`: None where the match has no winners.
fn side_of(row: &ReplayRow, i: usize) -> Option<bool> {
    (!row.winners.is_empty()).then(|| row.winners.contains(&i))
}

/// The fighters' slots by team: the team that won first, then the others by team number, slot order within each.
/// One group for a Free For All, or a row whose teams are not known.
fn team_groups(row: &ReplayRow) -> Vec<Vec<usize>> {
    let all: Vec<usize> = (0..row.fighters.len()).collect();
    if row.team_style == FREE_FOR_ALL || row.teams.len() != all.len() {
        return vec![all];
    }
    let mut teams = row.teams.clone();
    teams.sort_unstable();
    teams.dedup();
    let won = |t: u32| row.winners.iter().any(|&w| row.teams.get(w) == Some(&t));
    teams.sort_by_key(|&t| (!won(t), t));
    teams.into_iter().map(|t| all.iter().copied().filter(|&i| row.teams[i] == t).collect()).collect()
}

/// `groups` laid on lines of at most `per_line`, each slot with its group's index: all on one line when they fit it,
/// else a line per group when each fits a line and there are no more than `lines` groups, else in turn, `per_line`
/// to a line.
fn lay_out(groups: &[Vec<usize>], per_line: usize, lines: usize) -> Vec<Vec<(usize, usize)>> {
    let tagged: Vec<Vec<(usize, usize)>> =
        groups.iter().enumerate().map(|(g, s)| s.iter().map(|&i| (i, g)).collect()).collect();
    let n: usize = groups.iter().map(Vec::len).sum();
    if n <= per_line {
        return vec![tagged.concat()];
    }
    if groups.len() <= lines && groups.iter().all(|g| g.len() <= per_line) {
        return tagged;
    }
    tagged.concat().chunks(per_line.max(1)).map(<[_]>::to_vec).collect()
}

fn add(cx: &mut Cx<'_>, parent: WidgetId, child: WidgetId) {
    MenuView::add_child(cx, parent, child, None);
}

fn set(cx: &mut Cx<'_>, w: WidgetId, f: impl FnOnce(&mut Widget)) {
    f(wd(cx, w));
}

/// A row of the list.
#[derive(Debug)]
struct Row {
    data: ReplayRow,
    entry: WidgetId,
    interactor: WidgetId,
    map_text: WidgetId,
    mode_text: WidgetId,
    tag_text: WidgetId,
    strip: WidgetId,
    /// The strip's colour (the result tab's).
    result_color: Rgba,
    /// The shade over the card's picture.
    shade: WidgetId,
}

/// The panel's widgets the picked replay fills.
#[derive(Debug, Default, Clone)]
struct Panel {
    /// What shows only while a replay is picked.
    details: Vec<WidgetId>,
    none: Option<WidgetId>,
    picture: Option<WidgetId>,
    /// The picture's box (lower for a big match).
    picture_box: Option<WidgetId>,
    /// Where the result's tab goes (made anew for each replay).
    badge: Option<WidgetId>,
    map: Option<WidgetId>,
    mode: Option<WidgetId>,
    tag: Option<WidgetId>,
    players: Option<WidgetId>,
    length: Option<WidgetId>,
    played: Option<WidgetId>,
    buttons: Option<WidgetId>,
}

/// The Replays screen.
#[derive(Debug, Default)]
pub struct ReplaysBrowser {
    base: ModalBase,
    delete_button: Option<WidgetId>,
    folder_button: Option<WidgetId>,
    shown: bool,
    rows: Vec<Row>,
    /// The list drawn (`ReplaysState::version`).
    drawn: u64,
    /// The row the buttons act on: the last focused.
    selected: Option<usize>,
    /// The replay the delete confirm asks about.
    deleting: Option<String>,
    panel: Panel,
    count: Option<WidgetId>,
    hint: Option<WidgetId>,
}

impl ReplaysBrowser {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(ReplaysBrowser::default())
    }

    /// The replays listed now, in row order: (path, playable).
    pub fn rows(&self) -> Vec<(String, bool)> {
        self.rows.iter().map(|r| (r.data.path.clone(), r.data.playable)).collect()
    }

    /// The row the buttons act on.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    fn scroll(cx: &Cx<'_>) -> WidgetId {
        find(cx, "AddPlayerScrollContainer")
    }

    fn button_interactor(cx: &Cx<'_>, w: WidgetId) -> WidgetId {
        cx.view.tree().find_in(w, "UI_Interactor")
    }

    // ---------- the page ----------

    /// The header: the title, WBP_MenuHeader's strip shown in the accent, and the list's count after the title.
    fn header(&mut self, cx: &mut Cx<'_>) {
        let header = find(cx, "WBP_MenuHeader");
        let t = json!({ "CultureInvariantString": custom_text::REPLAYS_TITLE });
        let tree = cx.view.tree_mut();
        tree.set_prop(header, "PageTitle", t.clone());
        tree.set_prop(header, "BackgroundTitle", t);
        tree.set_prop(header, "ShowStrip", json!(true));
        tree.set_prop(header, "StripWidth", json!(STRIP_THICK));
        tree.set_prop(header, "Strip_LeftSidePosition", json!(0.36));
        tree.set_prop(header, "Strip_RightSidePosition", json!(0.18));
        let row = cx.view.tree().find_in(header, "CollectionHomeHeader");
        let accent = palette_entry(cx, ACCENT);
        let count = label(cx, "ReplaysCount", TITLE_FACE, COUNT_FONT, accent);
        set(cx, count, |x| {
            x.v_align = VAlign::Center;
            x.pad = Margin { l: COUNT_GAP, t: 8.0, r: 0.0, b: 0.0 };
            x.letter_spacing = -20.0;
        });
        add(cx, row, count);
        self.count = Some(count);
    }

    /// The header's colours: its strip in the accent (the quads' colour, after their own PreConstruct), the banner
    /// and its big title tinted toward it.
    fn header_colors(cx: &mut Cx<'_>) {
        let accent = palette_entry(cx, ACCENT);
        let header = find(cx, "WBP_MenuHeader");
        for n in ["StripQuadLeft", "StripQuadRight"] {
            let q = cx.view.tree().find_in(header, n);
            quad_color(cx, q, accent);
        }
        let bg = cx.view.tree().find_in(header, "HeaderBGColor");
        set(cx, bg, |x| x.color = BANNER);
        let title = cx.view.tree().find_in(header, "txt_BackgroundTitle");
        set(cx, title, |x| x.color = BANNER_TITLE);
    }

    /// The panel beside the list: the picked replay's picture, words, players and facts, the actions under them.
    fn build_panel(&mut self, cx: &mut Cx<'_>) {
        let accent = palette_entry(cx, ACCENT);
        let body = find(cx, "HorizontalBox_281");
        let list = find(cx, "VerticalBox_0");
        set(cx, list, |x| x.fill = 1.0);
        let root = sized(cx, "ReplayPanel", PANEL_W, f64::NAN);
        set(cx, root, |x| {
            x.vis = Vis::SelfHitTestInvisible;
            x.pad = Margin { l: PANEL_GAP, ..Margin::default() };
            x.fill = 0.0;
            x.v_align = VAlign::Fill;
        });
        add(cx, body, root);
        let ov = plain(cx, "Overlay", "PanelOverlay");
        set(cx, ov, |x| x.vis = Vis::SelfHitTestInvisible);
        add(cx, root, ov);
        let back = block(cx, "PanelBack", PANEL_BG);
        add(cx, ov, back);
        let edge = sized(cx, "PanelEdge", f64::NAN, STRIP_W);
        set(cx, edge, |x| x.v_align = VAlign::Top);
        let edge_fill = block(cx, "PanelEdgeFill", accent);
        add(cx, edge, edge_fill);
        add(cx, ov, edge);
        let col = plain(cx, "VerticalBox", "PanelBox");
        set(cx, col, |x| {
            x.vis = Vis::SelfHitTestInvisible;
            x.pad = Margin { l: PANEL_PAD, t: PANEL_PAD + STRIP_W, r: PANEL_PAD, b: 0.0 };
        });
        add(cx, ov, col);

        // the picture, the result's badge on its corner
        let pic_box = sized(cx, "PanelPictureBox", f64::NAN, PICTURE_H);
        add(cx, col, pic_box);
        let pic_ov = plain(cx, "Overlay", "PanelPicture");
        set(cx, pic_ov, |x| x.clip = true);
        add(cx, pic_box, pic_ov);
        let pic_back = block(cx, "PanelPictureBack", NO_PICTURE);
        add(cx, pic_ov, pic_back);
        let (sb, img) = cover_picture(cx, "PanelPictureScale");
        add(cx, pic_ov, sb);
        let badge = plain(cx, "Overlay", "PanelBadge");
        set(cx, badge, |x| {
            x.h_align = HAlign::Left;
            x.v_align = VAlign::Bottom;
        });
        add(cx, pic_ov, badge);

        // the words
        let map = label(cx, "PanelMap", TITLE_FACE, PANEL_MAP_FONT, CREAM);
        set(cx, map, |x| {
            x.upper = true;
            x.wrap_at = PANEL_W - 2.0 * PANEL_PAD;
            x.pad = Margin { t: 18.0, ..Margin::default() };
        });
        add(cx, col, map);
        let mode = label(cx, "PanelMode", BODY_FACE, PANEL_MODE_FONT, CREAM_DIM);
        add(cx, col, mode);
        let tag = label(cx, "PanelTag", BODY_FACE, TAG_FONT, accent);
        set(cx, tag, |x| x.upper = true);
        add(cx, col, tag);

        // the players
        let heading = label(cx, "PanelPlayersHeading", TITLE_FACE, HEADING_FONT, accent);
        set(cx, heading, |x| {
            x.text = custom_text::REPLAY_PLAYERS.to_string();
            x.pad = Margin { t: SECTION_GAP, b: 8.0, ..Margin::default() };
        });
        add(cx, col, heading);
        let players = plain(cx, "VerticalBox", "PanelPlayers");
        add(cx, col, players);

        // the facts: length, played
        let facts = plain(cx, "HorizontalBox", "PanelFacts");
        set(cx, facts, |x| x.pad = Margin { t: SECTION_GAP, ..Margin::default() });
        add(cx, col, facts);
        let mut values = Vec::new();
        for (name, words) in [("Length", custom_text::REPLAY_LENGTH), ("Played", custom_text::REPLAY_PLAYED)] {
            let f = plain(cx, "VerticalBox", name);
            set(cx, f, |x| x.fill = if name == "Played" { 2.0 } else { 1.0 });
            add(cx, facts, f);
            let h = label(cx, "Heading", TITLE_FACE, HEADING_FONT, accent);
            set(cx, h, |x| x.text = words.to_string());
            add(cx, f, h);
            let v = label(cx, "Value", TITLE_FACE, FACT_FONT, CREAM);
            add(cx, f, v);
            values.push(v);
        }

        // the room left, then the actions
        let spacer = plain(cx, "Overlay", "PanelSpacer");
        set(cx, spacer, |x| x.fill = 1.0);
        add(cx, col, spacer);
        let buttons = plain(cx, "HorizontalBox", "PanelButtons");
        set(cx, buttons, |x| {
            x.vis = Vis::SelfHitTestInvisible;
            x.pad = Margin { b: BUTTON_GAP, ..Margin::default() };
        });
        add(cx, col, buttons);
        let watch = find(cx, "Btn_StartMatch");
        cx.view.tree_mut().insert(col, watch, None);
        set(cx, watch, |x| {
            x.h_align = HAlign::Fill;
            x.v_align = VAlign::Bottom;
            x.pad = Margin::default();
            x.fill = 0.0;
        });

        // the line while none is picked (over the details)
        let none = label(cx, "PanelNone", BODY_FACE, PANEL_MODE_FONT, CREAM_DIM);
        set(cx, none, |x| {
            x.text = custom_text::REPLAY_NONE_PICKED.to_string();
            x.h_align = HAlign::Center;
            x.v_align = VAlign::Center;
            x.justify = Justify::Center;
            x.pad = Margin { l: PANEL_PAD, t: 0.0, r: PANEL_PAD, b: 200.0 };
        });
        add(cx, ov, none);

        self.panel = Panel {
            details: vec![pic_box, map, mode, heading, players, facts],
            none: Some(none),
            picture: Some(img),
            picture_box: Some(pic_box),
            badge: Some(badge),
            map: Some(map),
            mode: Some(mode),
            tag: Some(tag),
            players: Some(players),
            length: values.first().copied(),
            played: values.get(1).copied(),
            buttons: Some(buttons),
        };
    }

    /// A ButtonSecondary like the page's BACK in the panel's row of actions, half the row wide.
    fn add_panel_button(&mut self, cx: &mut Cx<'_>, name: &str, label: &str, first: bool, click: u32) -> WidgetId {
        let w = MenuView::create(cx, "UI_ButtonSecondary");
        let back = find(cx, "CancelCustomGameButton");
        let mut props = cx.view.tree().props(back).clone();
        if let serde_json::Value::Object(o) = &mut props {
            o.insert("buttonLabel".into(), json!({ "CultureInvariantString": label }));
            let half = (PANEL_W - 2.0 * PANEL_PAD - BUTTON_GAP) / 2.0;
            o.insert("OverrideSize".into(), json!({ "X": half, "Y": BUTTON_H }));
            for (k, v) in o.clone() {
                cx.view.tree_mut().set_prop(w, &k, v);
            }
        }
        set(cx, w, |x| {
            x.name = name.to_string();
            x.fill = 1.0;
            x.h_align = HAlign::Fill;
            x.pad = Margin { l: if first { 0.0 } else { BUTTON_GAP }, ..Margin::default() };
        });
        if let Some(row) = self.panel.buttons {
            add(cx, row, w);
        }
        let me = cx.w;
        cx.visit::<ButtonSecondary, _>(w, |b, cx| {
            b.set_label(cx, label);
            b.on_click.add(Handler { owner: me, id: click });
        });
        w
    }

    /// The list's lines while it has no rows: '' hides them.
    fn status(&mut self, cx: &mut Cx<'_>, line: &str) {
        let t = find(cx, "ErrorInfoText");
        set(cx, t, |w| {
            w.typeface = Some(STATUS_FACE.to_string());
            w.font_size = STATUS_FONT;
            w.color = CREAM;
            w.justify = Justify::Center;
            w.h_align = HAlign::Center;
            w.v_align = VAlign::Center;
            w.text = line.to_string();
            w.vis = if line.is_empty() { Vis::Collapsed } else { Vis::HitTestInvisible };
        });
        if self.hint.is_none()
            && let Some(parent) = cx.view.tree().widget(t).parent
        {
            let h = label(cx, "ReplaysEmptyHint", BODY_FACE, HINT_FONT, CREAM_DIM);
            set(cx, h, |x| {
                x.text = custom_text::REPLAYS_EMPTY_HINT.to_string();
                x.justify = Justify::Center;
                x.h_align = HAlign::Center;
                x.v_align = VAlign::Center;
                x.pad = Margin { t: STATUS_FONT * 2.6, ..Margin::default() };
            });
            add(cx, parent, h);
            self.hint = Some(h);
        }
        if let Some(h) = self.hint {
            set(cx, h, |x| x.vis = if line.is_empty() { Vis::Collapsed } else { Vis::HitTestInvisible });
        }
        let b = find(cx, "Overlay_87");
        set(cx, b, |x| x.fill = if line.is_empty() { 0.0 } else { LIST_FILL });
        let s = Self::scroll(cx);
        set(cx, s, |x| x.vis = if line.is_empty() { Vis::Visible } else { Vis::Collapsed });
    }

    /// The header's count.
    fn count(&self, cx: &mut Cx<'_>) {
        let Some(c) = self.count else { return };
        let line = if self.rows.is_empty() { String::new() } else { custom_text::replays_count(self.rows.len()) };
        set(cx, c, |x| x.text = line);
    }

    /// The program's list, when it is newer than the one drawn.
    fn take_list(&mut self, cx: &mut Cx<'_>) {
        if !self.shown || cx.view.session.replays.version == self.drawn {
            return;
        }
        self.drawn = cx.view.session.replays.version;
        let rows = cx.view.session.replays.rows.clone();
        self.draw(cx, &rows);
    }

    /// The rows made anew. The selection stays on the same replay, else on the row at its place (a deleted one's
    /// next); a row that had the focus (or nothing had it) hands it to the selected row.
    fn draw(&mut self, cx: &mut Cx<'_>, list: &[ReplayRow]) {
        let focused = cx.view.manager.get_currently_focused(0);
        let had_row_focus = self.rows.iter().any(|r| Some(r.interactor) == focused);
        let was = self.selected.and_then(|i| self.rows.get(i)).map(|r| r.data.path.clone());
        let at = self.selected.unwrap_or(0);
        for r in std::mem::take(&mut self.rows) {
            MenuView::discard(cx, r.entry);
        }
        let mut pictures: Vec<String> = Vec::new();
        for (i, row) in list.iter().enumerate() {
            let (r, mut p) = self.add_row(cx, i, row);
            self.rows.push(r);
            pictures.append(&mut p);
        }
        let maps: Vec<&str> = list.iter().filter_map(|r| r.map.as_deref()).collect();
        pictures.extend(map_pictures(cx.view, &maps).into_iter().flatten());
        cx.view.hold_pictures(PICTURES, pictures.iter().map(String::as_str));
        self.status(cx, if self.rows.is_empty() { custom_text::REPLAYS_EMPTY } else { "" });
        self.count(cx);
        self.selected = was
            .and_then(|p| self.rows.iter().position(|r| r.data.path == p))
            .or_else(|| (!self.rows.is_empty()).then(|| at.min(self.rows.len() - 1)));
        let ctx = self.base.context.clone();
        self.update_context(cx, &ctx);
        self.buttons_follow(cx);
        self.fill_panel(cx);
        if let Some(i) = self.selected {
            self.mark(cx, i, true);
        }
        if (had_row_focus || focused.is_none())
            && let Some(r) = self.selected.and_then(|i| self.rows.get(i))
        {
            let target = r.interactor;
            set_focused(cx, target, false);
        }
    }

    /// One row: the map's picture under a shade, the result's strip and badge, the map and mode, the portraits, the
    /// length and date. Also the portraits' pictures it shows.
    fn add_row(&mut self, cx: &mut Cx<'_>, index: usize, row: &ReplayRow) -> (Row, Vec<String>) {
        let w = MenuView::create(cx, "UI_MatchHistoryEntry");
        let tree = cx.view.tree();
        let interactor = tree.find_in(w, "UI_Interactor");
        let frame = tree.find_in(w, "Overlay_1");
        let hb = tree.find_in(w, "HorizontalBox_0");
        let text_col = tree.find_in(w, "VerticalBox_0");
        let portraits = tree.find_in(w, "Overlay_0");
        let backing = tree.find_in(w, "Image_145");
        let result_col = tree.find_in(w, "VerticalBox_1");
        let mode_text_w = tree.find_in(w, "GameModeText");
        let map_text = tree.find_in(w, "MapText");
        let tag_w = tree.find_in(w, "Spectate_VictoryTextHeader");
        let focus = tree.find_in(w, "UI_FocusedCommon");
        let result = result_text(cx.view, &row.result);
        let result_color = tab_look(cx, &row.result).map_or(PLAIN_BADGE, |l| l.edge);

        // the card: the map's picture cropped to the row, a shade over it (after the focus frame, so the frame
        // shows as an edge around it)
        let card = plain(cx, "Overlay", "ReplayCard");
        set(cx, card, |x| {
            x.clip = true;
            x.pad = Margin { l: 0.0, t: 0.0, r: 0.0, b: 0.0 };
        });
        MenuView::add_child(cx, frame, card, Some(1));
        let back = block(cx, "CardBack", NO_PICTURE);
        add(cx, card, back);
        if let Some(tex) = map_texture(cx.view, row) {
            cx.view.load_texture(&tex);
            let (sb, img) = cover_picture(cx, "CardPicture");
            set(cx, img, |x| x.tex = Some(tex));
            add(cx, card, sb);
        }
        let shade = block(cx, "CardShade", SHADE);
        add(cx, card, shade);

        // the strip and the result's tab first in the row
        let strip = sized(cx, "ResultStrip", STRIP_W, ROW_H);
        let strip_fill = block(cx, "ResultStripFill", result_color);
        add(cx, strip, strip_fill);
        MenuView::add_child(cx, hb, strip, Some(0));
        let tab = match result_tab(cx, &row.result, &result, [BADGE_W, ROW_H, BADGE_ICON], true) {
            Some(t) => t,
            None => sized(cx, "ResultTab", BADGE_W, ROW_H),
        };
        MenuView::add_child(cx, hb, tab, Some(1));

        // the map and mode (and a tag: another version)
        set(cx, text_col, |x| {
            x.fill = 1.0;
            x.clip = true;
            x.v_align = VAlign::Center;
            x.pad = Margin { l: ROW_PAD, t: 0.0, r: ROW_PAD, b: 0.0 };
        });
        let name = map_name(cx.view, row);
        set(cx, map_text, |x| {
            x.text = name;
            x.font_size = MAP_FONT;
            x.color = CREAM;
            x.upper = true;
        });
        // (a long name shrinks to the column's width)
        let at = cx.view.tree().widget(text_col).children.iter().position(|&c| c == map_text);
        let map_fit = fit(cx, map_text);
        cx.view.tree_mut().insert(text_col, map_fit, at);
        let mode = mode_text(cx.view, row);
        set(cx, mode_text_w, |x| {
            x.text = mode;
            x.font_size = MODE_FONT;
            x.color = CREAM_DIM;
        });
        // (the map's line first, then the mode's)
        cx.view.tree_mut().insert(text_col, mode_text_w, None);
        let tag = (!row.playable).then_some(custom_text::REPLAY_OTHER_VERSION);
        let accent = palette_entry(cx, ACCENT);
        cx.view.tree_mut().insert(text_col, tag_w, None);
        set(cx, tag_w, |x| {
            x.text = tag.unwrap_or_default().to_string();
            x.upper = true;
            x.font_size = TAG_FONT;
            x.color = accent;
            x.pad = Margin { t: 4.0, ..Margin::default() };
            x.vis = if tag.is_some() { Vis::HitTestInvisible } else { Vis::Collapsed };
        });
        set(cx, result_col, |x| x.vis = Vis::Collapsed);

        // the portraits, then the length and date
        set(cx, backing, |x| x.vis = Vis::Collapsed);
        cx.view.tree_mut().insert(hb, portraits, None);
        set(cx, portraits, |x| {
            x.v_align = VAlign::Center;
            x.pad = Margin::default();
        });
        let pictures = Self::portraits(cx, w, row);
        let when = sized(cx, "When", WHEN_W, f64::NAN);
        set(cx, when, |x| {
            x.v_align = VAlign::Center;
            x.pad = Margin { l: ROW_PAD, t: 0.0, r: ROW_PAD, b: 0.0 };
        });
        add(cx, hb, when);
        let when_col = plain(cx, "VerticalBox", "WhenBox");
        add(cx, when, when_col);
        let length = label(cx, "Length", TITLE_FACE, LENGTH_FONT, CREAM);
        set(cx, length, |x| {
            x.text = length_text(row.ticks);
            x.h_align = HAlign::Right;
            x.justify = Justify::Right;
        });
        add(cx, when_col, length);
        let date = label(cx, "Date", TITLE_FACE, DATE_FONT, CREAM_DIM);
        set(cx, date, |x| {
            x.text = row.date.clone();
            x.h_align = HAlign::Right;
            x.justify = Justify::Right;
        });
        add(cx, when_col, date);
        set(cx, hb, |x| x.pad = Margin::default());
        // (the card and the row lean as the focus frame does; the words and portraits lean back upright)
        for lean in [card, hb] {
            set(cx, lean, |x| x.transform.shear = [-ROW_SLANT, 0.0]);
        }
        for upright in [text_col, portraits, when] {
            set(cx, upright, |x| x.transform.shear = [ROW_SLANT, 0.0]);
        }

        set(cx, focus, |x| x.pad = Margin { l: -FOCUS_OUT, t: -FOCUS_OUT, r: -FOCUS_OUT, b: -FOCUS_OUT });
        let scroll = Self::scroll(cx);
        batch_set_scroll_box(cx, &[interactor], scroll);
        set_id(cx, interactor, &row.path);
        let i = u32::try_from(index).unwrap_or(ROW_IDS - 1).min(ROW_IDS - 1);
        bind(cx, interactor, |s| &mut s.on_focus, H_ROW_FOCUS + i);
        bind(cx, interactor, |s| &mut s.on_unfocus, H_ROW_UNFOCUS + i);
        bind(cx, interactor, |s| &mut s.on_click, H_ROW_CLICK + i);
        MenuView::add_child(cx, scroll, w, None);
        set(cx, w, |x| {
            x.pad = Margin { l: FOCUS_ROOM, t: FOCUS_OUT, r: FOCUS_ROOM, b: ROW_GAP };
            if !row.playable {
                x.opacity = FADED;
            }
        });
        let r = Row {
            data: row.clone(),
            entry: w,
            interactor,
            map_text,
            mode_text: mode_text_w,
            tag_text: tag_w,
            strip: strip_fill,
            result_color,
            shade,
        };
        (r, pictures)
    }

    /// The fighters' portraits on the row by team (`team_groups`), each in a cell over its side's glow, a gap
    /// between two teams on a line: CharacterPortrait the first, a copy of it each after, all of one size so the row
    /// fits PORTRAITS_W; past four on two lines (a team to a line where each fits four, else the first half, then the
    /// rest), smaller. A fighter the roster lacks shows none.
    fn portraits(cx: &mut Cx<'_>, w: WidgetId, row: &ReplayRow) -> Vec<String> {
        let first = cx.view.tree().find_in(w, "CharacterPortrait");
        let ally = cx.view.tree().find_in(w, "SpectatedAllyPortait");
        let portrait = |cx: &Cx<'_>, i: usize| {
            row.fighters.get(i).and_then(|k| character_of(cx.view, k)).map(|c| c.portrait).filter(|p| !p.is_empty())
        };
        let groups: Vec<Vec<usize>> = team_groups(row)
            .into_iter()
            .map(|g| g.into_iter().filter(|&i| portrait(cx, i).is_some()).collect::<Vec<_>>())
            .filter(|g| !g.is_empty())
            .collect();
        let n: usize = groups.iter().map(Vec::len).sum();
        let two = n > 4;
        let per_line = if two { n.div_ceil(2).max(groups.iter().map(Vec::len).max().unwrap_or(0)).min(4) } else { 4 };
        let laid = lay_out(&groups, per_line, if two { 2 } else { 1 });
        // (the widest line, with its team gaps, fits PORTRAITS_W)
        let widest = laid
            .iter()
            .map(|l| {
                let splits = l.windows(2).filter(|p| p[0].1 != p[1].1).count() as f64;
                (l.len() as f64, splits)
            })
            .fold((1.0_f64, 0.0_f64), |a, b| if b.0 + b.1 > a.0 + a.1 { b } else { a });
        let (count, splits) = widest;
        let room = PORTRAITS_W - splits * TEAM_GAP;
        let size = (if two { PORTRAIT_TWO_LINES } else { PORTRAIT })
            .min((room - PORTRAIT_GAP * (count - 1.0 - splits).max(0.0)) / count);
        let style = cx.view.tree().widget(first).clone();
        let Some(home) = cx.view.tree().widget(first).parent else { return Vec::new() };
        let at = cx.view.tree().widget(home).children.iter().position(|&c| c == first);
        // (one line: the cells where the first portrait was; two: a box of two rows there)
        let mut lines = vec![home];
        if laid.len() > 1 {
            let col = plain(cx, "VerticalBox", "PortraitLines");
            set(cx, col, |x| x.v_align = VAlign::Center);
            add(cx, home, col);
            lines.clear();
            for k in 0..laid.len() {
                let line = plain(cx, "HorizontalBox", "PortraitLine");
                set(cx, line, |x| x.pad = Margin { t: if k == 0 { 0.0 } else { PORTRAIT_GAP }, ..Margin::default() });
                add(cx, col, line);
                lines.push(line);
            }
        }
        let mut shown = Vec::new();
        let mut place = if laid.len() > 1 { None } else { at };
        for (line, slots) in lines.iter().copied().zip(&laid) {
            for (k, &(i, g)) in slots.iter().enumerate() {
                let Some(p) = portrait(cx, i) else { continue };
                let new_team = k > 0 && slots[k - 1].1 != g;
                let img = if shown.is_empty() {
                    first
                } else {
                    let img = plain(cx, "Image", "CharacterPortrait");
                    set(cx, img, |x| {
                        x.brush_tint = style.brush_tint;
                        x.color = style.color;
                    });
                    img
                };
                set(cx, img, |x| {
                    x.tex = Some(p.clone());
                    x.mid = None;
                    x.brush_w = size;
                    x.brush_h = size;
                    x.vis = Vis::HitTestInvisible;
                    x.h_align = HAlign::Center;
                    x.v_align = VAlign::Center;
                    x.pad = Margin::default();
                });
                let cell = portrait_cell(cx, img, size, side_of(row, i));
                let gap = if k == 0 {
                    0.0
                } else if new_team {
                    TEAM_GAP
                } else {
                    PORTRAIT_GAP
                };
                set(cx, cell, |x| {
                    x.h_align = style.h_align;
                    x.v_align = VAlign::Center;
                    x.pad = Margin { l: gap, ..Margin::default() };
                });
                cx.view.tree_mut().insert(line, cell, place);
                place = place.map(|a| a + 1);
                shown.push(p);
            }
        }
        if shown.is_empty() {
            set(cx, first, |x| x.vis = Vis::Hidden);
        }
        set(cx, ally, |x| x.vis = Vis::Collapsed);
        shown
    }

    /// The panel drawn for the selected row (its details hidden and a line shown while none is).
    fn fill_panel(&mut self, cx: &mut Cx<'_>) {
        let p = self.panel.clone();
        let row = self.selected.and_then(|i| self.rows.get(i)).map(|r| r.data.clone());
        for &w in &p.details {
            let on = row.is_some();
            set(cx, w, |x| x.vis = if on { Vis::SelfHitTestInvisible } else { Vis::Collapsed });
        }
        // (an empty list says so itself)
        if let Some(none) = p.none {
            let on = row.is_none() && !self.rows.is_empty();
            set(cx, none, |x| x.vis = if on { Vis::HitTestInvisible } else { Vis::Collapsed });
        }
        let facts = [p.length, p.played];
        let Some(row) = row else {
            for w in facts.into_iter().flatten().chain(p.picture) {
                set(cx, w, |x| {
                    x.text = String::new();
                    x.tex = None;
                });
            }
            if let Some(t) = p.tag {
                set(cx, t, |x| x.vis = Vis::Collapsed);
            }
            if let Some(players) = p.players {
                for c in cx.view.tree().widget(players).children.clone() {
                    MenuView::discard(cx, c);
                }
            }
            return;
        };
        if let Some(img) = p.picture {
            let tex = map_texture(cx.view, &row);
            if let Some(t) = &tex {
                cx.view.load_texture(t);
            }
            set(cx, img, |x| {
                x.vis = if tex.is_some() { Vis::HitTestInvisible } else { Vis::Hidden };
                x.tex = tex;
            });
        }
        let result = result_text(cx.view, &row.result);
        if let Some(b) = p.badge {
            for c in cx.view.tree().widget(b).children.clone() {
                MenuView::discard(cx, c);
            }
            if let Some(tab) = result_tab(cx, &row.result, &result, [PANEL_TAB_W, PANEL_TAB_H, PANEL_TAB_ICON], false) {
                add(cx, b, tab);
            }
        }
        let big = row.fighters.len() > 4;
        if let Some(pb) = p.picture_box {
            set(cx, pb, |x| x.h_override = if big { BIG_PICTURE_H } else { PICTURE_H });
        }
        let name = map_name(cx.view, &row);
        let mode = mode_text(cx.view, &row);
        let tag = if row.playable { "" } else { custom_text::REPLAY_OTHER_VERSION };
        let texts = [
            (p.map, name),
            (p.mode, mode),
            (p.tag, tag.to_string()),
            (p.length, length_text(row.ticks)),
            (p.played, row.date.clone()),
        ];
        for (w, t) in texts {
            if let Some(w) = w {
                set(cx, w, |x| x.text = t);
            }
        }
        if let Some(t) = p.tag {
            let on = !tag.is_empty();
            set(cx, t, |x| x.vis = if on { Vis::HitTestInvisible } else { Vis::Collapsed });
        }
        if let Some(players) = p.players {
            self.fill_players(cx, players, &row);
        }
    }

    /// The panel's players by team (`team_groups`), each portrait over its side's glow: up to four a
    /// portrait and the fighter's name beside it, two to a line; past four (a big match) up to four to a line, a
    /// portrait over its name. A team to a line where each fits one, else in turn with a gap between two teams on a
    /// line; short lines keep the columns.
    fn fill_players(&self, cx: &mut Cx<'_>, players: WidgetId, row: &ReplayRow) {
        for c in cx.view.tree().widget(players).children.clone() {
            MenuView::discard(cx, c);
        }
        let n = row.fighters.len();
        let big = n > 4;
        let groups = team_groups(row);
        let per_line = if big { n.div_ceil(2).max(groups.iter().map(Vec::len).max().unwrap_or(0)).min(4) } else { 2 };
        let laid = lay_out(&groups, per_line, 2);
        let size = if big { BIG_PLAYER_PORTRAIT } else { PLAYER_PORTRAIT };
        for slots in &laid {
            let l = plain(cx, "HorizontalBox", "PlayersLine");
            set(cx, l, |x| x.pad = Margin { b: if big { 12.0 } else { 8.0 }, ..Margin::default() });
            add(cx, players, l);
            for (k, &(i, g)) in slots.iter().enumerate() {
                let team_gap = if k > 0 && slots[k - 1].1 != g { TEAM_GAP } else { 0.0 };
                let key = &row.fighters[i];
                let who = character_of(cx.view, key);
                let cell = plain(cx, if big { "VerticalBox" } else { "HorizontalBox" }, "Player");
                set(cx, cell, |x| {
                    x.fill = 1.0;
                    x.clip = true;
                    x.pad = Margin { l: team_gap, r: if big { 6.0 } else { 12.0 }, ..Margin::default() };
                });
                add(cx, l, cell);
                let img = plain(cx, "Image", "PlayerPortrait");
                let tex = who.as_ref().map(|c| c.portrait.clone()).filter(|t| !t.is_empty());
                set(cx, img, |x| {
                    x.color = [1.0; 4];
                    x.brush_tint = [1.0; 4];
                    x.brush_w = size;
                    x.brush_h = size;
                    x.h_align = HAlign::Center;
                    x.v_align = VAlign::Center;
                    x.vis = if tex.is_some() { Vis::HitTestInvisible } else { Vis::Hidden };
                    x.tex = tex;
                });
                let pc = portrait_cell(cx, img, size, side_of(row, i));
                set(cx, pc, |x| {
                    x.h_align = if big { HAlign::Center } else { HAlign::Left };
                    x.v_align = VAlign::Center;
                });
                add(cx, cell, pc);
                let words = plain(cx, "VerticalBox", "PlayerWords");
                set(cx, words, |x| {
                    x.fill = 1.0;
                    x.v_align = VAlign::Center;
                    x.pad = if big {
                        Margin { t: 4.0, ..Margin::default() }
                    } else {
                        Margin { l: 14.0, ..Margin::default() }
                    };
                });
                add(cx, cell, words);
                let name = who.map(|c| c.display_name).filter(|n| !n.is_empty()).unwrap_or_else(|| key.clone());
                let nt = label(cx, "PlayerName", TITLE_FACE, if big { BIG_PLAYER_FONT } else { PLAYER_FONT }, CREAM);
                set(cx, nt, |x| {
                    x.text = name;
                    x.upper = true;
                });
                let n_fit = fit(cx, nt);
                if big {
                    set(cx, nt, |x| x.h_align = HAlign::Center);
                }
                add(cx, words, n_fit);
            }
            // (a short line keeps the columns)
            for _ in slots.len()..per_line {
                let f = plain(cx, "Overlay", "PlayerRoom");
                set(cx, f, |x| x.fill = 1.0);
                add(cx, l, f);
            }
        }
    }

    /// WATCH and DELETE as the selected row allows (SHOW IN FOLDER always).
    fn buttons_follow(&mut self, cx: &mut Cx<'_>) {
        let sel = self.selected.and_then(|i| self.rows.get(i));
        let (any, playable) = sel.map_or((false, false), |r| (true, r.data.playable));
        let watch = find(cx, "Btn_StartMatch");
        let wi = Self::button_interactor(cx, watch);
        interactor::set_interactable(cx, wi, playable);
        if let Some(d) = self.delete_button {
            let i = Self::button_interactor(cx, d);
            interactor::set_interactable(cx, i, any);
        }
    }

    /// The row drawn as the selection, quietly: its picture's shade lighter while selected (the focus frame marks
    /// it), the words in their own colours either way.
    fn mark(&self, cx: &mut Cx<'_>, i: usize, on: bool) {
        let Some(r) = self.rows.get(i) else { return };
        let (map, strip, result, shade) = (r.map_text, r.strip, r.result_color, r.shade);
        set(cx, map, |x| x.color = CREAM);
        set(cx, strip, |x| x.brush_color = result);
        set(cx, shade, |x| x.brush_color = if on { SHADE_SELECTED } else { SHADE });
        self.plain_words(cx, i);
    }

    /// The row's mode and tag in their own colours again (the entry's unfocus draws them as its own lines).
    fn plain_words(&self, cx: &mut Cx<'_>, i: usize) {
        let Some(r) = self.rows.get(i) else { return };
        let (mode, tag) = (r.mode_text, r.tag_text);
        let accent = palette_entry(cx, ACCENT);
        set(cx, mode, |x| x.color = CREAM_DIM);
        set(cx, tag, |x| x.color = accent);
    }

    fn select(&mut self, cx: &mut Cx<'_>, i: usize) {
        if let Some(old) = self.selected.filter(|&o| o != i) {
            self.mark(cx, old, false);
        }
        let moved = self.selected != Some(i);
        self.selected = Some(i);
        self.mark(cx, i, true);
        self.buttons_follow(cx);
        if moved {
            self.fill_panel(cx);
        }
    }

    /// Watch: the menus leave through a fade to black for the replay's match (`REPLAY_LEVEL`).
    fn watch(&mut self, cx: &mut Cx<'_>, i: usize) {
        let Some(r) = self.rows.get(i).filter(|r| r.data.playable) else { return };
        let path = r.data.path.clone();
        cx.view.session.replays.reopen = true;
        cx.post("ui_menu_confirm");
        Manager::dismiss_all_modals(cx);
        Manager::transition(
            cx,
            TransitionParams { next_level: REPLAY_LEVEL.into(), kind: 0, level_options: path, ..Default::default() },
        );
    }

    /// SHOW IN FOLDER: the program opens the replays folder, the selected replay selected in it (none: the folder
    /// alone).
    fn open_folder(&mut self, cx: &mut Cx<'_>) {
        let select = self.selected.and_then(|i| self.rows.get(i)).map(|r| r.data.path.clone());
        cx.view.session.replays.cmds.push(ReplayCmd::OpenFolder { select });
    }

    /// DELETE's confirm: its left button deletes.
    fn ask_delete(&mut self, cx: &mut Cx<'_>) {
        let Some(r) = self.selected.and_then(|i| self.rows.get(i)) else { return };
        self.deleting = Some(r.data.path.clone());
        let params = DialogParams {
            title: custom_text::REPLAY_DELETE_TITLE.to_string(),
            body: custom_text::REPLAY_DELETE_BODY.to_string(),
            button_left_label: custom_text::REPLAY_DELETE.to_string(),
            button_right_label: custom_text::REPLAY_CANCEL.to_string(),
            ..DialogParams::default()
        };
        let d = Manager::show_dialog(cx, params);
        let h = Handler { owner: cx.w, id: H_DELETE_YES };
        if let Some(d) = cx.view.dialog(d) {
            d.button_left_clicked().add(h);
        }
    }

    fn delete(&mut self, cx: &mut Cx<'_>) {
        let Some(path) = self.deleting.take() else { return };
        let st = &mut cx.view.session.replays;
        st.cmds.push(ReplayCmd::Delete { path });
        st.wanted = true;
    }

    pub fn update_context(&mut self, cx: &mut Cx<'_>, ctx: &str) {
        self.base.context = ctx.to_string();
        let mut list = vec![Self::button_interactor(cx, find(cx, "Btn_StartMatch"))];
        list.extend(self.rows.iter().map(|r| r.interactor));
        for b in [self.delete_button, self.folder_button].into_iter().flatten() {
            list.push(Self::button_interactor(cx, b));
        }
        batch_set_context(cx, &list, ctx);
        let social = find(cx, "UI_SocialPanel_CustomGame");
        cx.visit::<SocialPanel, _>(social, |p, cx| p.update_context(cx, ctx));
        let nav = find(cx, "WBP_GlobalNav_CustomGame");
        cx.visit::<GlobalNav, _>(nav, |n, cx| n.update_context_global_nav(cx, ctx, true, false));
        for other in live(cx, "WBP_GlobalNav").into_iter().filter(|&o| o != nav) {
            cx.visit::<GlobalNav, _>(other, |n, _| n.refresh_context_paused = true);
        }
    }
}

impl Modal for ReplaysBrowser {
    fn pre_show(&mut self, cx: &mut Cx<'_>, id: &str) {
        self.base.pre_show(cx, id);
        let me = cx.w;
        cx.view.manager.on_scroll.add(Handler { owner: me, id: H_SCROLL });
        let s = Self::scroll(cx);
        cx.view.manager.register_scrollbox(s);
    }

    /// (after Construct: the buttons' PreConstruct has set their labels from the tree)
    fn post_show(&mut self, cx: &mut Cx<'_>, _instructions: &str, _extra_data: &str) {
        self.shown = true;
        let watch = find(cx, "Btn_StartMatch");
        cx.visit::<ButtonMain, _>(watch, |b, cx| b.set_label(cx, custom_text::REPLAY_WATCH));
        // (WATCH the panel's width: its OverrideSize was read by its PreConstruct)
        let wb = cx.view.tree().find_in(watch, "SizeBox_0");
        set(cx, wb, |x| x.w_override = PANEL_W - 2.0 * PANEL_PAD);
        // Deviation: the port's own screen leaves the page's BACK out (the nav bar's back arrow and the cancel leave);
        // it stays in the tree, hidden and off, as the panel buttons' pattern.
        let back = find(cx, "CancelCustomGameButton");
        set(cx, back, |x| x.vis = Vis::Collapsed);
        let bi = Self::button_interactor(cx, back);
        interactor::set_interactable(cx, bi, false);
        if self.delete_button.is_none() {
            self.delete_button =
                Some(self.add_panel_button(cx, "buttonDelete", custom_text::REPLAY_DELETE, true, H_DELETE));
            self.folder_button = Some(self.add_panel_button(
                cx,
                "buttonShowInFolder",
                custom_text::REPLAY_SHOW_IN_FOLDER,
                false,
                H_SHOW_IN_FOLDER,
            ));
            Self::header_colors(cx);
        }
        self.status(cx, "");
        self.fill_panel(cx);
        let guid = cx.view.manager.new_guid();
        self.update_context(cx, &guid);
        self.buttons_follow(cx);
        // (the focus goes to the selected row once the list is drawn)
        // (the list read at the frame's end; drawn when it comes)
        let st = &mut cx.view.session.replays;
        st.wanted = true;
        self.drawn = st.version;
    }

    fn pre_dismiss(&mut self, cx: &mut Cx<'_>) {
        self.base.pre_dismiss(cx);
    }

    fn post_dismiss(&mut self, cx: &mut Cx<'_>) {
        self.shown = false;
        for n in live(cx, "WBP_GlobalNav") {
            cx.visit::<GlobalNav, _>(n, |n, _| n.refresh_context_paused = false);
        }
        let s = Self::scroll(cx);
        cx.view.manager.unregister_scrollbox(s);
    }

    fn request_dismiss(&mut self, cx: &mut Cx<'_>, _reason: &str, _from_cancel: bool) {
        let id = self.base.modal_id.clone();
        Manager::dismiss_modal(cx, &id);
    }

    fn get_modal_context(&self) -> String {
        self.base.get_modal_context()
    }
}

impl Controller for ReplaysBrowser {
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        for n in LEFT_OUT {
            if let Some(w) = cx.view.tree().find_opt(cx.w, n) {
                cx.view.tree_mut().remove(w);
            }
        }
        self.header(cx);
        self.build_panel(cx);
        let me = cx.w;
        let watch = find(cx, "Btn_StartMatch");
        cx.visit::<ButtonMain, _>(watch, |b, _| b.on_click.add(Handler { owner: me, id: H_WATCH }));
        let s = Self::scroll(cx);
        let p = cx.view.tree().widget(s).pad;
        set(cx, s, |x| x.pad = Margin { l: p.l - FOCUS_ROOM, r: p.r - FOCUS_ROOM, ..p });
    }

    fn construct(&mut self, cx: &mut Cx<'_>) {
        slot_z_order(cx, &["WBP_GlobalNav_CustomGame", "UI_SocialPanel_CustomGame"], 1);
        let b = find(cx, "SizeBox_242");
        fill_page(cx, b);
    }

    fn tick(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        let b = find(cx, "SizeBox_242");
        fill_page(cx, b);
        self.take_list(cx);
    }

    fn destruct(&mut self, cx: &mut Cx<'_>) {
        self.shown = false;
        let me = cx.w;
        cx.view.manager.on_scroll.remove(Handler { owner: me, id: H_SCROLL });
        cx.view.release_pictures(PICTURES);
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        match id {
            H_WATCH => {
                if let Some(i) = self.selected {
                    self.watch(cx, i);
                }
            }
            H_SHOW_IN_FOLDER => self.open_folder(cx),
            H_DELETE => self.ask_delete(cx),
            H_DELETE_YES => self.delete(cx),
            id if (H_ROW_FOCUS..H_ROW_FOCUS + ROW_IDS).contains(&id) => {
                self.select(cx, (id - H_ROW_FOCUS) as usize);
            }
            // (after the row's own unfocus: the selection stays drawn)
            id if (H_ROW_UNFOCUS..H_ROW_UNFOCUS + ROW_IDS).contains(&id) => {
                let i = (id - H_ROW_UNFOCUS) as usize;
                self.mark(cx, i, self.selected == Some(i));
                self.plain_words(cx, i);
            }
            id if (H_ROW_CLICK..H_ROW_CLICK + ROW_IDS).contains(&id) => {
                let i = (id - H_ROW_CLICK) as usize;
                self.select(cx, i);
                self.watch(cx, i);
            }
            H_SCROLL => {
                let Some((p, _, amount)) = arg.downcast_ref::<(i32, i32, f64)>() else { return };
                if cx.view.manager.get_current_context(*p) != self.base.context {
                    return;
                }
                let s = Self::scroll(cx);
                crate::menu::scroll::scroll_list(cx.view.tree_mut(), s, *amount);
            }
            _ => {}
        }
    }

    fn as_modal(&mut self) -> Option<&mut dyn Modal> {
        Some(self)
    }
}

/// Opens the Replays screen (the home screen's REPLAYS, and the main menu after a replay watched from it).
pub fn open(cx: &mut Cx<'_>) {
    if cx.view.manager.get_modal(MODAL_ID).is_none() {
        Manager::show_modal(cx, CLASS, MODAL_ID, "", "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_reads_as_minutes_and_seconds() {
        assert_eq!(length_text(0), "0:00");
        assert_eq!(length_text(59), "0:00");
        assert_eq!(length_text(60 * 75), "1:15");
        assert_eq!(length_text(60 * 600 + 30), "10:00");
    }

    #[test]
    fn a_new_list_moves_the_version_and_ends_the_ask() {
        let mut s = ReplaysState { wanted: true, ..ReplaysState::default() };
        s.set_rows(Vec::new());
        assert_eq!((s.version, s.wanted), (1, false));
    }
}
