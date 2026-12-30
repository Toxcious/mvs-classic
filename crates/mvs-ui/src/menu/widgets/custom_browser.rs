//! Classic's public custom games browser. WBP_CustomGame supplies the header, scroll area and buttons.
//! UI_MatchHistoryEntry holds each room. Joining a row follows the same path as entering its code.

use std::any::Any;

use serde_json::json;

use super::common::{ModalBase, fill_page, palette_entry};
use super::controls::buttons::{ButtonMain, ButtonSecondary};
use super::controls::interactor::{self, batch_set_context};
use super::controls::interactor::{batch_set_scroll_box, set_focused};
use super::controls::{bind, set_id};
use super::controls::{find, slot_z_order, wd};
use super::custom_game::{TOP_BUTTONS_PAD, TOP_GAP};
use super::dialogs::SetUsername;
use super::nav::{GlobalNav, live};
use super::social::SocialPanel;
use crate::bundle::Rgba;
use crate::menu::controller::{Controller, Cx, Handler};
use crate::menu::custom_text::{self, browser as words};
use crate::menu::hydra::picture_name;
use crate::menu::list_look::{self, ACCENT, BODY_FACE, CREAM, CREAM_DIM, TITLE_FACE};
use crate::menu::list_look::{add, block, fit, label, lean_row, mark_card, plain, row_card, set, sized};
use crate::menu::lobby;
use crate::menu::manager::{Manager, Modal};
use crate::menu::online::{BrowseAnswer, BrowseNote, BrowsedGame, OnlineCmd, OnlineLine};
use crate::menu::online_line::{LinePlace, LineWidget};
use crate::menu::own_profile::profile_icon_by_asset;
use crate::menu::pictures::map_pictures;
use crate::menu::view::MenuView;
use crate::slate::{HAlign, Justify, Margin, VAlign, Vis, WidgetId};
use mvs_net::backend::BackendKind;
use mvs_net::service::api::BrowseWhy;
use mvs_protocol::lobby_listing::ListingState;
use mvs_protocol::lobby_rules::LobbyStyle;

/// The Game strings the screen shows (the menu's text table).
mod texts {
    pub const TITLE: &str = "32F116FE401FD7FA44F89C8092021B79"; // CUSTOM GAMES
    pub const SEARCHING: &str = "EB42CDE54D3512A10657468E2200EF9D"; // Searching
    pub const JOIN_CODE: &str = "D55C2EE74ADE85593595F5AA556BEDB2"; // Join Lobby (the code box's title)
    /// The history row's Free For All mode name (ETeamStyle's; the lobby's Versus is the port's own word).
    pub const MODE_FFA: &str = "0ABB0A3F43B89BD6A9FB1E8029AF6935";
}

const PICTURES: &str = "customGames";
/// The next search after an answer: a lobby set public shows within about this long (the relay lists it at once).
/// Unverified: the port's own number; 12 searches a minute, the relay allows 60, Epic's search limit is not known.
const AUTO_REFRESH_S: f64 = 5.0;
/// The header's banner this much lower than the lobby page's, so the top buttons sit inside it with room under them.
const HEADER_MORE: f64 = 40.0;
const SEARCH_REST_S: f64 = 2.0;
/// A row: its height, the strip on its left, the room inside its edges, the gap under it.
const ROW_H: f64 = 154.0;
const STRIP_W: f64 = 10.0;
const ROW_PAD: f64 = 26.0;
const ROW_GAP: f64 = 19.0;
/// The host's icon (the tree's portrait, square).
const ICON: f64 = 104.0;
const SEATS_W: f64 = 172.0;
const RIGHT_W: f64 = 400.0;
const END_PAD: f64 = 20.0;
/// A row's focus frame is this much bigger on each side than its card; the room the list leaves for it.
const FOCUS_OUT: f64 = 8.0;
const FOCUS_ROOM: f64 = 25.0;
/// Between the mode and the map (spaces, the user's choice).
const MODE_SEP: &str = "     ";
const NAME_FONT: f64 = 46.0;
const MODE_FONT: f64 = 23.0;
const STATUS_FONT: f64 = 30.0;
const TAG_FONT: f64 = 19.0;
/// The strip of a row that cannot be joined (a joinable one's is the accent).
const DIM_STRIP: Rgba = [0.3, 0.33, 0.38, 1.0];
/// REFRESH's word: DT_ModifierGlossary row 17's name (the Refresh modifier), the build's only plain "Refresh".
const REFRESH_TABLE: &str = "DT_ModifierGlossary";
const REFRESH_ROW: usize = 16;
/// The lobby page's parts the browser leaves out: the settings column and its divider, the teams, the spectator rows
/// and the loading cover (its sidebar and social panel stay, as on the lobby page).
const LEFT_OUT: [&str; 7] = [
    "SizeBox_4",
    "Image",
    "WBP_CustomGameTeam_ffa",
    "HorizontalBox_408",
    "SpectatorDivider",
    "AddSpectatorsBox",
    "LoadingIndicator",
];
/// The buttons are the page's BACK's size, TOP_W wide.
const TOP_W: f64 = 400.0;
/// Leave five complete rows and room for the last focus outline above the footer.
const BUTTON_GAP: f64 = 80.0;
const LIST_FILL: f64 = 3.0;

/// The online line (online_line.rs), while something is wrong: bottom left of the page under the header's icon, its
/// foot level with CREATE LOBBY's.
const LINE_PLACE: LinePlace = LinePlace {
    h_align: HAlign::Left,
    v_align: VAlign::Bottom,
    pad: Margin { l: 220.0, t: 0.0, r: 0.0, b: 49.0 },
    head_size: 26.0,
    advice_size: 18.0,
    wrap: 820.0,
    advice_lines: 0,
};

