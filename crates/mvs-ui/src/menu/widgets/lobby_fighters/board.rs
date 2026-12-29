//! The custom lobby's Mods page. Keep the title and key outside the scroll box.
//! The switch is always the host's choice, the section says whether the room can use it.

use super::{Cx, Group, LobbyMod, Vis, WidgetId, find, players, text, wd};
use crate::menu::list_look::{CREAM, TITLE_FACE, add, block, fit, label, plain, sized};
use crate::menu::screens::stage_select::tree::{alpha, col};
use crate::slate::{HAlign, Margin, VAlign};

const WIDTH: f64 = 1632.0;
const SIDE: f64 = 40.0;
const BAR: f64 = 24.0;
const ALLOW: f64 = 152.0;
const KIND: f64 = 172.0;
const INK: u32 = 0x85d7d9;
const BASE: u32 = 0x171a2f;

#[derive(Debug)]
pub(super) struct Board {
    pub(super) scroll: WidgetId,
    pub(super) list: WidgetId,
    room: WidgetId,
    count: WidgetId,
}

/// Unlike the decorative layers, all the switch and button ancestors pass clicks to their children.
fn container(cx: &mut Cx<'_>, parent: WidgetId, kind: &str, name: &str) -> WidgetId {
    let child = plain(cx, kind, name);
    wd(cx, child).vis = Vis::SelfHitTestInvisible;
    add(cx, parent, child);
    child
}

fn slot(cx: &mut Cx<'_>, parent: WidgetId, name: &str, width: f64, height: f64) -> WidgetId {
    let child = sized(cx, name, width, height);
    wd(cx, child).vis = Vis::SelfHitTestInvisible;
    add(cx, parent, child);
    child
}

fn control(cx: &mut Cx<'_>, parent: WidgetId, name: &str, width: f64, height: f64) {
    let room = slot(cx, parent, "Control", width, height);
    wd(cx, room).v_align = VAlign::Center;
    let child = find(cx, name);
    let button = wd(cx, child);
    button.pad = Margin::default();
    button.fill = 0.0;
    (button.h_align, button.v_align) = (HAlign::Fill, VAlign::Fill);
    // Keep the original bindings and the page's navigation context.
    cx.view.tree_mut().add(room, child);
}

impl Board {
    pub(super) fn make(cx: &mut Cx<'_>) -> Self {
        let overlay = find(cx, "Overlay_0");
        for old in cx.view.tree().widget(overlay).children.clone() {
            if !matches!(wd(cx, old).name.as_str(), "UI_CapturePlayersFocus" | "contextInteractor") {
                wd(cx, old).vis = Vis::Collapsed;
            }
        }
        let blur = plain(cx, "BackgroundBlur", "LobbyBlur");
        wd(cx, blur).blur = 8.0;
        add(cx, overlay, blur);
        let shade = block(cx, "LobbyShade", alpha(col(0x040922), 0.62));
        add(cx, overlay, shade);
        let room = slot(cx, overlay, "LobbyMods", WIDTH, 1280.0);
        wd(cx, room).h_align = HAlign::Center;
        wd(cx, room).v_align = VAlign::Center;
        let panel = container(cx, room, "Overlay", "ModsPanel");
        let backdrop = block(cx, "ModsBack", col(BASE));
        add(cx, panel, backdrop);

        let page = container(cx, panel, "VerticalBox", "ModsPage");
        let count = banner(cx, page);
        let scroll = container(cx, page, "ScrollBox", "FightersScroll");
        let w = wd(cx, scroll);
        // Names and marks are decorative. Let the box itself receive the wheel over them.
        w.vis = Vis::Visible;
        w.fill = 1.0;
        w.pad = Margin { l: SIDE, t: 0.0, r: SIDE - BAR, b: 12.0 };
        let list = container(cx, scroll, "VerticalBox", "FightersList");
        wd(cx, list).pad.r = BAR;

        let edge = block(cx, "KeyEdge", col(0x334456));
        let rule = slot(cx, page, "KeyLine", f64::NAN, 2.0);
        wd(cx, rule).pad.l = SIDE;
        wd(cx, rule).pad.r = SIDE;
        add(cx, rule, edge);
        let footer = slot(cx, page, "KeyArea", f64::NAN, 108.0);
        let foot = container(cx, footer, "HorizontalBox", "ModsFooter");
        wd(cx, foot).pad.l = SIDE;
        wd(cx, foot).pad.r = SIDE;
        let key = players::legend(cx);
        wd(cx, key).fill = 1.0;
        wd(cx, key).v_align = VAlign::Center;
        add(cx, foot, key);
        control(cx, foot, "buttonDone", 344.0, 76.0);
        Self { scroll, list, room, count }
    }

