//! Two full-height winner and loser banners around a shared stat comparison.
use super::*;
use crate::slate::Vis;
use mvs_render::menuscene::podium::duel_slide;

pub(super) const LEFT: [f64; 2] = [112., 1328.];
pub(super) const WIDTH: f64 = 480.;
// The card ends behind its name plate, which is its bottom edge.
pub(super) const HEIGHT: f64 = 716.;
pub(super) const ART: f64 = 711.;

#[derive(Default, Debug)]
pub(crate) struct Entrance {
    pub(in super::super) pad_hint: bool,
    pub(super) shortcuts: Vec<[WidgetId; 3]>,
    hint_style: Option<(bool, crate::controllers::Style)>,
    banners: Vec<(WidgetId, bool)>,
    rises: Vec<(WidgetId, [f64; 2], bool)>,
    reveals: Vec<(WidgetId, f64)>,
    age: f64,
}

impl Entrance {
    pub(super) fn banner(&mut self, cx: &mut Cx<'_>, w: WidgetId, side: usize) {
        wd(cx, w).transform.translation[0] = duel_slide(0., side == 0);
        self.banners.push((w, side == 0));
    }
    pub(super) fn rise(&mut self, cx: &mut Cx<'_>, w: WidgetId, at: [f64; 2], compact: bool) {
        wd(cx, w).transform.translation[1] = mvs_render::menuscene::podium::card_rise(0., at, compact);
        self.rises.push((w, at, compact));
    }

    pub(super) fn reveal(&mut self, cx: &mut Cx<'_>, w: WidgetId, delay: f64) {
        wd(cx, w).opacity = 0.;
        self.reveals.push((w, delay));
    }

    pub(crate) fn advance(&mut self, screen: &mut MenuScreen, dt: f64) -> bool {
        // The foreground arrives on ShowFighter, on the same tick the montage starts.
        let pad = self.pad_hint;
        let style = crate::controllers::active_style();
        if self.hint_style != Some((pad, style)) {
            self.hint_style = Some((pad, style));
            let icon = screen.view.input_icon("Gamepad_Special_Left").map(str::to_owned);
            if let Some(path) = &icon {
                screen.view.load_texture(path);
            }
            let art = pad && icon.is_some();
            for &[cap, key, button] in &self.shortcuts {
                let tree = screen.view.tree_mut();
                let name = if pad {
                    crate::prompts::label(style, "Gamepad_Special_Left").unwrap_or_default()
                } else {
                    words::DETAILS_KEY
                };
                tree.widget_mut(key).text = name.to_owned();
                tree.widget_mut(cap).vis = if art { Vis::Collapsed } else { Vis::HitTestInvisible };
                tree.widget_mut(button).tex = icon.clone();
                tree.widget_mut(button).vis = if art { Vis::HitTestInvisible } else { Vis::Collapsed };
            }
        }
        if self.reveals.is_empty() {
            return false;
        }
        self.age += dt;
        let tree = screen.view.tree_mut();
        let moving = !self.banners.is_empty() || !self.rises.is_empty();
        self.rises.retain(|&(id, at, compact)| {
            let offset = mvs_render::menuscene::podium::card_rise(self.age, at, compact);
            tree.widget_mut(id).transform.translation[1] = offset;
            offset != 0.
        });
        for &(w, winner) in &self.banners {
            tree.widget_mut(w).transform.translation[0] = duel_slide(self.age, winner);
        }
        if duel_slide(self.age, true) == 0. {
            self.banners.clear();
        }
        self.reveals.retain(|&(id, delay)| {
            let t = ((self.age - delay) / 0.28).clamp(0., 1.);
            let remaining = (1. - t).powi(3);
            let w = tree.widget_mut(id);
            w.opacity = 1. - remaining;
            w.transform.translation[1] = 22. * remaining;
            t < 1.
        });
        moving
    }
}

pub(super) fn plate(
    cx: &mut Cx<'_>,
    root: WidgetId,
    d: &EndOfGame,
    i: usize,
    j: usize,
    entrance: &mut Entrance,
    plates: &mut Vec<Plate>,
) -> Option<WidgetId> {
    let c = panel(cx, "CanvasPanel", "DuelCard");
    wd(cx, c).transform.shear = LEAN;
    place(cx, root, c, [LEFT[j], TOP, WIDTH, HEIGHT]);
    entrance.banner(cx, c, j);
    let mut player = d.player(i);
    if player.info.bot {
        player.username.clear();
    }
    let plate = nameplate(cx, c, [WIDTH / 2., ART + 8.], PLATE_WIDTH * WIDTH / super::WIDTH);
    plates.push((plate, named(cx, player), i));
    card_toast(d, i).then(|| toast_square(cx, c))
}

