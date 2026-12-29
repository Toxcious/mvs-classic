//! (the port's own) Seventh Heaven's shared score pips.

use std::f64::consts::TAU;
use std::sync::Arc;

use crate::element::{DrawEffects, Element, ElementList, MeshEl};
use crate::hud::gauntlet;

use super::badge::{Badge, INK, Point, radial};
use super::{GOLD, Rgba, WHITE, blend};

const PIP: &str = "/Game/Panda_Main/UI/In-Game/Images/ui_hud_scorepip_white.ui_hud_scorepip_white";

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
