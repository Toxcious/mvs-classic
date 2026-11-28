//! (the port's own) The stage select screen's motion: the eased values (a card growing into focus, the strip's
//! scroll and the right stick's pan of it, the night giving way to the live stage, the name block coming in, a
//! weather's mark) and where each widget sits this frame.

use super::places::Board;
use mvs_protocol::weather::TimePick;

use super::tree::{EM, NIGHT, Part, Ui, WHITE, alpha, col};
use crate::menu::controller::Cx;
use crate::slate::{Margin, Vis};

/// A cubic Bezier easing of control points (x1, y1, x2, y2), as CSS's `cubic-bezier`.
#[derive(Clone, Copy, Debug)]
pub struct Ease(pub f64, pub f64, pub f64, pub f64);

/// The card's growth into focus: a little past and back.
pub const SPRING: Ease = Ease(0.2, 0.9, 0.3, 1.2);
/// The name block coming in and the strip's scroll: quick, then slow.
pub const OUT: Ease = Ease(0.2, 0.8, 0.2, 1.0);
/// The backdrop's fades.
pub const SOFT: Ease = Ease(0.4, 0.0, 0.2, 1.0);

impl Ease {
    /// The eased value at `u` in [0, 1].
    pub fn at(self, u: f64) -> f64 {
        let u = u.clamp(0.0, 1.0);
        let Ease(x1, y1, x2, y2) = self;
        let bez = |t: f64, a: f64, b: f64| {
            let s = 1.0 - t;
            3.0 * s * s * t * a + 3.0 * s * t * t * b + t * t * t
        };
        // t of x(t) = u by bisection (x is monotone for x1, x2 in [0, 1])
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..30 {
            let mid = 0.5 * (lo + hi);
            if bez(mid, x1, x2) < u {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        bez(0.5 * (lo + hi), y1, y2)
    }
}

/// A value easing from `from` to `to` over `dur` s from `t0`.
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    from: f64,
    to: f64,
    t0: f64,
    dur: f64,
    ease: Ease,
}

impl Tween {
    pub fn new(v: f64, dur: f64, ease: Ease) -> Tween {
        Tween { from: v, to: v, t0: 0.0, dur, ease }
    }

    pub fn at(&self, now: f64) -> f64 {
        if self.dur <= 0.0 {
            return self.to;
        }
        let e = self.ease.at((now - self.t0) / self.dur);
        self.from + (self.to - self.from) * e
    }

    /// On to `to` from where it is now (no change when it is already going there).
    pub fn go(&mut self, to: f64, now: f64) {
        if to == self.to {
            return;
        }
        self.from = self.at(now);
        self.to = to;
        self.t0 = now;
    }

    /// At `v` now, still.
    pub fn set(&mut self, v: f64) {
        self.from = v;
        self.to = v;
    }

    pub fn target(&self) -> f64 {
        self.to
    }
}

/// The screen's eased state.
#[derive(Clone, Debug)]
pub struct Motion {
    grow: Vec<Tween>,
    scroll: Tween,
    /// The strip moved by the right stick from where the focus puts it (Slate units; 0 when a key moves the focus).
    pan: f64,
    /// The live stage drawn behind (1) or the night (0).
    live: Tween,
    /// The name block's entry, from 0 to 1.
    enter: Tween,
    marks: Vec<Tween>,
    /// The Rave icon's scale: 1 at rest, popping in from 0 at its reveal.
    pop: Tween,
    /// When the Rave's reveal banner came up (None: not shown).
    banner: Option<f64>,
    started: bool,
}

/// The card sizes, at rest and in focus: the box a card's slanted cut spans (its top edge starts 13% of the width in
/// from the left, its bottom edge ends 13% in from the right).
const CARD: [f64; 2] = [6.1 * EM, 3.9 * EM];
const CARD_FOCUS: [f64; 2] = [10.3 * EM, 6.5 * EM];
/// The room between two cards' boxes.
const GAP: f64 = 0.1 * EM;
/// The room kept at the strip's ends when it scrolls.
const STRIP_SIDE: f64 = 3.0 * EM;
const STRIP_BOTTOM: f64 = 3.4 * EM;
/// The cards' slant: the tangent of the shear (13% of a card's width over its height).
pub const SLANT: f64 = 0.2;
const SHEAR: f64 = -11.31;
/// The Rave's reveal banner: its time on screen, its fade in and its fade out (s).
const BANNER_TIME: f64 = 3.0;
const BANNER_IN: f64 = 0.25;
const BANNER_OUT: f64 = 0.5;

impl Motion {
    pub fn new(cards: usize, weathers: usize) -> Motion {
        Motion {
            grow: vec![Tween::new(0.0, 0.22, SPRING); cards],
            scroll: Tween::new(0.0, 0.45, OUT),
            pan: 0.0,
            live: Tween::new(0.0, 0.25, SOFT),
            enter: Tween::new(1.0, 0.35, OUT),
            marks: vec![Tween::new(0.0, 0.18, OUT); weathers],
            pop: Tween::new(1.0, 0.4, SPRING),
            banner: None,
            started: false,
        }
    }

