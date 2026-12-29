//! (the port's own) The combat picks' overhead gauges and Seventh Heaven's shared score pips.

use std::f64::consts::TAU;
use std::sync::Arc;

use mvs_sim::World;
use mvs_sim::world::{wheel_combat, wheel_events};

use crate::element::{DrawEffects, Element, ElementList, MeshEl};
use crate::hud::{Anchor, HudSetup, gauntlet};

use super::badge::{Badge, INK, Point, radial};
use super::{GOLD, Rgba, WHITE, WheelCard, blend};

const PIP: &str = "/Game/Panda_Main/UI/In-Game/Images/ui_hud_scorepip_white.ui_hud_scorepip_white";

impl WheelCard {
    pub fn observe_combat(&mut self, w: &World, setup: &HudSetup) {
        self.seventh = wheel_combat::seventh(w);
        self.gauges.clear();
        // A spectator can see every mark. On a shared screen show the longest one a human can claim.
        let viewers = setup
            .players
            .iter()
            .enumerate()
            .take(w.players.len())
            .filter(|&(slot, p)| if setup.local_play { !p.bot } else { slot == setup.me })
            .map(|(slot, _)| wheel_events::controlled(w, slot));
        for &f in &w.players {
            let mut g = wheel_combat::gauges(w, f);
            if g.revenge > 0.0 {
                g.revenge =
                    viewers.clone().map(|me| wheel_combat::revenge(w, f, me)).reduce(f32::max).unwrap_or(g.revenge);
            }
            self.gauges.push(g);
        }
    }

    pub fn draw_gauges(&self, slot: usize, p: Anchor, dpi: f64, occupied: bool, out: &mut ElementList) {
        let Some(g) = self.gauges.get(slot) else { return };
        let row = [(Icon::Bolt, g.charge), (Icon::Shield, g.breaker), (Icon::Return, g.revenge)];
        let mut active = row.into_iter().filter(|&(_, fraction)| fraction > 0.0);
        let Some(first) = active.next() else { return };
        let second = active.next();
        // Leave the upper half of the 250 x 160 AttachedTop clear when it paints a state or struggle meter.
        let rise = if occupied { 120.0 } else { 40.0 };
        let centre = [f64::from(p.x), f64::from(p.y) - rise * dpi];
        let mut b =
            Badge { centre, dpi: 2.0 * dpi, quads: Vec::with_capacity(if second.is_some() { 400 } else { 200 }) };
        if let Some(other) = second {
            b.gauge(-19.0, first);
            b.gauge(19.0, other);
        } else {
            b.gauge(0.0, first);
        }
        b.emit(out, 1.0);
    }
}

enum Icon {
    Bolt,
    Shield,
    Return,
}

impl Badge {
    fn emit(self, out: &mut ElementList, opacity: f64) {
        let mesh = MeshEl { tint: [1.0, 1.0, 1.0, opacity], quads: Arc::new(self.quads), ..Default::default() };
        let layer = i32::try_from(out.elements.len()).unwrap_or(i32::MAX);
        out.push(layer, None, DrawEffects::NONE, Element::Mesh(mesh));
    }

    /// Clockwise turns from twelve o'clock.
    fn arc(&mut self, c: Point, radius: f64, width: f64, turns: [f64; 2], color: Rgba) {
        let edge = |i| {
            let angle = TAU * (turns[0] - 0.25 + (turns[1] - turns[0]) * f64::from(i) / 32.0);
            [radial(c, angle, radius - width / 2.0), radial(c, angle, radius + width / 2.0)]
        };
        let mut start = edge(0);
        for i in 1..=32 {
            let end = edge(i);
            self.quad([start[0], start[1], end[0], end[1]], color, color);
            start = end;
        }
    }