fn better(values: [f64; 2], lower: bool) -> Option<usize> {
    if values[0] == values[1] { None } else { Some(usize::from((values[0] < values[1]) != lower)) }
}

pub(super) fn comparison(
    cx: &mut Cx<'_>,
    root: WidgetId,
    d: &EndOfGame,
    order: &[usize],
    page: WidgetId,
    entrance: &mut Entrance,
    awards: &[Option<crate::results::awards::Award>],
) -> Option<WidgetId> {
    let ids = [order[0], order[1]];
    let colors = ids.map(|i| team(cx, d, i));
    // Deviation: a duel's headline is the port's "YOU WIN!" / "YOU LOSE" in place of the build's MR_NAME_RESULT
    // "{Name} WINS" (Local Play and spectators keep the build's line).
    let headline = if !d.spectator && !d.local_play {
        let title = panel(cx, "CanvasPanel", "DuelResult");
        place(cx, root, title, [595., 10., 730., 96.]);
        let won = ids[0] == d.me;
        let color = crate::menu::widgets::common::color_for_index(cx, i32::from(!won));
        let line = if won { words::DUEL_WON } else { words::DUEL_LOST };
        let id = label(cx, title, [0., 0., 730., 96.], line, 68., color);
        entrance.reveal(cx, title, 0.22);
        Some(id)
    } else {
        None
    };
    if let Some(reason) = d.duel_tiebreak {
        use crate::results::DuelTiebreak;
        let message = match reason {
            DuelTiebreak::LowerDamage => words::DUEL_DAMAGE,
            DuelTiebreak::TeamOrder => words::DUEL_ORDER,
        };
        let note = panel(cx, "CanvasPanel", "DuelTiebreak");
        place(cx, root, note, [595., 101., 730., 44.]);
        label(cx, note, [0., 0., 730., 44.], message, 27., GOLD);
        entrance.reveal(cx, note, 0.36);
    }
    let data = ids.map(|i| {
        let p = d.players[i];
        [
            f64::from(p.ring_outs),
            f64::from(p.falls),
            f64::from(p.damage_dealt).round(),
            f64::from(p.dodges),
            f64::from(p.off_platform_ring_outs),
        ]
    });
    let titles = [
        cx.view.game_text(TEXT_KOS).to_owned(),
        words::FALLS.into(),
        cx.view.game_text(TEXT_DAMAGE).to_owned(),
        words::EXTRA_STATS[0].into(),
        words::EXTRA_STATS[1].into(),
    ];
    let head = panel(cx, "CanvasPanel", "DuelSummary");
    place(cx, page, head, [682., 147., 600., 64.]);
    entrance.reveal(cx, head, 0.49);
    label(cx, head, [0., 0., 600., 64.], words::DUEL_STATS, 34., WHITE);
    let summary = panel(cx, "CanvasPanel", "DuelTotals");
    wd(cx, summary).transform.shear = LEAN;
    place(cx, page, summary, [660., 228., 600., 660.]);
    for (k, title) in titles.iter().enumerate() {
        let row = panel(cx, "CanvasPanel", "ComparisonRow");
        place(cx, summary, row, [0., k as f64 * 105., 600., 100.]);
        entrance.reveal(cx, row, 0.59 + 0.078 * k as f64);
        image(cx, row, [0., 0., 600., 100.], None, alpha(col(PANEL), 0.8));
        label(cx, row, [174., 0., 252., 100.], title, 27., WHITE);
        let values = data.map(|v| v[k]);
        let best = better(values, k == 1);
        for (j, v) in values.iter().enumerate() {
            let x = 14. + j as f64 * 448.;
            if best == Some(j) {
                stat_tile(cx, row, [x, 8., 124., 84.], colors[j]);
            }
            stat_value(cx, row, [x, 0., 124., 100.], &v.to_string(), 51.);
        }
    }
    for (j, i) in ids.into_iter().enumerate() {
        let Some(award) = awards[i] else { continue };
        let a = panel(cx, "CanvasPanel", "DuelHighlight");
        place(cx, summary, a, [j as f64 * 306., 548., 294., 112.]);
        entrance.reveal(cx, a, 1.08);
        image(cx, a, [0., 0., 294., 112.], None, alpha(col(PANEL), 0.8));
        image(cx, a, [0., 0., 294., 4.], None, colors[j]);
        highlights::draw(cx, a, award, [0., 0., 294., 112.]);
    }
    headline
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_displayed_values_and_reverse_falls() {
        assert_eq!(better([0., 1.], true), Some(0));
        assert_eq!(better([2., 1.], true), Some(1));
        assert_eq!(better([2., 1.], false), Some(0));
        assert_eq!(better([1., 2.], false), Some(1));
        assert_eq!(better([2., 2.], false), None);
        assert_eq!(better([0., 0.], true), None);
    }
}
