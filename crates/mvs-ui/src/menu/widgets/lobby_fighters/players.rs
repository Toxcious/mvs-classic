//! The lobby's seated players and the symbols for their copy of each mod.

use mvs_protocol::fighters::LobbyMod;

use crate::bundle::Rgba;
use crate::menu::controller::Cx;
use crate::menu::custom_text as text;
use crate::menu::list_look::{CREAM, CREAM_DIM, TITLE_FACE, add, fit, label, plain, sized};
use crate::menu::screens::stage_select::tree::{col, picture};
use crate::menu::widgets::controls::wd;
use crate::slate::{HAlign, VAlign, WidgetId};

pub(super) const WIDTH: f64 = 880.0;
const PER_LINE: usize = 4;
const MARK: f64 = 30.0;
const CHECK: &str = "ui_icons_checkmark";
const CROSS: &str = "ui_icons_x";
const SWAP: &str = "ui_icons_swap";
pub(super) const MARK_TEXTURES: [&str; 3] = [CHECK, CROSS, SWAP];

#[derive(Clone, Copy, PartialEq, Eq)]
enum CopyState {
    Has,
    Missing,
    Other,
    Unknown,
}

impl CopyState {
    fn ink(self) -> Rgba {
        match self {
            Self::Has => col(0x84e6f4),
            Self::Missing => col(0xff7c84),
            Self::Other => [1.0, 0.59, 0.0, 1.0],
            Self::Unknown => CREAM_DIM,
        }
    }

    fn mark(self, cx: &mut Cx<'_>) -> WidgetId {
        let room = sized(cx, "ModMark", MARK, MARK);
        wd(cx, room).v_align = VAlign::Center;
        wd(cx, room).pad.r = 5.0;
        let asset = match self {
            Self::Has => Some(CHECK),
            Self::Missing => Some(CROSS),
            Self::Other => Some(SWAP),
            Self::Unknown => None,
        };
        let name = if self == Self::Has { "ModIcon" } else { "ModMismatch" };
        let icon = if let Some(texture) = asset {
            picture(cx, name, Some(texture), [28.0; 2], self.ink())
        } else {
            let question = label(cx, name, TITLE_FACE, 27.0, self.ink());
            wd(cx, question).text = text::MOD_UNKNOWN.into();
            question
        };
        wd(cx, icon).h_align = HAlign::Center;
        wd(cx, icon).v_align = VAlign::Center;
        add(cx, room, icon);
        room
    }
}

/// The second line of players needs its own space beside the same switch.
pub(super) fn height(count: usize) -> f64 {
    if count > PER_LINE { 108.0 } else { 76.0 }
}

/// Keep each name and mark together. A long name shrinks within its own column only.
pub(super) fn cells(cx: &mut Cx<'_>, row: &LobbyMod, players: &[(String, String)]) -> WidgetId {
    let room = sized(cx, "ModPlayers", WIDTH, height(players.len()));
    let grid = plain(cx, "GridPanel", "ModPlayerGrid");
    add(cx, room, grid);
    let rows = if players.len() > PER_LINE { 2 } else { 1 };
    let columns = players.len().div_ceil(rows).max(1);
    wd(cx, grid).col_fill = vec![1.0; columns];
    wd(cx, grid).row_fill = vec![1.0; rows];
    for (i, (id, name)) in players.iter().enumerate() {
        let state = if row.lacks.contains(id) {
            CopyState::Missing
        } else if row.differs.contains(id) {
            CopyState::Other
        } else if row.unconfirmed.contains(id) {
            CopyState::Unknown
        } else {
            CopyState::Has
        };
        let cell = plain(cx, "HorizontalBox", "ModSeat");
        let w = wd(cx, cell);
        w.row = i32::try_from(i / columns).expect("a player row");
        w.col = i32::try_from(i % columns).expect("a player column");
        w.h_align = HAlign::Center;
        w.v_align = VAlign::Center;
        w.pad.l = 5.0;
        w.pad.r = 5.0;
        let mark = state.mark(cx);
        let color = if state == CopyState::Has { CREAM } else { state.ink() };
        let player = label(cx, "ModPlayer", TITLE_FACE, 27.0, color);
        wd(cx, player).text.clone_from(name);
        let fitted = fit(cx, player);
        wd(cx, fitted).fill = 1.0;
        add(cx, cell, mark);
        add(cx, cell, fitted);
        add(cx, grid, cell);
    }
    room
}

pub(super) fn legend(cx: &mut Cx<'_>) -> WidgetId {
    // Request the symbols once for the page, including marks below the scroll area.
    for texture in MARK_TEXTURES {
        cx.view.load_texture(texture);
    }
    let room = sized(cx, "ModLegend", 960.0, 72.0);
    let line = plain(cx, "HorizontalBox", "ModLegendItems");
    wd(cx, line).h_align = HAlign::Center;
    wd(cx, line).v_align = VAlign::Center;
    for (state, words) in
        [(CopyState::Has, text::MOD_HAS), (CopyState::Missing, text::MOD_MISSING), (CopyState::Other, text::MOD_OTHER)]
    {
        let mark = state.mark(cx);
        let caption = label(cx, "ModLegendLabel", TITLE_FACE, 24.0, CREAM);
        wd(cx, caption).text = words.into();
        wd(cx, caption).v_align = VAlign::Center;
        if state != CopyState::Other {
            wd(cx, caption).pad.r = 38.0;
        }
        add(cx, line, mark);
        add(cx, line, caption);
    }
    add(cx, room, line);
    room
}
