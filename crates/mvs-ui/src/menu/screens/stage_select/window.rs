//! Reuse the strip's widgets as the player scrolls. A physical slot keeps its
//! logical card while visible so a click or focus event cannot drift by one.

use super::places::Board;
use super::tree::Ui;
use crate::menu::controller::Cx;
use crate::slate::{Vis, WidgetId};

/// Random, the focused card and its neighbours, plus room for an ultrawide strip.
pub(super) const SLOTS: usize = 40;
pub(super) const PICTURES: &str = "stageCards";

#[derive(Clone, Debug)]
pub(super) struct Window {
    cards: [Option<usize>; SLOTS],
    last: Option<(usize, usize, usize)>,
    pub(super) priority: Vec<String>,
}

impl Default for Window {
    fn default() -> Self {
        Self { cards: [None; SLOTS], last: None, priority: Vec::new() }
    }
}

impl Window {
    pub fn invalidate(&mut self) {
        self.last = None;
    }

    pub fn card(&self, slot: usize) -> Option<usize> {
        self.cards.get(slot).copied().flatten()
    }

    pub fn interactor(&self, ui: &Ui, card: usize) -> Option<WidgetId> {
        let slot = self.cards.iter().position(|k| *k == Some(card))?;
        Some(ui.cards.get(slot)?.interactor)
    }

    fn update(&mut self, count: usize, first: usize, focus: usize) -> bool {
        let key = (count, first, focus);
        if self.last == Some(key) {
            return false;
        }
        self.last = Some(key);
        if count <= SLOTS {
            self.cards = std::array::from_fn(|i| (i < count).then_some(i));
            return true;
        }
        // Keep the focus reachable from the pad even if a mouse wheel moved the strip away.
        let first = first.clamp(1, count - (SLOTS - 4));
        let visible = first..first + SLOTS - 4;
        let neighbours = [0, (focus + count - 1) % count, focus, (focus + 1) % count];
        for slot in &mut self.cards {
            if slot.is_some_and(|i| !visible.contains(&i) && !neighbours.contains(&i)) {
                *slot = None;
            }
        }
        self.cards[0] = Some(0);
        for k in visible.chain(neighbours) {
            if !self.cards.contains(&Some(k))
                && let Some(slot) = self.cards.iter_mut().find(|s| s.is_none())
            {
                *slot = Some(k);
            }
        }
        true
    }

    pub fn bind(&mut self, cx: &mut Cx<'_>, ui: &mut Ui, board: &Board, first: usize) {
        let count = board.cards();
        if !self.update(count, first, board.focus) {
            return;
        }
        // The picture worker can start with the focused map and the strip nearest the viewport.
        self.priority.clear();
        let mut order: Vec<_> = self.cards.iter().flatten().copied().filter(|&k| k > 0).collect();
        order.sort_unstable_by_key(|&k| (k != board.focus, k.abs_diff(first + 7), k));
        self.priority.extend(order.into_iter().filter_map(|k| {
            let m = &board.places[k - 1].variant().map;
            m.data.custom.then(|| m.name.clone())
        }));
        let mut held = Vec::new();
        for slot in 0..ui.cards.len() {
            let id = ui.cards[slot].interactor;
            let Some(k) = self.card(slot) else {
                let part = &ui.cards[slot];
                cx.view.tree_mut().widget_mut(part.outline).vis = Vis::Collapsed;
                cx.view.tree_mut().widget_mut(part.clip).vis = Vis::Collapsed;
                continue;
            };
            let left = self.interactor(ui, (k + count - 1) % count);
            let right = self.interactor(ui, (k + 1) % count);
            if let Some(s) = cx.view.manager.interactor_mut(id) {
                s.manual_left = left;
                s.manual_right = right;
                s.manual_up = Some(id);
                s.manual_down = Some(id);
            }
            let part = &mut ui.cards[slot];
            cx.view.tree_mut().widget_mut(part.clip).vis = Vis::SelfHitTestInvisible;
            if k != 0 {
                let place = &board.places[k - 1];
                let tex = &place.variant().map.data.texture;
                part.tex_size = cx.view.bundle.textures.get(tex).map_or([0.0; 2], |t| [f64::from(t.w), f64::from(t.h)]);
                cx.view.tree_mut().widget_mut(part.picture).tex = Some(tex.clone());
                held.extend(place.variants.iter().map(|v| v.map.data.texture.as_str()));
            }
        }
        // A soft request survives for the entire view. Hold only the current
        // strip so a long scroll can release pictures from the previous one.
        cx.view.hold_pictures(PICTURES, held);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_library_scrolls_without_reusing_a_visible_card_or_losing_focus() {
        let mut w = Window::default();
        w.update(620, 250, 258);
        let slot = w.cards.iter().position(|s| *s == Some(258)).unwrap();
        w.update(620, 252, 258);
        assert_eq!(w.card(slot), Some(258));
        w.update(620, 585, 258);
        assert_eq!(w.card(slot), Some(258));
        for k in [0, 257, 259, 619] {
            assert!(w.cards.contains(&Some(k)));
        }
        w.update(620, 0, 0);
        assert_eq!(w.card(0), Some(0));
        assert!(w.cards.contains(&Some(619)));
        w.update(3, 0, 2);
        assert!(w.card(3).is_none());
    }
}