const H_CREATE: u32 = 1;
const H_REFRESH: u32 = 3;
const H_CODE: u32 = 4;
const H_SCROLL: u32 = 5;
const H_BOX_CODE: u32 = 6;
const H_BOX_DISMISSED: u32 = 7;
/// A row's interactor events: `+ the row's index`.
const H_ROW_CLICK: u32 = 0x1_0000;
const H_ROW_FOCUS: u32 = 0x2_0000;
const H_ROW_UNFOCUS: u32 = 0x3_0000;
const R_REST: u32 = 1;
/// The automatic search of generation g: `R_AUTO + g`.
const R_AUTO: u32 = 0x1_0000;

/// A row of the list.
#[derive(Debug)]
struct Row {
    code: String,
    joinable: bool,
    entry: WidgetId,
    interactor: WidgetId,
    /// The words the entry's focus turns orange, set back to their own colours (`mark`).
    name_text: WidgetId,
    mode_text: WidgetId,
    right_text: WidgetId,
    arrow: WidgetId,
    tag_text: WidgetId,
    /// The shade over the card's picture.
    shade: WidgetId,
}

/// A lobby's player slots and the backend's member limit both have to allow a join.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Availability {
    Open,
    Full,
    Playing,
    Incompatible,
}

impl Availability {
    fn of(g: &BrowsedGame, compat: &str) -> Self {
        let l = &g.listing;
        if l.compat != compat {
            Self::Incompatible
        } else if l.state == ListingState::Match {
            Self::Playing
        } else if l.players >= l.slots || g.members >= g.max {
            Self::Full
        } else {
            Self::Open
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Open => words::OPEN,
            Self::Full => words::FULL,
            Self::Playing => words::IN_MATCH,
            Self::Incompatible => words::MISMATCH,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Searching,
    Empty,
    Failed(&'static str),
    Rooms { open: usize, partial: bool },
}

impl Page {
    fn answer(why: &BrowseNote, rows: &[Row]) -> Self {
        if !rows.is_empty() {
            let open = rows.iter().filter(|r| r.joinable).count();
            return Self::Rooms { open, partial: !matches!(why, BrowseNote::Net(BrowseWhy::All)) };
        }
        match why {
            BrowseNote::Net(BrowseWhy::All) => Self::Empty,
            BrowseNote::NoAnswer => Self::Failed(words::TIMEOUT),
            BrowseNote::NoApp | BrowseNote::Net(BrowseWhy::Offline { .. }) => Self::Failed(words::OFFLINE),
            BrowseNote::Net(_) => Self::Failed(words::RETRY),
        }
    }

    fn footer(self) -> &'static str {
        match self {
            Self::Rooms { partial: false, .. } => words::AUTO_REFRESH,
            Self::Rooms { partial: true, .. } => words::PARTIAL,
            Self::Failed(_) => words::AUTO_RETRY,
            _ => "",
        }
    }
}

fn picture(cx: &mut Cx<'_>, tex: &str, w: f64, h: f64) -> WidgetId {
    let image = plain(cx, "Image", tex);
    set(cx, image, |x| {
        x.tex = Some(tex.into());
        x.brush_w = w;
        x.brush_h = h;
        x.color = [1.0; 4];
        x.brush_tint = [1.0; 4];
        x.v_align = VAlign::Center;
        x.h_align = HAlign::Center;
    });
    image
}

/// The same fixed widths in the heading and in each room. The name takes the extra space on wide screens.
fn column(cx: &mut Cx<'_>, parent: WidgetId, child: WidgetId, width: f64) -> WidgetId {
    let cell = sized(cx, "LobbyColumn", width, f64::NAN);
    set(cx, cell, |x| x.v_align = VAlign::Center);
    set(cx, child, |x| {
        x.h_align = HAlign::Center;
        x.v_align = VAlign::Center;
    });
    add(cx, cell, child);
    add(cx, parent, cell);
    cell
}

const TREE: &str = "MapBG_TreeFort";
const TROPHY: &str = "MapBG_TrophyRoom";
const SKY: &str = "MapBG_M011";
const CAVE: &str = "MapBG_Batcave";
const MUTED: Rgba = [0.40, 0.53, 0.62, 1.0];
const MAP_SHADE: Rgba = [0.002, 0.008, 0.028, 0.25];

/// The menu's LeftMask fades out halfway across the image. Start its mirror under the seat count
/// so the lightest stages still have a dark field behind both right-hand columns.
fn row_contrast(cx: &mut Cx<'_>, card: WidgetId) {
    let ink = [0.002, 0.008, 0.028, 0.91];
    for (right, width) in [(false, 236.0), (true, SEATS_W + RIGHT_W + END_PAD)] {
        let line = plain(cx, "HorizontalBox", "LobbyContrast");
        let edge = sized(cx, "LobbyEnd", width, 1.0);
        let fill = block(cx, "LobbyInk", ink);
        add(cx, edge, fill);
        add(cx, line, edge);
        let fade = picture(cx, "MI_GradientMask_Vertical_LtoR", 1.0, 1.0);
        set(cx, fade, |x| {
            x.fill = 1.0;
            x.h_align = HAlign::Fill;
            x.v_align = VAlign::Fill;
            x.color = ink;
            if right {
                x.transform.scale[0] = -1.0;
                x.pad.l = 640.0;
            }
        });
        MenuView::add_child(cx, line, fade, right.then_some(0));
        add(cx, card, line);
    }
}

#[derive(Debug)]
struct PageWidgets {
    heading: WidgetId,
    count: WidgetId,
    footer: WidgetId,
    foot_text: WidgetId,
    hint: WidgetId,
    frame: WidgetId,
    stage: WidgetId,
    icon: WidgetId,
}

impl PageWidgets {
    fn new(cx: &mut Cx<'_>) -> Self {
        let accent = palette_entry(cx, ACCENT);
        let heading = plain(cx, "HorizontalBox", "PublicLobbies");
        let text = label(cx, "LobbyListTitle", TITLE_FACE, 24.0, CREAM);
        set(cx, text, |x| {
            x.text = words::PUBLIC.into();
            x.v_align = VAlign::Center;
            x.pad.l = 10.0;
        });
        add(cx, heading, text);
        let count = label(cx, "OpenLobbies", TITLE_FACE, 24.0, accent);
        set(cx, count, |x| {
            x.pad.l = 16.0;
            x.v_align = VAlign::Center;
        });
        add(cx, heading, count);
        let spacer = sized(cx, "LobbyRule", 1.0, 3.0);
        set(cx, spacer, |x| {
            x.fill = 1.0;
            x.v_align = VAlign::Center;
            x.pad = Margin { l: 32.0, r: 32.0, ..Margin::default() };
        });
        let rule = block(cx, "LobbyRuleFill", [0.04, 0.06, 0.1, 1.0]);
        add(cx, spacer, rule);
        add(cx, heading, spacer);
        for (caption, width) in [(words::SEATS, SEATS_W), (words::STATUS, RIGHT_W)] {
            let label = label(cx, "LobbyHeading", TITLE_FACE, 24.0, MUTED);
            wd(cx, label).text = caption.into();
            column(cx, heading, label, width);
        }
        let header = sized(cx, "LobbyListHeading", f64::NAN, 68.0);
        wd(cx, heading).pad.r = END_PAD;
        add(cx, header, heading);
        let parent = find(cx, "VerticalBox_0");
        MenuView::add_child(cx, parent, header, Some(0));

        let footer = plain(cx, "HorizontalBox", "RefreshNote");
        let spin = picture(cx, "ui_icons_spinner", 32.0, 32.0);
        wd(cx, spin).opacity = 0.72;
        add(cx, footer, spin);
        let foot_text = label(cx, "RefreshText", BODY_FACE, 26.0, MUTED);
        set(cx, foot_text, |x| {
            x.pad.l = 16.0;
            x.v_align = VAlign::Center;
        });
        add(cx, footer, foot_text);
        set(cx, footer, |x| {
            x.h_align = HAlign::Left;
            x.v_align = VAlign::Bottom;
            x.pad = Margin { l: 214.0, b: 64.0, ..Margin::default() };
        });
        let overlay = find(cx, "Overlay_128");
        add(cx, overlay, footer);

        let area = find(cx, "Overlay_87");
        let title = find(cx, "ErrorInfoText");
        set(cx, title, |x| {
            x.typeface = Some("Norms-ExtraBoldItalic".into());
            x.font_size = 61.0;
            x.color = CREAM;
            x.shadow_color = [0.003, 0.005, 0.017, 1.0];
            x.shadow_offset = [0.0, 6.0];
            x.letter_spacing = -30.0;
            x.justify = Justify::Center;
            x.h_align = HAlign::Center;
            x.v_align = VAlign::Center;
            x.transform.translation[1] = 145.0;
        });
        let hint = label(cx, "CustomGamesEmptyHint", BODY_FACE, 31.0, [0.69, 0.77, 0.84, 1.0]);
        set(cx, hint, |x| {
            x.justify = Justify::Center;
            x.h_align = HAlign::Center;
            x.v_align = VAlign::Center;
            x.transform.translation[1] = 240.0;
        });
        add(cx, area, hint);

        let art = plain(cx, "Overlay", "LobbySearchArt");
        set(cx, art, |x| {
            x.h_align = HAlign::Center;
            x.v_align = VAlign::Center;
            x.transform.translation[1] = -110.0;
        });
        for (map, side) in [(TREE, -1.0), (TROPHY, 1.0)] {
            let (card, _) = map_card(cx, art, map, 376.0, 214.0, 5.0);
            set(cx, card, |x| {
                x.transform.translation = [290.0 * side, 24.0];
                x.transform.angle = 8.0 * side;
                x.opacity = 0.7;
            });
        }
        let (frame, stage) = map_card(cx, art, SKY, 476.0, 278.0, 8.0);
        let icon = picture(cx, "ui_icons_search", 178.0, 178.0);
        add(cx, art, icon);
        MenuView::add_child(cx, area, art, Some(0));
        Self { heading: header, count, footer, foot_text, hint, frame, stage, icon }
    }

    fn show(&self, cx: &mut Cx<'_>, page: Page) {
        let list = matches!(page, Page::Rooms { .. });
        let area = find(cx, "Overlay_87");
        let scroll = CustomGameBrowser::scroll(cx);
        wd(cx, self.heading).vis = if list { Vis::HitTestInvisible } else { Vis::Collapsed };
        wd(cx, scroll).vis = if list { Vis::Visible } else { Vis::Collapsed };
        wd(cx, area).vis = if list { Vis::Collapsed } else { Vis::HitTestInvisible };
        wd(cx, area).fill = if list { 0.0 } else { LIST_FILL };
        wd(cx, self.foot_text).text = page.footer().into();
        let (title, hint) = match page {
            Page::Rooms { open, .. } => {
                wd(cx, self.count).text = words::open_count(open);
                return;
            }
            Page::Searching => (cx.view.game_text(texts::SEARCHING).to_string(), ""),
            Page::Empty => (words::EMPTY.to_string(), words::EMPTY_ACTION),
            Page::Failed(hint) => (words::FAILED.to_string(), hint),
        };
        let t = find(cx, "ErrorInfoText");
        wd(cx, t).text = title;
        wd(cx, self.hint).text = hint.into();
        let failed = matches!(page, Page::Failed(_));
        wd(cx, self.frame).brush_color = if failed { [1.0, 0.59, 0.017, 1.0] } else { CREAM };
        wd(cx, self.stage).tex = Some(if failed { CAVE } else { SKY }.into());
        set(cx, self.icon, |x| {
            x.tex = Some(if failed { "ui_icons_warning" } else { "ui_icons_search" }.into());
            x.transform.scale = [if failed { 0.9 } else { 1.0 }; 2];
        });
    }
}

fn map_card(cx: &mut Cx<'_>, art: WidgetId, map: &str, w: f64, h: f64, border: f64) -> (WidgetId, WidgetId) {
    let card = block(cx, "MapFrame", [0.13, 0.47, 0.60, 1.0]);
    set(cx, card, |x| {
        x.h_align = HAlign::Center;
        x.v_align = VAlign::Center;
        x.transform.shear = [-list_look::ROW_SLANT, 0.0];
    });
    let image = picture(cx, map, w - 2.0 * border, h - 2.0 * border);
    set(cx, image, |x| {
        x.pad = Margin { l: border, t: border, r: border, b: border };
        x.color = [0.19, 0.25, 0.39, 1.0];
    });
    add(cx, card, image);
    add(cx, art, card);
    (card, image)
}

#[derive(Debug)]
pub struct CustomGameBrowser {
    base: ModalBase,
    refresh_button: Option<WidgetId>,
    code_button: Option<WidgetId>,
    searching: bool,
    searched_at: f64,
    shown: bool,
    rows: Vec<Row>,
    /// The code of the row with the focus, kept across a refresh.
    focused_code: String,
    /// The number of searches asked; the automatic one of an older generation is dropped.
    asked: u32,
    /// The online line, made at the first show.
    online_line: Option<LineWidget>,
    page: Page,
    widgets: Option<PageWidgets>,
    focus_retry: bool,
}

impl CustomGameBrowser {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(CustomGameBrowser {
            base: ModalBase::default(),
            refresh_button: None,
            code_button: None,
            searching: false,
            searched_at: f64::NEG_INFINITY,
            shown: false,
            rows: Vec::new(),
            focused_code: String::new(),
            asked: 0,
            online_line: None,
            page: Page::Searching,
            widgets: None,
            focus_retry: false,
        })
    }

    /// The lobbies listed now, in row order: (code, joinable).
    pub fn rows(&self) -> Vec<(String, bool)> {
        self.rows.iter().map(|r| (r.code.clone(), r.joinable)).collect()
    }

    fn scroll(cx: &Cx<'_>) -> WidgetId {
        find(cx, "AddPlayerScrollContainer")
    }

    fn button_interactor(cx: &Cx<'_>, w: WidgetId) -> WidgetId {
        cx.view.tree().find_in(w, "UI_Interactor")
    }

    /// A ButtonSecondary like the page's BACK at its top, `right` in from its right edge.
    fn add_top_button(&self, cx: &mut Cx<'_>, name: &str, label: &str, right: f64, click: u32) -> WidgetId {
        let w = MenuView::create(cx, "UI_ButtonSecondary");
        let back = find(cx, "CancelCustomGameButton");
        let mut props = cx.view.tree().props(back).clone();
        if let serde_json::Value::Object(o) = &mut props {
            o.insert("buttonLabel".into(), json!({ "CultureInvariantString": label }));
            if click == H_REFRESH {
                o.insert("icon".into(), json!("ui_icons_spinner"));
            }
            for (k, v) in o.clone() {
                cx.view.tree_mut().set_prop(w, &k, v);
            }
        }
        {
            let x = wd(cx, w);
            x.name = name.to_string();
            x.h_align = HAlign::Right;
            x.v_align = VAlign::Top;
            x.pad = Margin { r: right, ..TOP_BUTTONS_PAD };
        }
        let overlay = find(cx, "Overlay_128");
        MenuView::add_child(cx, overlay, w, None);
        let me = cx.w;
        cx.visit::<ButtonSecondary, _>(w, |b, cx| {
            b.set_label(cx, label);
            b.on_click.add(Handler { owner: me, id: click });
        });
        w
    }

    fn status(&mut self, cx: &mut Cx<'_>, page: Page) {
        self.page = page;
        self.widgets.get_or_insert_with(|| PageWidgets::new(cx)).show(cx, page);
    }

    /// Keep the last answer in place during automatic searches. A manual retry gets immediate feedback.
    fn search(&mut self, cx: &mut Cx<'_>, manual: bool) {
        let now = cx.now();
        if !self.shown || self.searching || now - self.searched_at < SEARCH_REST_S {
            return;
        }
        self.searching = true;
        self.searched_at = now;
        if let Some(r) = self.refresh_button {
            let i = Self::button_interactor(cx, r);
            interactor::set_interactable(cx, i, false);
        }
        if self.rows.is_empty() && (manual || self.asked == 0) {
            self.status(cx, Page::Searching);
            cx.view.hold_pictures(PICTURES, [TREE, TROPHY, SKY]);
        }
        self.asked += 1;
        // A click or auto-refresh runs before this frame's tick. The hub receives Browse after
        // the frame, so its previous answer must not finish the new request in take_answer.
        cx.view.session.online.browse = None;
        cx.online(OnlineCmd::Browse);
    }

    fn allow_refresh(&self, cx: &mut Cx<'_>) {
        if let Some(r) = self.refresh_button {
            let i = Self::button_interactor(cx, r);
            interactor::set_interactable(cx, i, true);
            if self.focus_retry && cx.view.manager.get_current_context(0) == self.base.context {
                let focus = cx.view.manager.get_currently_focused(0);
                let create = Self::button_interactor(cx, find(cx, "Btn_StartMatch"));
                if focus.is_none() || focus == Some(create) {
                    set_focused(cx, i, false);
                }
            }
        }
    }

    fn take_answer(&mut self, cx: &mut Cx<'_>) {
        if !self.shown || !self.searching {
            return;
        }
        let Some(a) = cx.view.session.online.browse.take() else { return };
        self.searching = false;
        self.draw(cx, &a);
        let me = cx.w;
        // A timeout has already outlasted the two-second rate limit.
        let rest = SEARCH_REST_S - (cx.now() - self.searched_at);
        if rest > 0.0 {
            cx.view.delay(rest, Handler { owner: me, id: R_REST });
        } else {
            self.allow_refresh(cx);
        }
        cx.view.delay(AUTO_REFRESH_S, Handler { owner: me, id: R_AUTO + self.asked });
    }

    /// The rows of an answer, made anew; the focus goes back to the row of the same lobby, else stays where it was
    /// (a row that is gone hands it to the first joinable row, else to CREATE LOBBY).
    fn draw(&mut self, cx: &mut Cx<'_>, a: &BrowseAnswer) {
        let focused = cx.view.manager.get_currently_focused(0);
        let had_row_focus = self.rows.iter().any(|r| Some(r.interactor) == focused);
        for r in std::mem::take(&mut self.rows) {
            MenuView::discard(cx, r.entry);
        }
        let mut states: Vec<_> =
            a.games.iter().map(|g| (g, Availability::of(g, &cx.view.session.online.compat))).collect();
        // joinable first, then the more humans, then the name (Unverified: localeCompare as a case-folded compare)
        states.sort_by(|x, y| {
            (y.1 == Availability::Open)
                .cmp(&(x.1 == Availability::Open))
                .then(y.0.listing.humans.cmp(&x.0.listing.humans))
                .then_with(|| {
                    x.0.listing
                        .title
                        .as_ref()
                        .unwrap_or(&x.0.listing.name)
                        .to_lowercase()
                        .cmp(&y.0.listing.title.as_ref().unwrap_or(&y.0.listing.name).to_lowercase())
                })
        });
        let mut pictures: Vec<String> = Vec::new();
        let mut maps: Vec<&str> = Vec::new();
        let accent = palette_entry(cx, ACCENT);
        for (i, (g, availability)) in states.into_iter().enumerate() {
            let (row, portrait) = self.add_row(cx, i, g, availability, accent);
            self.rows.push(row);
            pictures.extend(portrait);
            if let Some(m) = g.listing.maps.first().filter(|m| !m.is_empty()) {
                maps.push(m);
            }
        }
        // (the portraits' and maps' pictures, held while the screen is up)
        pictures.extend(map_pictures(cx.view, &maps).into_iter().flatten());
        let page = Page::answer(&a.why, &self.rows);
        if self.rows.is_empty() {
            let front = if page == Page::Empty { SKY } else { CAVE };
            pictures.extend([TREE, TROPHY, front].map(String::from));
        }
        cx.view.hold_pictures(PICTURES, pictures.iter().map(String::as_str));
        if !matches!(a.why, BrowseNote::Net(BrowseWhy::All)) {
            eprintln!("menu: custom games: {}", crate::menu::online_text::browse_text(&a.why));
        }
        let create = Self::button_interactor(cx, find(cx, "Btn_StartMatch"));
        let refresh = self.refresh_button.map(|b| Self::button_interactor(cx, b));
        let can_refocus = cx.view.manager.get_current_context(0) == self.base.context;
        // Don't interrupt someone typing a room code, or pull focus off their choice on every automatic retry.
        self.focus_retry = can_refocus
            && matches!(page, Page::Failed(_))
            && !matches!(self.page, Page::Failed(_))
            && (had_row_focus || focused.is_none() || focused == Some(create) || focused == refresh);
        let became_empty = page == Page::Empty && self.page != Page::Empty;
        self.status(cx, page);
        let ctx = self.base.context.clone();
        self.update_context(cx, &ctx);
        if !can_refocus {
            return;
        }
        if became_empty && (focused == refresh || focused.is_none()) {
            set_focused(cx, create, false);
        }
        if !had_row_focus {
            return;
        }
        let again = self
            .rows
            .iter()
            .find(|r| r.code == self.focused_code && r.joinable)
            .or_else(|| self.rows.iter().find(|r| r.joinable))
            .map(|r| r.interactor);
        let target = again.unwrap_or(create);
        set_focused(cx, target, false);
    }

    /// One row: the lobby's first map's picture on its card under a shade, a strip, the host's icon, the name over the
    /// mode and maps, the players over the backend's tag. Also the host's icon picture it shows (None: none).
    fn add_row(
        &mut self,
        cx: &mut Cx<'_>,
        index: usize,
        g: &BrowsedGame,
        availability: Availability,
        accent: Rgba,
    ) -> (Row, Option<String>) {
        let joinable = availability == Availability::Open;
        let l = &g.listing;
        let w = MenuView::create(cx, "UI_MatchHistoryEntry");
        let tree = cx.view.tree();
        let interactor = tree.find_in(w, "UI_Interactor");
        let frame = tree.find_in(w, "Overlay_1");
        let hb = tree.find_in(w, "HorizontalBox_0");
        let text_col = tree.find_in(w, "VerticalBox_0");
        let icon_box = tree.find_in(w, "Overlay_0");
        let portrait = tree.find_in(w, "CharacterPortrait");
        let backing = tree.find_in(w, "Image_145");
        let right_col = tree.find_in(w, "VerticalBox_1");
        let mode_text = tree.find_in(w, "GameModeText");
        let name_text = tree.find_in(w, "MapText");
        let right_text = tree.find_in(w, "VictoryDefeatText");
        let tag_text = tree.find_in(w, "Spectate_VictoryTextHeader");
        let focus = tree.find_in(w, "UI_FocusedCommon");

        // the card: the first map's picture cropped to the row (no map: the card's own colour), a shade over it
        let map = l.maps.first().and_then(|m| cx.view.map(m));
        let tex = map.as_ref().map(|m| m.data.texture.clone()).filter(|t| !t.is_empty());
        let (card, shade) = row_card(cx, frame, "LobbyCard", tex);

        row_contrast(cx, card);
        wd(cx, shade).brush_color = if joinable { MAP_SHADE } else { list_look::SHADE };
        if !joinable {
            wd(cx, card).opacity = 0.58;
        }

        // the strip first in the row: the accent, a row that cannot be joined dim
        let strip = sized(cx, "LobbyStrip", STRIP_W, ROW_H);
        let strip_fill = block(cx, "LobbyStripFill", if joinable { accent } else { DIM_STRIP });
        add(cx, strip, strip_fill);
        MenuView::add_child(cx, hb, strip, Some(0));

        // the host's icon as the lobby's player row draws it (its texture); none (or one this catalogue lacks): the
        // box left out
        let tex = profile_icon_by_asset(cx.view, &l.icon)
            .and_then(|i| picture_name(i.icon.as_deref()?))
            .filter(|t| cx.view.bundle.textures.contains_key(t));
        cx.view.tree_mut().insert(hb, icon_box, Some(1));
        set(cx, backing, |x| x.vis = Vis::Collapsed);
        set(cx, icon_box, |x| {
            x.v_align = VAlign::Center;
            x.pad = Margin { l: ROW_PAD, t: 0.0, r: 0.0, b: 0.0 };
            if tex.is_none() {
                x.vis = Vis::Collapsed;
            }
        });
        set(cx, portrait, |x| {
            x.tex = tex.clone();
            x.mid = None;
            x.brush_w = ICON;
            x.brush_h = ICON;
            x.vis = if tex.is_some() { Vis::SelfHitTestInvisible } else { Vis::Hidden };
        });

        // the name over the mode and maps
        cx.view.tree_mut().insert(hb, text_col, Some(2));
        set(cx, text_col, |x| {
            x.fill = 1.0;
            x.clip = true;
            x.v_align = VAlign::Center;
            x.pad = Margin { l: ROW_PAD, t: 0.0, r: ROW_PAD, b: 0.0 };
        });
        set(cx, name_text, |x| {
            x.text = l.title.clone().unwrap_or_else(|| l.name.clone());
            x.font_size = NAME_FONT;
            x.color = if joinable { CREAM } else { MUTED };
        });
        // (a long name shrinks to the column's width)
        let fitted = fit(cx, name_text);
        cx.view.tree_mut().insert(text_col, fitted, Some(0));
        let first = map.as_ref().map(|m| m.data.display_name.clone()).unwrap_or_default();
        let more = i64::from(l.map_count) - i64::from(!first.is_empty());
        let mode = match l.style {
            LobbyStyle::Versus => custom_text::VERSUS.to_string(),
            LobbyStyle::FreeForAll => cx.view.game_text(texts::MODE_FFA).to_string(),
        };
        let map_part = format!("{first}{}", if more > 0 { format!(" +{more}") } else { String::new() });
        let line: Vec<String> = [mode, map_part].into_iter().filter(|p| !p.is_empty()).collect();
        cx.view.tree_mut().insert(text_col, mode_text, None);
        set(cx, mode_text, |x| {
            x.text = line.join(MODE_SEP);
            x.font_size = MODE_FONT;
            x.color = if joinable { CREAM_DIM } else { MUTED };
        });

        let fitted = fit(cx, mode_text);
        cx.view.tree_mut().insert(text_col, fitted, None);

        // Keep the seat count visible even when the room cannot be entered.
        let seats = label(cx, "LobbySeats", TITLE_FACE, NAME_FONT, if joinable { CREAM } else { MUTED });
        wd(cx, seats).text = format!("{}/{}", l.players, l.slots);
        let seats_box = column(cx, hb, seats, SEATS_W);

        let right_box = column(cx, hb, right_col, RIGHT_W);
        wd(cx, right_box).pad.r = END_PAD;
        set(cx, right_col, |x| {
            x.vis = Vis::HitTestInvisible;
            x.pad = Margin::default();
        });
        let status = plain(cx, "HorizontalBox", "LobbyStatus");
        wd(cx, status).h_align = HAlign::Center;
        MenuView::add_child(cx, right_col, status, Some(0));
        if !joinable {
            let lock = picture(cx, "ui_icons_locked", 36.0, 36.0);
            wd(cx, lock).pad.r = 12.0;
            wd(cx, lock).opacity = 0.75;
            add(cx, status, lock);
        }
        cx.view.tree_mut().insert(status, right_text, None);
        set(cx, right_text, |x| {
            x.text = availability.label().into();
            x.typeface = Some(TITLE_FACE.into());
            x.font_size = STATUS_FONT;
            x.color = if joinable { accent } else { [0.66, 0.74, 0.79, 1.0] };
            x.v_align = VAlign::Center;
            x.justify = Justify::Center;
        });
        let arrow = picture(cx, "ui_icons_arrowdouble", 36.0, 36.0);
        wd(cx, arrow).pad.l = 12.0;
        wd(cx, arrow).vis = Vis::Collapsed;
        add(cx, status, arrow);

        let mut tag = g
            .backend
            .map(|b| match b {
                BackendKind::Relay => custom_text::BACKEND_RELAY,
                BackendKind::Epic => custom_text::BACKEND_EPIC,
                BackendKind::Lan => custom_text::BACKEND_LAN,
            })
            .unwrap_or_default()
            .to_string();
        if availability == Availability::Incompatible && !l.app.is_empty() {
            if !tag.is_empty() {
                tag.push_str("  •  ");
            }
            tag.push_str(&l.app);
        }
        set(cx, tag_text, |x| {
            x.text = tag;
            x.upper = true;
            x.typeface = Some(TITLE_FACE.into());
            x.font_size = TAG_FONT;
            x.color = MUTED;
            x.h_align = HAlign::Center;
            x.justify = Justify::Center;
            x.pad = Margin::default();
            x.vis = if x.text.is_empty() { Vis::Collapsed } else { Vis::HitTestInvisible };
        });
        let tag_fit = fit(cx, tag_text);
        wd(cx, tag_text).h_align = HAlign::Center;
        cx.view.tree_mut().insert(right_col, tag_fit, None);
        set(cx, hb, |x| x.pad = Margin::default());
        lean_row(cx, &[card, hb], &[icon_box, text_col, seats_box, right_box]);

        set(cx, focus, |x| x.pad = Margin { l: -FOCUS_OUT, t: -FOCUS_OUT, r: -FOCUS_OUT, b: -FOCUS_OUT });
        let scroll = Self::scroll(cx);
        batch_set_scroll_box(cx, &[interactor], scroll);
        set_id(cx, interactor, &g.code);
        let i = index as u32;
        bind(cx, interactor, |s| &mut s.on_focus, H_ROW_FOCUS + i);
        bind(cx, interactor, |s| &mut s.on_unfocus, H_ROW_UNFOCUS + i);
        bind(cx, interactor, |s| &mut s.on_click, H_ROW_CLICK + i);
        MenuView::add_child(cx, scroll, w, None);
        set(cx, w, |x| x.pad = Margin { l: FOCUS_ROOM, t: FOCUS_OUT, r: FOCUS_ROOM, b: ROW_GAP });
        if !joinable {
            interactor::set_interactable(cx, interactor, false);
            wd(cx, icon_box).opacity = 0.72;
        }
        let row = Row {
            code: g.code.clone(),
            joinable,
            entry: w,
            interactor,
            name_text,
            mode_text,
            right_text,
            arrow,
            tag_text,
            shade,
        };
        (row, tex)
    }

    /// The row drawn quietly as focused or not: its picture's shade lighter while focused (the focus frame marks it),
    /// the words in their own colours either way (the entry's focus turns them orange).
    fn mark(&self, cx: &mut Cx<'_>, i: usize, on: bool) {
        let Some(r) = self.rows.get(i) else { return };
        if !r.joinable {
            return;
        }
        let (name, mode, right, tag, shade) = (r.name_text, r.mode_text, r.right_text, r.tag_text, r.shade);
        let accent = palette_entry(cx, ACCENT);
        set(cx, name, |x| x.color = CREAM);
        set(cx, mode, |x| x.color = CREAM_DIM);
        set(cx, right, |x| {
            x.color = if on { CREAM } else { accent };
            x.text = if on { words::JOIN } else { words::OPEN }.into();
            x.font_size = if on { 34.0 } else { STATUS_FONT };
        });
        wd(cx, r.arrow).vis = if on { Vis::HitTestInvisible } else { Vis::Collapsed };
        set(cx, tag, |x| x.color = MUTED);
        mark_card(cx, shade, on);
        wd(cx, shade).brush_color = if on { [0.01, 0.12, 0.26, 0.14] } else { MAP_SHADE };
    }

    /// A row's lobby joined as a pasted code is (the lobby screen opens on the carry's pending join).
    fn join(&mut self, cx: &mut Cx<'_>, code: &str) {
        self.request_dismiss(cx, "", false);
        lobby::set_pending_join(Some(code.to_string()));
        Manager::show_modal(cx, "WBP_CustomGame", "customGame", "", "");
    }

    /// ENTER ROOM CODE: the lobby code box over the list; a code entered closes the list and joins.
    fn show_join_box(&mut self, cx: &mut Cx<'_>) {
        let title = cx.view.game_text(texts::JOIN_CODE).to_string();
        let Some(b) = Manager::show_modal(cx, "UI_SetUsername", "joinLobby", &title, "join") else { return };
        let me = cx.w;
        cx.visit::<SetUsername, _>(b, |b, _| b.code_entered.add(Handler { owner: me, id: H_BOX_CODE }));
        // (the box closed without a code: the focus back on its button, the list's context with it)
        cx.view.manager.modal_dismissed.add(Handler { owner: me, id: H_BOX_DISMISSED });
    }

    pub fn update_context(&mut self, cx: &mut Cx<'_>, ctx: &str) {
        self.base.context = ctx.to_string();
        let mut list = vec![Self::button_interactor(cx, find(cx, "Btn_StartMatch"))];
        list.extend(self.rows.iter().map(|r| r.interactor));
        for b in [self.refresh_button, self.code_button].into_iter().flatten() {
            list.push(Self::button_interactor(cx, b));
        }
        batch_set_context(cx, &list, ctx);
        // (the page's own sidebar and social panel take the context; the other sidebars wait, as on the lobby page)
        let social = find(cx, "UI_SocialPanel_CustomGame");
        cx.visit::<SocialPanel, _>(social, |p, cx| p.update_context(cx, ctx));
        let nav = find(cx, "WBP_GlobalNav_CustomGame");
        cx.visit::<GlobalNav, _>(nav, |n, cx| n.update_context_global_nav(cx, ctx, true, false));
        for other in live(cx, "WBP_GlobalNav").into_iter().filter(|&o| o != nav) {
            cx.visit::<GlobalNav, _>(other, |n, _| n.refresh_context_paused = true);
        }
    }

    /// The online line (the port's own, as the home screen's), shown while the program has its net service.
    fn online_line_follows(&mut self, cx: &mut Cx<'_>) {
        let Some(l) = &mut self.online_line else { return };
        let online = &cx.view.session.online;
        // (online with nothing wrong shows nothing: the line is there only for a problem or a wait)
        let line = online.can_join.then(|| online.line.clone()).filter(|l| *l != OnlineLine::Online);
        l.show(cx, line.as_ref());
        if let Some(widgets) = &self.widgets {
            let show = line.is_none() && !self.page.footer().is_empty();
            wd(cx, widgets.footer).vis = if show { Vis::HitTestInvisible } else { Vis::Collapsed };
        }
    }

    /// CREATE LOBBY: a new lobby, as the home screen's CUSTOM GAME opened it (its select sound).
    fn create_lobby(&mut self, cx: &mut Cx<'_>) {
        let id = self.base.modal_id.clone();
        Manager::dismiss_modal(cx, &id);
        lobby::set_pending_join(None);
        Manager::show_modal(cx, "WBP_CustomGame", "customGame", "", "");
        cx.post("ui_menu_global_select_customgame");
    }
}

impl Modal for CustomGameBrowser {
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
        let create = find(cx, "Btn_StartMatch");
        cx.visit::<ButtonMain, _>(create, |b, cx| b.set_label(cx, custom_text::CREATE_LOBBY));
        let ci = Self::button_interactor(cx, create);
        interactor::set_interactable(cx, ci, true);
        // (CREATE LOBBY at the row's right, where it stood beside BACK; the row BUTTON_GAP under the list)
        set(cx, create, |x| {
            x.fill = 1.0;
            x.h_align = HAlign::Right;
            x.pad = Margin::default();
        });
        let button_row = find(cx, "HorizontalBox_507");
        set(cx, button_row, |x| x.pad = Margin { t: BUTTON_GAP, ..Margin::default() });
        // Deviation: the list page leaves the lobby page's BACK out (the nav bar's back arrow and the cancel leave); it
        // stays in the tree, hidden and off, as the top buttons' pattern.
        let back = find(cx, "CancelCustomGameButton");
        wd(cx, back).vis = Vis::Collapsed;
        let bi = Self::button_interactor(cx, back);
        interactor::set_interactable(cx, bi, false);
        if self.refresh_button.is_none() {
            let label =
                cx.view.glossary(REFRESH_TABLE).get(REFRESH_ROW).map(|r| r.name.to_uppercase()).unwrap_or_default();
            self.refresh_button = Some(self.add_top_button(cx, "buttonRefresh", &label, TOP_BUTTONS_PAD.r, H_REFRESH));
            self.code_button = Some(self.add_top_button(
                cx,
                "buttonRoomCode",
                custom_text::ENTER_ROOM_CODE,
                TOP_BUTTONS_PAD.r + TOP_W + TOP_GAP,
                H_CODE,
            ));
            list_look::header_colors(cx, list_look::NAVY_BANNER);
        }
        if self.online_line.is_none() {
            let overlay = find(cx, "Overlay_128");
            self.online_line = Some(LineWidget::make(cx, overlay, None, LINE_PLACE));
        }
        let guid = cx.view.manager.new_guid();
        self.update_context(cx, &guid);
        interactor::set_focused(cx, ci, false);
        self.search(cx, false);
        self.online_line_follows(cx);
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