    /// The name block comes in again (its stage or layout changed).
    pub fn enter(&mut self, now: f64) {
        self.enter.set(0.0);
        self.enter.go(1.0, now);
    }

    /// The strip moved `by` Slate units (the right stick; kept inside the strip's ends at the next place).
    pub fn pan(&mut self, by: f64) {
        self.pan += by;
    }

    /// The strip back to where the focus puts it (a key moved the focus).
    pub fn unpan(&mut self) {
        self.pan = 0.0;
    }

    /// The live stage behind is drawn (`on`) or not.
    pub fn live(&mut self, on: bool, now: f64) {
        self.live.go(if on { 1.0 } else { 0.0 }, now);
    }

    /// The weather `k`'s mark shown or not.
    pub fn mark(&mut self, k: usize, on: bool, now: f64) {
        if let Some(m) = self.marks.get_mut(k) {
            m.go(if on { 1.0 } else { 0.0 }, now);
        }
    }

    /// The Rave icon pops in (its reveal): from nothing to a little past its size and back.
    pub fn pop(&mut self, now: f64) {
        self.pop.set(0.0);
        self.pop.go(1.0, now);
        self.banner = Some(now);
    }

    /// Every widget placed for this frame.
    pub fn place(&mut self, cx: &mut Cx<'_>, ui: &Ui, board: &Board, now: f64) {
        let [w, h] = cx.view.viewport_size();
        for (k, g) in self.grow.iter_mut().enumerate() {
            let to = if k == board.focus { 1.0 } else { 0.0 };
            if self.started {
                g.go(to, now);
            } else {
                g.set(to);
            }
        }
        if !self.started {
            for m in &mut self.marks {
                m.set(m.target());
            }
        }
        self.place_backdrop(cx, ui, [w, h], now);
        self.place_strip(cx, ui, board, [w, h], now);
        self.place_info(cx, ui, now);
        self.place_banner(cx, ui, now);
        for (k, c) in ui.cells.iter().enumerate() {
            let s = self.marks[k].at(now);
            let t = cx.view.tree_mut();
            t.widget_mut(c.mark).transform.scale = [s, 1.0];
            t.widget_mut(c.mark).opacity = s.min(1.0);
            if c.part == Part::Time && TimePick::ALL[c.k] == TimePick::Rave {
                let p = self.pop.at(now).max(0.0);
                t.widget_mut(c.icon).transform.scale = [p, p];
            }
        }
        self.started = true;
    }

