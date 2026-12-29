//! Horizontal browsing of the stage cards. The first card in view is independent of the
//! stage being previewed. Only navigation with the keys or D-pad follows the highlight.

use super::motion::{OUT, Tween};
use super::tree::{CYAN, EM, NIGHT, RANDOM_TOP, StripControls, WHITE, col};
use super::window::SLOTS;
use crate::menu::controller::Cx;
use crate::menu::widgets::controls::interactor::set_interactable;
use crate::slate::{Margin, Vis};

const GAP: f64 = 0.68 * EM;
const SIDE: f64 = 2.8 * EM;
const BOTTOM: f64 = 4.1 * EM;
const ARROW: f64 = 2.0 * EM;
const MIN_CARD: f64 = 6.1 * EM;
const MAX_CARD: f64 = 6.8 * EM;
pub(super) const BORDER: f64 = 0.16 * EM;

/// Sizes in Slate units, scroll positions in cards.
pub(super) struct Layout {
    pub width: f64,
    pub height: f64,
    pub pitch: f64,
    pub span: f64,
    pub first: f64,
}

#[derive(Clone, Debug)]
pub(super) struct Strip {
    visible: usize,
    target: f64,
    scroll: Tween,
    /// Distance from the left of the thumb to the point grabbed.
    grab: Option<f64>,
}

impl Strip {
    pub fn new() -> Self {
        Self { visible: 0, target: 0.0, scroll: Tween::new(0.0, 0.32, OUT), grab: None }
    }

    pub fn pan(&mut self, cards: f64) {
        self.target += cards;
    }

    pub fn page(&mut self, direction: f64) {
        // Leave one familiar card at the other end of the new page.
        self.pan(direction * self.visible.saturating_sub(1).max(1) as f64);
    }

    pub fn reveal(&mut self, focus: usize) {
        let first = (focus + 1).saturating_sub(self.visible.max(1));
        self.target = self.target.round().clamp(first as f64, focus as f64);
    }

    pub fn dragging(&self) -> bool {
        self.grab.is_some()
    }

    pub fn grab(&mut self, cx: &Cx<'_>, ui: &StripControls) {
        let Some([x, _]) = cx.view.pointer() else { return };
        let offset = x / cx.view.dpi - cx.view.local_to_viewport(ui.thumb, 0.0, 0.0)[0];
        let width = cx.view.tree().arranged(ui.thumb)[2];
        // Pressing elsewhere on the track centres the thumb on the pointer.
        self.grab = Some(if (0.0..=width).contains(&offset) { offset } else { width * 0.5 });
    }

    pub fn place(&mut self, cx: &mut Cx<'_>, ui: &StripControls, count: usize, focus: usize, now: f64) -> Layout {
        let [w, h] = cx.view.viewport_size();
        let room = w - 2.0 * SIDE + GAP;
        // Leave room in the widget pool for the focus, its neighbours and cards sliding in.
        let capacity = if count > SLOTS { SLOTS - 7 } else { SLOTS };
        let fits = |space: f64| ((space / (MIN_CARD + GAP)) as usize).clamp(1, capacity);
        let overflow = count > fits(room);
        let space = if overflow { room - 2.0 * (ARROW + GAP) } else { room };
        let visible = if overflow { fits(space) } else { count };
        let width = (space / visible as f64 - GAP).clamp(MIN_CARD, MAX_CARD);
        let height = width * (3.75 * EM) / MAX_CARD;
        let pitch = width + GAP;
        let span = visible as f64 * pitch - GAP;
        let left = (w - span) / 2.0;
        let y = h - BOTTOM - height;
        let end = (count - visible) as f64;
        let resized = self.visible != visible;
        if resized {
            self.visible = visible;
            self.target = focus.saturating_sub(visible / 2) as f64;
            self.grab = None;
        }

        let thumb = (span * visible as f64 / count as f64).max(2.0 * EM);
        let travel = span - thumb;
        if let Some(grab) = self.grab {
            if let Some([x, _]) = cx.view.pointer()
                && travel > 0.0
            {
                self.target = (x / cx.view.dpi - left - grab) / travel * end;
            }
            if !cx.view.left_down() {
                self.grab = None;
                self.target = self.target.round();
            }
        }
        self.target = self.target.clamp(0.0, end);
        let want = self.target.round();
        // Follow a drag directly. Jump on long wraps so the picture worker can skip intervening pages.
        if self.dragging() {
            self.scroll.set(self.target);
        } else if resized || (self.scroll.at(now) - want).abs() > 2.0 * visible as f64 {
            self.scroll.set(want);
        } else {
            self.scroll.go(want, now);
        }
        let first = self.scroll.at(now);

        let viewport = cx.view.tree_mut().widget_mut(ui.viewport);
        viewport.offsets = Margin { l: left - BORDER, t: y - BORDER, r: span + 2.0 * BORDER, b: height + 2.0 * BORDER };
        for (i, arrow) in ui.arrows.iter().enumerate() {
            let enabled = if i == 0 { want > 0.0 } else { want < end };
            let x = if i == 0 { left - GAP - ARROW } else { left + span + GAP };
            set_interactable(cx, arrow.interactor, enabled);
            let hot = enabled && cx.view.manager.interactor(arrow.interactor).is_some_and(|s| s.hovered);
            let t = cx.view.tree_mut();
            let spot = t.widget_mut(arrow.root);
            spot.vis = if overflow { Vis::SelfHitTestInvisible } else { Vis::Collapsed };
            spot.offsets = Margin { l: x, t: y, r: ARROW, b: height };
            spot.opacity = if enabled { 1.0 } else { 0.32 };
            t.widget_mut(arrow.background).color = col(if hot { CYAN } else { RANDOM_TOP });
            t.widget_mut(arrow.icon).color = col(if hot { NIGHT } else { WHITE });
        }
        let hot = self.dragging() || cx.view.manager.interactor(ui.track).is_some_and(|s| s.hovered);
        let t = cx.view.tree_mut();
        let bar = t.widget_mut(ui.bar);
        bar.vis = if overflow { Vis::SelfHitTestInvisible } else { Vis::Collapsed };
        bar.offsets = Margin { l: left, t: y + height + 0.20 * EM, r: span, b: EM };
        if overflow {
            let handle = t.widget_mut(ui.thumb);
            handle.brush_w = thumb;
            handle.brush_h = if hot { 0.38 * EM } else { 0.24 * EM };
            handle.color = col(if hot { WHITE } else { CYAN });
            handle.transform.translation[0] = first / end * travel;
        }
        Layout { width, height, pitch, span, first }
    }
}
