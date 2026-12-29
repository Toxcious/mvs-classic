//! The host's lobby switches, sized for one line beside each mod's status.

use super::super::controls::bind;
use super::super::controls::buttons::{CHECK_BOX, QUAD_FILL};
use super::{CREAM, Cx, MenuView, Vis, WidgetId, interactor, list_look, wd};
use crate::menu::custom_text;
use crate::menu::screens::stage_select::tree::col;
use crate::slate::{HAlign, Margin, VAlign};

/// Three interactor events per displayed row.
pub(super) const FIRST: u32 = 16;
pub(super) const CLICK: u32 = 0;
pub(super) const FOCUS: u32 = 1;
pub(super) const BLUR: u32 = 2;
pub(super) const EVENTS: u32 = 3;

#[derive(Debug)]
pub(super) struct Toggle {
    pub(super) hit: WidgetId,
    edge: WidgetId,
    fill: WidgetId,
    label: WidgetId,
}

impl Toggle {
    /// The lobby button's square teal border, flat backing and condensed label.
    /// The interactor covers the whole cell so the pointer can also click beside the word.
    pub(super) fn add(cx: &mut Cx<'_>, row: WidgetId, index: usize) -> Self {
        let button = list_look::sized(cx, "ModToggle", 152.0, 76.0);
        wd(cx, button).vis = Vis::SelfHitTestInvisible;
        wd(cx, button).v_align = VAlign::Center;
        let stack = list_look::plain(cx, "Overlay", "ToggleLayers");
        wd(cx, stack).vis = Vis::SelfHitTestInvisible;
        let edge = list_look::block(cx, "ToggleBorder", CHECK_BOX);
        let fill = list_look::block(cx, "ToggleBacking", col(0x212d46));
        wd(cx, edge).pad = Margin { l: 18.0, r: 18.0, t: 13.0, b: 13.0 };
        wd(cx, fill).pad = Margin { l: 21.0, r: 21.0, t: 16.0, b: 16.0 };
        let label = list_look::label(cx, "ToggleLabel", list_look::TITLE_FACE, 23.0, CREAM);
        let w = wd(cx, label);
        (w.h_align, w.v_align) = (HAlign::Center, VAlign::Center);
        w.letter_spacing = -30.0;
        for child in [edge, fill, label] {
            cx.view.tree_mut().add(stack, child);
        }
        let hit = MenuView::create(cx, "UI_Interactor");
        let w = wd(cx, hit);
        (w.h_align, w.v_align) = (HAlign::Fill, VAlign::Fill);
        cx.view.tree_mut().add(stack, hit);
        cx.view.tree_mut().add(button, stack);
        MenuView::add_child(cx, row, button, None);
        let base = FIRST + u32::try_from(index).expect("a lobby row") * EVENTS;
        bind(cx, hit, |s| &mut s.on_click, base + CLICK);
        bind(cx, hit, |s| &mut s.on_focus, base + FOCUS);
        bind(cx, hit, |s| &mut s.on_unfocus, base + BLUR);
        Self { hit, edge, fill, label }
    }

    pub(super) fn focus(&self, cx: &mut Cx<'_>, on: bool) {
        wd(cx, self.edge).brush_color = if on { CREAM } else { CHECK_BOX };
        wd(cx, self.fill).brush_color = if on { QUAD_FILL } else { col(0x212d46) };
    }

    pub(super) fn set(&self, cx: &mut Cx<'_>, enabled: bool, at_limit: bool) {
        let locked = enabled && at_limit;
        let strength = if locked {
            0.4
        } else if enabled {
            1.0
        } else {
            0.75
        };
        wd(cx, self.edge).opacity = strength;
        let label = wd(cx, self.label);
        label.text = if enabled { custom_text::MOD_ON } else { custom_text::MOD_OFF }.into();
        label.opacity = strength;
        interactor::set_interactable(cx, self.hit, !locked);
    }
}

/// A pad moves in list order even between groups. The scroll box follows focus.
pub(super) fn link(cx: &mut Cx<'_>, ctx: &str, scroll: WidgetId, hits: &[WidgetId]) {
    interactor::batch_set_context(cx, hits, ctx);
    interactor::batch_set_scroll_box(cx, hits, scroll);
    let button = |n| cx.view.tree().find_in(super::find(cx, n), "UI_Interactor");
    let (close, done) = (button("buttonClose"), button("buttonDone"));
    let mut prev = close;
    for &next in hits.iter().chain([&done]) {
        if let Some(s) = cx.view.manager.interactor_mut(prev) {
            s.manual_down = Some(next);
        }
        if let Some(s) = cx.view.manager.interactor_mut(next) {
            s.manual_up = Some(prev);
        }
        prev = next;
    }
}