    fn place_backdrop(&mut self, cx: &mut Cx<'_>, ui: &Ui, [w, h]: [f64; 2], now: f64) {
        let live = self.live.at(now).clamp(0.0, 1.0);
        let top = 0;
        let t = cx.view.tree_mut();
        t.widget_mut(ui.base).opacity = 1.0 - live;
        // the shades, gradients light enough to show the stage: dark at the top for the bar, at the bottom for the
        // name and the strip, at the left for the name
        let night = col(NIGHT);
        let shade = |t: &mut crate::slate::Tree, wd, rect: [f64; 4], angle: f64, a: f64| {
            let x = t.widget_mut(wd);
            x.offsets = Margin { l: rect[0], t: rect[1], r: rect[2], b: rect[3] };
            x.brush_w = rect[2];
            x.brush_h = rect[3];
            x.transform.angle = angle;
            x.transform.pivot = [0.5, 0.5];
            x.color = alpha(night, a);
            x.paint_order = top + 1;
        };
        shade(t, ui.shade_top, [0.0, 0.0, w, 0.17 * h], 180.0, 0.75);
        shade(t, ui.shade_bottom, [0.0, 0.52 * h, w, 0.48 * h], 0.0, 0.7);
        shade(t, ui.shade_low, [0.0, 0.82 * h, w, 0.18 * h], 0.0, 0.5);
        // (a ramp turned a quarter: its dark end at the left; the box is turned about its centre)
        let lw = 0.4 * w;
        shade(t, ui.shade_left, [lw / 2.0 - h / 2.0, h / 2.0 - lw / 2.0, h, lw], 90.0, 0.45);
        for wd in [ui.top, ui.weather_row, ui.info, ui.hints, ui.hint_right] {
            t.widget_mut(wd).paint_order = top + 2;
        }
    }

    fn place_strip(&mut self, cx: &mut Cx<'_>, ui: &Ui, board: &Board, [w, h]: [f64; 2], now: f64) {
        let lerp = |a: f64, b: f64, g: f64| a + (b - a) * g;
        let sizes: Vec<(f64, f64, f64)> = self
            .grow
            .iter()
            .map(|g| {
                let g = g.at(now);
                (lerp(CARD[0], CARD_FOCUS[0], g), lerp(CARD[1], CARD_FOCUS[1], g), g)
            })
            .collect();
        // the strip centred while it fits; else the scroll keeps the focused card (at its full size) on the screen
        let rest: Vec<f64> = (0..sizes.len()).map(|k| if k == board.focus { CARD_FOCUS[0] } else { CARD[0] }).collect();
        let total: f64 = rest.iter().sum::<f64>() + GAP * (rest.len().saturating_sub(1)) as f64;
        let room = w - 2.0 * STRIP_SIDE;
        let at: f64 = rest[..board.focus.min(rest.len())].iter().map(|r| r + GAP).sum();
        let want = if total <= room {
            self.pan = 0.0;
            -(room - total) / 2.0
        } else {
            let base = (at + CARD_FOCUS[0] / 2.0 - room / 2.0).clamp(0.0, total - room);
            let to = (base + self.pan).clamp(0.0, total - room);
            self.pan = to - base;
            to
        };
        if self.started {
            self.scroll.go(want, now);
        } else {
            self.scroll.set(want);
        }
        let mut x = STRIP_SIDE - self.scroll.at(now);
        let base = h - STRIP_BOTTOM;
        let top = 2;
        for (k, (bw, chh, g)) in sizes.iter().copied().enumerate() {
            // (the cut: a box sheared about its middle, its edges 87% of the card's box)
            let cw = bw - SLANT * chh;
            let cx_ = x + SLANT * chh / 2.0;
            let parts = &ui.cards[k];
            let y = base - chh;
            let open = k == 0 || board.places.get(k - 1).is_some_and(|p| p.open());
            let picked = if k == 0 { board.multi && board.all_picked() } else { board.place_picked(k - 1) };
            let t = cx.view.tree_mut();
            // the outline: a white parallelogram a little larger, behind the card
            let (ox, oy) = (0.1 * EM, 0.16 * EM);
            let ol = t.widget_mut(parts.outline);
            ol.offsets = Margin { l: cx_ - ox, t: y - oy, r: cw + 2.0 * ox, b: chh + 2.0 * oy };
            ol.brush_w = cw + 2.0 * ox;
            ol.brush_h = chh + 2.0 * oy;
            ol.paint_order = top;
            ol.transform.shear = [SHEAR, 0.0];
            ol.opacity = g.clamp(0.0, 1.0) * 0.95;
            ol.vis = if g > 0.01 { Vis::HitTestInvisible } else { Vis::Collapsed };
            let c = t.widget_mut(parts.clip);
            c.offsets = Margin { l: cx_, t: y, r: cw, b: chh };
            c.transform.shear = [SHEAR, 0.0];
            c.paint_order = top;
            // a place that cannot be picked is dimmer still
            c.opacity = if open { 1.0 } else { 0.45 };
            // the picture: unslanted inside the slanted cut, the cut's width and slant covered
            let p = t.widget_mut(parts.picture);
            if parts.face.is_none() {
                let [tw, th] = parts.tex_size;
                let (fw, fh) = (bw + 2.0, chh + 2.0);
                let fit = if tw > 0.0 && th > 0.0 { (fw / tw).max(fh / th) } else { 1.0 };
                let (pw, ph) = if tw > 0.0 && th > 0.0 { (tw * fit, th * fit) } else { (fw, fh) };
                p.brush_w = pw;
                p.brush_h = ph;
                p.offsets = Margin { l: (cw - pw) / 2.0, t: (chh - ph) / 2.0, r: pw, b: ph };
                p.transform.shear = [-SHEAR, 0.0];
                let b = lerp(0.62, 1.0, g.clamp(0.0, 1.0));
                p.color = [b * b, b * b, b * b, 1.0];
            } else {
                let b = lerp(0.62, 1.0, g.clamp(0.0, 1.0));
                p.opacity = b;
            }
            if let Some(f) = parts.face {
                let fw = t.widget_mut(f);
                let s = lerp(1.0, 1.35, g);
                fw.transform.scale = [s, s];
                fw.transform.shear = [-SHEAR, 0.0];
            }
            t.widget_mut(parts.badge).vis = if picked { Vis::HitTestInvisible } else { Vis::Collapsed };
            // the bar under the focused card: from 6% to 80% of its box, 0.35 em under it
            let bar = t.widget_mut(parts.bar);
            let (lw, lh) = (0.74 * bw, 0.2 * EM);
            bar.offsets = Margin { l: x + 0.06 * bw, t: base + 0.35 * EM, r: lw, b: lh };
            bar.brush_w = lw;
            bar.brush_h = lh;
            bar.paint_order = top;
            bar.transform.scale = [g.clamp(0.0, 1.0), 1.0];
            bar.opacity = g.clamp(0.0, 1.0);
            bar.vis = if g > 0.01 { Vis::HitTestInvisible } else { Vis::Collapsed };
            x += bw + GAP;
        }
    }

