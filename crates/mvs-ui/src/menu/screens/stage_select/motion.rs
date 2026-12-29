//! (the port's own) The stage select screen's motion: the eased values (the strip's
//! scroll and the right stick's pan of it, the night giving way to the live stage, the name block coming in, the
//! Rave reveal) and where each widget sits this frame.

use super::places::Board;
use mvs_protocol::weather::TimePick;

use super::tree::{EM, NIGHT, Part, Ui, alpha, col};
use crate::menu::controller::Cx;
use crate::slate::{Margin, Vis};

/// A cubic Bezier easing of control points (x1, y1, x2, y2), as CSS's `cubic-bezier`.
#[derive(Clone, Copy, Debug)]
pub struct Ease(pub f64, pub f64, pub f64, pub f64);

/// The Rave icon's pop: a little past and back.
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
}

/// The screen's eased state.
#[derive(Clone, Debug)]
pub struct Motion {
    pub(super) window: super::window::Window,
    scroll: Tween,
    /// The strip moved by the right stick from where the focus puts it (Slate units; 0 when a key moves the focus).
    pan: f64,
    /// The live stage drawn behind (1) or the night (0).
    live: Tween,
    /// The name block's entry, from 0 to 1.
    enter: Tween,
    /// The Rave icon's scale: 1 at rest, popping in from 0 at its reveal.
    pop: Tween,
    /// When the Rave's reveal banner came up (None: not shown).
    banner: Option<f64>,
    started: bool,
}

/// Ten fixed slots across the usual 16:9 viewport. Longer strips pan.
const CARD: [f64; 2] = [6.8 * EM, 3.75 * EM];
const GAP: f64 = 0.68 * EM;
const STRIP_SIDE: f64 = 2.8 * EM;
const STRIP_BOTTOM: f64 = 4.1 * EM;
/// The Rave's reveal banner: its time on screen, its fade in and its fade out (s).
const BANNER_TIME: f64 = 3.0;
const BANNER_IN: f64 = 0.25;
const BANNER_OUT: f64 = 0.5;