    /// Keep a switch in the same window as mods move around. Reserve space for up to
    /// three headings, but let small libraries leave more of the lobby in view.
    pub(super) fn resize(&self, cx: &mut Cx<'_>, rows: usize, seats: usize, notice: bool) {
        let n = u32::try_from(rows.min(11)).expect("eleven visible rows");
        let extra = if notice { 48.0 } else { 0.0 };
        let list = f64::from(n) * players::height(seats) + f64::from(n.min(3) * 66);
        wd(cx, self.room).h_override = (250.0 + list + extra).clamp(464.0, 1280.0);
        wd(cx, self.count).text = text::mod_player_count(seats);
    }
}

fn banner(cx: &mut Cx<'_>, parent: WidgetId) -> WidgetId {
    let room = slot(cx, parent, "ModsTitle", WIDTH, 116.0);
    let stack = container(cx, room, "Overlay", "TitleArt");
    let base = block(cx, "TitleBack", col(0x262b64));
    add(cx, stack, base);
    let line = container(cx, stack, "HorizontalBox", "TitleLine");
    wd(cx, line).pad.l = SIDE;
    wd(cx, line).pad.r = SIDE;
    let title = label(cx, "ModsTitleText", TITLE_FACE, 58.0, CREAM);
    wd(cx, title).text = text::LOBBY_MODS_TITLE.into();
    wd(cx, title).v_align = VAlign::Center;
    wd(cx, title).fill = 1.0;
    add(cx, line, title);
    let count = label(cx, "ModCount", TITLE_FACE, 29.0, col(INK));
    wd(cx, count).v_align = VAlign::Center;
    wd(cx, count).pad.r = 48.0;
    add(cx, line, count);
    control(cx, line, "buttonClose", 64.0, 64.0);
    count
}

pub(super) fn heading(cx: &mut Cx<'_>, list: WidgetId, group: Group, count: usize) {
    let (words, color) = match group {
        Group::Pool => (text::MOD_POOL, 0x0096ed),
        Group::Blocked => (text::MOD_BLOCKED, 0xd63049),
        Group::Off => (text::MOD_ROOM_OFF, 0x465573),
    };
    let area = sized(cx, "GroupArea", f64::NAN, 54.0);
    wd(cx, area).pad.t = 12.0;
    let layer = plain(cx, "Overlay", "GroupBand");
    add(cx, area, layer);
    // End the label where the player names start.
    let rule = sized(cx, "GroupLine", f64::NAN, 4.0);
    wd(cx, rule).v_align = VAlign::Bottom;
    let edge = block(cx, "Line", col(color));
    add(cx, rule, edge);
    add(cx, layer, rule);
    let span = WIDTH - 2.0 * SIDE - players::WIDTH - ALLOW;
    let tag = sized(cx, "GroupTag", span, 54.0);
    wd(cx, tag).h_align = HAlign::Left;
    let fill = block(cx, "GroupColor", col(color));
    add(cx, tag, fill);
    add(cx, layer, tag);
    let name = label(cx, "ModGroup", TITLE_FACE, 29.0, CREAM);
    wd(cx, name).text = format!("{words}   {count}");
    wd(cx, name).pad.l = 24.0;
    wd(cx, name).v_align = VAlign::Center;
    add(cx, layer, name);
    add(cx, list, area);
}

/// Keep each strip continuous from the mod's name to its switch.
pub(super) fn row(
    cx: &mut Cx<'_>,
    list: WidgetId,
    row: &LobbyMod,
    view: &super::ModsView,
    group: Group,
    index: usize,
) -> WidgetId {
    let colors = match group {
        Group::Pool => [0x13305a, 0x1c406e],
        Group::Blocked => [0x322341, 0x463052],
        Group::Off => [0x242a41, 0x313950],
    };
    let height = players::height(view.players.len());
    let area = slot(cx, list, "ModCard", f64::NAN, height);
    let layer = container(cx, area, "Overlay", "ModLayers");
    let back = block(cx, "ModFill", col(colors[index % 2]));
    add(cx, layer, back);
    let line = container(cx, layer, "HorizontalBox", "ModRow");
    let name = label(cx, "ModName", TITLE_FACE, 32.0, if group == Group::Off { col(0xb7bed2) } else { CREAM });
    wd(cx, name).text.clone_from(if row.name.is_empty() { &row.id } else { &row.name });
    let fitted = fit(cx, name);
    let w = wd(cx, fitted);
    w.fill = 1.0;
    w.pad.l = 24.0;
    w.pad.r = 8.0;
    w.v_align = VAlign::Center;
    add(cx, line, fitted);
    let cell = sized(cx, "ModTypeCell", KIND, height);
    let kind = label(cx, "ModType", TITLE_FACE, 23.0, col(0xbfcde1));
    wd(cx, kind).text = text::mod_type(row.kind).into();
    wd(cx, kind).h_align = HAlign::Center;
    wd(cx, kind).v_align = VAlign::Center;
    add(cx, cell, kind);
    add(cx, line, cell);
    let cells = players::cells(cx, row, &view.players);
    add(cx, line, cells);
    if !view.editable {
        let gap = sized(cx, "GuestSpace", ALLOW, height);
        add(cx, line, gap);
    }
    line
}
