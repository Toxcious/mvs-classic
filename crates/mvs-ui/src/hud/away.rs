//! An online player's connection state, either by their portrait for others or at the free edge for their own screen.

use super::custom_text::{AWAY, RECONNECTING, reconnect_time};
use super::replay_ui::{GOLD, PAPER, Paint, unit};
use crate::bundle::{Bundle, Rgba};
use crate::element::ElementList;
use crate::text::Fonts;

const NIGHT: Rgba = [0.0034, 0.0075, 0.0262, 0.93];

impl super::Hud {
    /// The top edge of the painted team stripe in device pixels. Anchor the badge here so that
    /// damage, cooldowns and long names outside the portrait do not displace it.
    pub fn away_rect(&self, player: usize) -> Option<[f64; 4]> {
        self.scoreboard.away_rect(player)
    }
}

/// The HUD canvas in device pixels, and each portrait's team stripe (`Hud::away_rect`).
pub struct AwayOverlay<'a> {
    pub size: [u32; 2],
    pub layer: i32,
    pub slot_rect: &'a dyn Fn(usize) -> Option<[f64; 4]>,
    pub menu: &'a Bundle,
    pub bottom: bool,
}

fn plate(p: &mut Paint<'_>, x: f64, y: f64, w: f64, h: f64, rim: f64) {
    p.strip(x, y, w, h, NIGHT);
    p.strip(x - 0.08 * (h - rim), y + h - rim, w, rim, GOLD);
}

pub fn draw(
    o: &AwayOverlay<'_>,
    away: &[usize],
    reconnecting_s: Option<u32>,
    fonts: &mut Fonts,
    list: &mut ElementList,
) {
    let mut p = Paint::new(o.size, o.layer, o.menu, fonts, list, None);
    let scale = unit(o.size);
    for &slot in away {
        let Some(rect) = (o.slot_rect)(slot) else { continue };
        let [x, y, w, _] = rect.map(|n| n / scale);
        let k = (w / 69.).clamp(0.7, 1.2);
        // Keep the face and the team stripe visible, including on the smaller eight-player portraits.
        let cx = x + w / 2.;
        let top = y - 24. * k;
        plate(&mut p, cx - 36. * k, top, 72. * k, 26. * k, 2. * k);
        p.label(cx, top + 12. * k, 0.5, 17. * k, AWAY, GOLD);
    }
    if let Some(s) = reconnecting_s {
        // The referee can still be settling the result when the reconnect window expires.
        let seconds = (s > 0).then(|| reconnect_time(s));
        let extra = seconds.as_deref().map_or(0., |text| 15. + p.number_width(27., text));
        let w = 24. + 25. + 15. + p.width(26., RECONNECTING) + extra + 24.;
        let x = (p.w - w) / 2.;
        let y = if o.bottom { 106. } else { p.h - 159. };
        plate(&mut p, x, y, w, 53., 3.);
        p.icon(x + 36.5, y + 25., 25., "ui_icons_spinner", PAPER);
        p.label(x + 64., y + 25., 0., 26., RECONNECTING, PAPER);
        if let Some(text) = seconds {
            p.number(x + w - 24., y + 25., 1., 27., &text, GOLD);
        }
    }
}