impl Motion {
    pub fn new() -> Motion {
        Motion {
            window: Default::default(),
            scroll: Tween::new(0.0, 0.45, OUT),
            pan: 0.0,
            live: Tween::new(0.0, 0.25, SOFT),
            enter: Tween::new(1.0, 0.35, OUT),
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

    /// The Rave icon pops in (its reveal): from nothing to a little past its size and back.
    pub fn pop(&mut self, now: f64) {
        self.pop.set(0.0);
        self.pop.go(1.0, now);
        self.banner = Some(now);
    }

    /// Every widget placed for this frame.
    pub fn place(&mut self, cx: &mut Cx<'_>, ui: &mut Ui, board: &Board, now: f64) {
        let [w, h] = cx.view.viewport_size();
        self.place_backdrop(cx, ui, [w, h], now);
        self.place_strip(cx, ui, board, [w, h], now);
        self.place_info(cx, ui, now);
        self.place_banner(cx, ui, now);
        cx.view.tree_mut().widget_mut(ui.shuffle).vis =
            if board.focus == 0 { Vis::HitTestInvisible } else { Vis::Collapsed };
        for c in &ui.cells {
            let t = cx.view.tree_mut();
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
        // Keep the stage's own lighting. Shade the controls more heavily than the centre.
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
        shade(t, ui.wash, [0.0, 0.0, w, h], 180.0, 1.0 - live);
        t.widget_mut(ui.wash).color = alpha(col(0x23528a), 1.0 - live);
        t.widget_mut(ui.wash).paint_order = 0;
        shade(t, ui.shade_top, [0.0, 0.0, w, 0.18 * h], 180.0, 0.86);
        shade(t, ui.shade_bottom, [0.0, 0.49 * h, w, 0.51 * h], 0.0, 0.78);
        shade(t, ui.shade_low, [0.0, 0.77 * h, w, 0.23 * h], 0.0, 0.88);
        let lw = 0.39 * w;
        shade(t, ui.shade_left, [(lw - h) / 2.0, (h - lw) / 2.0, h, lw], 90.0, 0.32 * live);
        for (i, wd) in ui.dots.iter().copied().enumerate() {
            let y = if i == 0 { -0.12 * h } else { 0.86 * h };
            shade(t, wd, [0.0, y, w, 0.26 * h], if i == 0 { 180.0 } else { 0.0 }, 0.055);
            t.widget_mut(wd).paint_order = 2;
            t.widget_mut(wd).color = alpha(col(0x6086ae), 0.068);
        }
        for wd in [ui.top, ui.weather_row, ui.info, ui.hints, ui.hint_right] {
            t.widget_mut(wd).paint_order = top + 2;
        }
    }

    fn place_strip(&mut self, cx: &mut Cx<'_>, ui: &mut Ui, board: &Board, [w, h]: [f64; 2], now: f64) {
        let room = w - 2.0 * STRIP_SIDE;
        // Allow one more slot for Training Room. Keep narrow screens scrollable.
        let count = board.cards() as f64;
        let cw = ((room + GAP) / count - GAP).clamp(6.1 * EM, CARD[0]);
        let chh = cw * CARD[1] / CARD[0];
        let total = count * (cw + GAP) - GAP;
        let at = board.focus as f64 * (cw + GAP);
        let want = if total <= room {
            self.pan = 0.0;
            -(room - total) / 2.0
        } else {
            let base = (at + cw / 2.0 - room / 2.0).clamp(0.0, total - room);
            let to = (base + self.pan).clamp(0.0, total - room);
            self.pan = to - base;
            to
        };
        // Filtering or wrapping a long library can move hundreds of maps.
        // Jump there instead of requesting thumbnails for every intervening strip.
        if self.started && (self.scroll.at(now) - want).abs() <= 2.0 * room {
            self.scroll.go(want, now);
        } else {
            self.scroll.set(want);
        }
        let start = STRIP_SIDE - self.scroll.at(now);
        let y = h - STRIP_BOTTOM - chh;
        let first = ((-start / (cw + GAP)).max(0.0) as usize).saturating_sub(2);
        self.window.bind(cx, ui, board, first);
        for (slot, parts) in ui.cards.iter().enumerate() {
            let Some(k) = self.window.card(slot) else { continue };
            let x = start + k as f64 * (cw + GAP);
            let focused = board.focus == k;
            let open = k == 0 || board.places.get(k - 1).is_some_and(|p| p.open());
            let picked = if k == 0 { board.multi && board.all_picked() } else { board.place_picked(k - 1) };
            let t = cx.view.tree_mut();
            let ol = t.widget_mut(parts.outline);
            // Keep the hit rectangle fixed even at the edge under a stationary mouse.
            let border = 0.16 * EM;
            ol.offsets = Margin { l: x - border, t: y - border, r: cw + 2.0 * border, b: chh + 2.0 * border };
            ol.brush_w = cw + 2.0 * border;
            ol.brush_h = chh + 2.0 * border;
            ol.paint_order = 2;
            ol.vis = if focused { Vis::HitTestInvisible } else { Vis::Collapsed };
            let c = t.widget_mut(parts.clip);
            c.offsets = Margin { l: x, t: y, r: cw, b: chh };
            c.paint_order = 2;
            c.opacity = if open { 1.0 } else { 0.45 };
            let p = t.widget_mut(parts.picture);
            if parts.face.is_none() {
                // Keep off-screen neighbours navigable without drawing full-size
                // custom pictures outside the viewport.
                p.vis = if x + cw > 0.0 && x < w { Vis::HitTestInvisible } else { Vis::Hidden };
                let [tw, th] = parts.tex_size;
                let (fw, fh) = (cw + 2.0, chh + 2.0);
                let fit = if tw > 0.0 && th > 0.0 { (fw / tw).max(fh / th) } else { 1.0 };
                let (pw, ph) = if tw > 0.0 && th > 0.0 { (tw * fit, th * fit) } else { (fw, fh) };
                p.brush_w = pw;
                p.brush_h = ph;
                p.offsets = Margin { l: (cw - pw) / 2.0, t: (chh - ph) / 2.0, r: pw, b: ph };
                let b = if focused || picked { 1.0 } else { 0.78 };
                p.color = [b, b, b, 1.0];
            }
            t.widget_mut(parts.badge).vis = if picked { Vis::HitTestInvisible } else { Vis::Collapsed };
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