    /// An open social panel would take the cancel, as on the lobby page (not ported).
    fn request_dismiss(&mut self, cx: &mut Cx<'_>, _reason: &str, _from_cancel: bool) {
        let id = self.base.modal_id.clone();
        Manager::dismiss_modal(cx, &id);
    }

    fn get_modal_context(&self) -> String {
        self.base.get_modal_context()
    }
}

impl Controller for CustomGameBrowser {
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        // (taken out before the page is built: their controllers never construct)
        for n in LEFT_OUT {
            if let Some(w) = cx.view.tree().find_opt(cx.w, n) {
                cx.view.tree_mut().remove(w);
            }
        }
        let title = cx.view.game_text(texts::TITLE).to_string();
        list_look::header(cx, &title);
        list_look::header_taller(cx, HEADER_MORE);
        let page = find(cx, "VerticalBox_101");
        wd(cx, page).offsets.t = 268.0;
        let me = cx.w;
        let create = find(cx, "Btn_StartMatch");
        cx.visit::<ButtonMain, _>(create, |b, _| b.on_click.add(Handler { owner: me, id: H_CREATE }));
        // the list FOCUS_ROOM wider on each side and its rows as far in, so the scroll box's clip leaves the focus
        // frame
        let s = Self::scroll(cx);
        let p = cx.view.tree().widget(s).pad;
        wd(cx, s).pad = Margin { l: p.l - FOCUS_ROOM, r: p.r - FOCUS_ROOM, ..p };
    }