    fn gauge(&mut self, x: f64, (icon, progress): (Icon, f32)) {
        let c = [x, 0.0];
        let color = match icon {
            Icon::Bolt => GOLD,
            Icon::Shield => [0.08, 0.68, 1.0, 1.0],
            Icon::Return => [1.0, 0.10, 0.28, 1.0],
        };
        self.disk(c, 17.5, INK);
        self.arc(c, 13.8, 2.7, [0.0, 1.0], [0.135, 0.16, 0.22, 1.0]);
        self.arc(c, 13.8, 2.7, [0.0, f64::from(progress).min(1.0)], color);
        let p = |dx: f64, y| [x + dx, y];
        match icon {
            Icon::Bolt => {
                self.quad([p(0.0, -9.0), p(4.5, -9.0), p(-6.0, 1.3), p(-1.0, 1.3)], color, color);
                self.quad([p(0.0, -1.3), p(6.0, -1.3), p(-3.0, 9.0), p(-2.5, 9.0)], color, color);
                self.quad([p(-3.5, -1.3), p(4.0, -1.3), p(-4.0, 1.3), p(3.5, 1.3)], color, color);
            }
            Icon::Shield => {
                self.quad([p(0.0, -8.5), p(0.0, -8.5), p(-7.5, -6.8), p(7.5, -6.8)], color, color);
                self.quad([p(-7.5, -6.8), p(7.5, -6.8), p(-7.5, 4.0), p(7.5, 4.0)], color, color);
                self.quad([p(-7.5, 4.0), p(7.5, 4.0), p(-4.0, 8.0), p(4.0, 8.0)], color, color);
                self.quad([p(-4.0, 8.0), p(4.0, 8.0), p(0.0, 10.0), p(0.0, 10.0)], color, color);
            }
            Icon::Return => {
                self.arc(c, 6.4, 2.8, [-0.08, 0.65], color);
                self.quad([p(-8.5, -2.0), p(-8.5, -2.0), p(-2.0, -10.0), p(0.0, -2.0)], color, color);
            }
        }
    }
}

pub(super) fn pips(out: &mut ElementList, centre: Point, dpi: f64, opacity: f64, n: u8, age: i32) {
    let power = n >= 6;
    let tone = if power { GOLD } else { [1.0, 0.34, 0.035, 1.0] };
    let t = ((f64::from(age) - 1.0) / 22.0).clamp(0.0, 1.0);
    let pop = 1.0 - t * t * (3.0 - 2.0 * t);
    let mut b = Badge { centre, dpi, quads: Vec::with_capacity(36) };
    let layer = i32::try_from(out.elements.len()).unwrap_or(i32::MAX);
    for k in 1..=7 {
        let x = 19.0 * (f64::from(k) - 4.0);
        let r = if k == 7 {
            9.0 + if power { (f64::from(age) / 3.0).sin() * 1.25 } else { 0.0 }
        } else if k == n {
            6.7 + 2.7 * pop
        } else if k < n {
            6.7
        } else {
            4.0
        };
        let mut disk = |size: f64, mut tint: Rgba| {
            let d = size * dpi;
            tint[3] *= opacity;
            gauntlet::picture(out, layer, [centre[0] + x * dpi - d, centre[1] - d, 2.0 * d, 2.0 * d], PIP, tint);
        };
        disk(r + 1.7, INK);
        if k <= n {
            disk(r, tone);
        } else {
            disk(r, WHITE);
            disk(r - 1.4, blend(INK, tone, 0.095));
        }
        if k == 7 {
            let star = if n == 7 {
                INK
            } else if power {
                GOLD
            } else {
                WHITE
            };
            let tip = r * 0.77;
            for (dx, dy) in [(0.0, -tip), (tip, 0.0), (0.0, tip), (-tip, 0.0)] {
                b.quad(
                    [
                        [x + dx, dy],
                        [x + (dx + dy) * 0.18, (dy - dx) * 0.18],
                        [x + (dx - dy) * 0.18, (dy + dx) * 0.18],
                        [x, 0.0],
                    ],
                    star,
                    star,
                );
            }
        }
        if k == n && pop > 0.0 {
            b.arc([x, 0.0], 7.0 + (1.0 - pop) * 14.0, 1.8, [0.0, 1.0], [tone[0], tone[1], tone[2], pop]);
        }
    }
    b.emit(out, opacity);
}