    /// The Rave's reveal banner: in over `BANNER_IN` s, held, out over `BANNER_OUT` s, gone `BANNER_TIME` s after it came.
    fn place_banner(&mut self, cx: &mut Cx<'_>, ui: &Ui, now: f64) {
        let a = match self.banner {
            Some(t0) if now - t0 < BANNER_TIME => {
                let t = now - t0;
                let fade_in = OUT.at(t / BANNER_IN);
                let fade_out = 1.0 - SOFT.at((t - (BANNER_TIME - BANNER_OUT)) / BANNER_OUT);
                fade_in.min(fade_out)
            }
            _ => {
                self.banner = None;
                0.0
            }
        };
        let x = cx.view.tree_mut().widget_mut(ui.banner);
        x.opacity = a;
        x.transform.translation = [0.0, -0.6 * EM * (1.0 - a)];
        x.vis = if a > 0.0 { Vis::HitTestInvisible } else { Vis::Collapsed };
    }

    fn place_info(&mut self, cx: &mut Cx<'_>, ui: &Ui, now: f64) {
        let e = self.enter.at(now).clamp(0.0, 1.0);
        let x = cx.view.tree_mut().widget_mut(ui.info);
        x.opacity = e;
        x.transform.translation = [-1.4 * EM * (1.0 - e), 0.0];
        x.transform.shear = [-6.0 * (1.0 - e), 0.0];
        let _ = WHITE;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_easing_runs_from_nought_to_one() {
        for e in [SPRING, OUT, SOFT] {
            assert!(e.at(0.0).abs() < 1e-6);
            assert!((e.at(1.0) - 1.0).abs() < 1e-6);
        }
        assert!(SPRING.at(0.7) > 1.0, "the focus goes a little past");
        let mut t = Tween::new(0.0, 1.0, OUT);
        t.go(10.0, 5.0);
        assert!(t.at(5.0).abs() < 1e-6);
        assert!((t.at(6.0) - 10.0).abs() < 1e-9);
        t.go(0.0, 5.5);
        assert!(t.at(5.5) > 5.0, "a new target starts from where the value is");
    }
}