    fn construct(&mut self, cx: &mut Cx<'_>) {
        // (WBP_CustomGame's slot ZOrders, as on the lobby page)
        slot_z_order(cx, &["WBP_GlobalNav_CustomGame", "UI_SocialPanel_CustomGame"], 1);
        let b = find(cx, "SizeBox_242");
        fill_page(cx, b);
    }

    fn tick(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        let b = find(cx, "SizeBox_242");
        fill_page(cx, b);
        self.take_answer(cx);
        self.online_line_follows(cx);
    }

    fn destruct(&mut self, cx: &mut Cx<'_>) {
        self.shown = false;
        let me = cx.w;
        cx.view.manager.on_scroll.remove(Handler { owner: me, id: H_SCROLL });
        cx.view.release_pictures(PICTURES);
    }

    fn resume(&mut self, cx: &mut Cx<'_>, id: u32) {
        if id == R_REST && !self.searching {
            self.allow_refresh(cx);
        } else if id >= R_AUTO && id - R_AUTO == self.asked {
            self.search(cx, false);
        }
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        match id {
            H_CREATE => self.create_lobby(cx),
            H_REFRESH => self.search(cx, true),
            H_CODE => self.show_join_box(cx),
            H_BOX_CODE => {
                if let Some(code) = arg.downcast_ref::<String>() {
                    self.join(cx, code);
                }
            }
            H_BOX_DISMISSED => {
                if arg.downcast_ref::<String>().is_some_and(|i| i == "joinLobby") {
                    let me = cx.w;
                    cx.view.manager.modal_dismissed.remove(Handler { owner: me, id: H_BOX_DISMISSED });
                    if self.shown
                        && let Some(c) = self.code_button
                    {
                        let i = Self::button_interactor(cx, c);
                        set_focused(cx, i, false);
                    }
                }
            }
            id if (H_ROW_FOCUS..H_ROW_FOCUS + 0x1_0000).contains(&id) => {
                let i = (id - H_ROW_FOCUS) as usize;
                if let Some(r) = self.rows.get(i) {
                    self.focused_code = r.code.clone();
                }
                self.mark(cx, i, true);
            }
            // (after the row's own unfocus)
            id if (H_ROW_UNFOCUS..H_ROW_UNFOCUS + 0x1_0000).contains(&id) => {
                self.mark(cx, (id - H_ROW_UNFOCUS) as usize, false);
            }
            id if (H_ROW_CLICK..H_ROW_CLICK + 0x1_0000).contains(&id) => {
                if let Some(code) =
                    self.rows.get((id - H_ROW_CLICK) as usize).filter(|r| r.joinable).map(|r| r.code.clone())
                {
                    self.join(cx, &code);
                }
            }
            // the manager's OnUIScroll(Player, Direction, Amount)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_successful_search_can_report_no_public_lobbies() {
        assert_eq!(Page::answer(&BrowseNote::Net(BrowseWhy::All), &[]), Page::Empty);
        assert!(matches!(Page::answer(&BrowseNote::NoApp, &[]), Page::Failed(_)));
        assert_eq!(Page::answer(&BrowseNote::NoAnswer, &[]), Page::Failed(words::TIMEOUT));
        assert!(matches!(Page::answer(&BrowseNote::Net(BrowseWhy::Failed { backends: vec![] }), &[]), Page::Failed(_)));
    }
}
