//! Two full-height winner and loser banners around a shared stat comparison.
use super::*;
use crate::slate::Vis;
use mvs_render::menuscene::podium::duel_slide;

pub(super) const LEFT: [f64; 2] = [64., 1280.];
pub(super) const WIDTH: f64 = 576.;
pub(super) const HEIGHT: f64 = 779.;
pub(super) const ART: f64 = 711.;
pub(super) fn lean(side: usize) -> [f64; 2] {
    [if side == 0 { -1.9 } else { 1.9 }, 0.]
}

#[derive(Default, Debug)]
pub(crate) struct Entrance {
    pub(in super::super) pad_hint: bool,
    pub(super) shortcuts: Vec<[WidgetId; 2]>,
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
        for &[key, button] in &self.shortcuts {
            let tree = screen.view.tree_mut();
            tree.widget_mut(key).vis = if pad { Vis::Collapsed } else { Vis::HitTestInvisible };
            tree.widget_mut(button).vis = if pad { Vis::HitTestInvisible } else { Vis::Collapsed };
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
) -> Option<WidgetId> {
    let c = panel(cx, "CanvasPanel", "DuelCard");
    wd(cx, c).transform.shear = lean(j);
    place(cx, root, c, [LEFT[j], TOP, WIDTH, HEIGHT]);
    entrance.banner(cx, c, j);
    let me = !d.spectator && i == d.me;
    image(cx, c, [-3., ART, WIDTH + 6., 71.], None, team(cx, d, i));
    if me {
        image(cx, c, [-3., HEIGHT - 2., WIDTH + 6., 5.], None, GOLD);
    }
    let player = d.player(i);
    let fighter = character_of(cx.view, &player.info.character);
    if let Some(t) = profile(cx.view, d, i).or_else(|| fighter.as_ref().map(|r| r.portrait.clone())) {
        image(cx, c, [0., ART, 68., 68.], Some(&t), WHITE);
    }
    let character = fighter.as_ref().map_or(&player.info.character, |f| &f.display_name);
    let name = player.info.local_name.as_deref().unwrap_or(&player.username);
    let toast = card_toast(d, i);
    let mut end = if toast { 500. } else { 560. };
    if j == 0
        && let Some(t) = cx.view.bundle.result_art.get("ui_icons_trophy_victory").cloned()
    {
        end -= 48.;
        image(cx, c, [end, ART + 14., 40., 40.], Some(&t), col(0x10254f));
    }
    let display = if name.is_empty() || player.info.bot { character } else { name };
    label(cx, c, [78., ART, end - 86., 68.], display, 37., if me { GOLD } else { WHITE });
    if !toast {
        return None;
    }
    let fit = panel(cx, "ScaleBox", "ResultToastFit");
    place(cx, c, fit, [502., ART, 68., 68.]);
    let button = MenuView::create(cx, TOAST_BUTTON);
    cx.view.tree_mut().add(fit, button);
    Some(button)
}

fn better(values: [f64; 2], lower: bool) -> Option<usize> {
    if values[0] == values[1] { None } else { Some(usize::from((values[0] < values[1]) != lower)) }
}

pub(super) fn comparison(
    cx: &mut Cx<'_>,
    root: WidgetId,
    d: &EndOfGame,
    order: &[usize],
    pages: &mut Vec<[WidgetId; 2]>,
    entrance: &mut Entrance,
) -> Option<WidgetId> {
    let ids = [order[0], order[1]];
    let colors = ids.map(|i| team(cx, d, i));
    // Deviation: a duel's headline is the port's "YOU WIN!" / "YOU LOSE" in place of the build's MR_NAME_RESULT
    // "{Name} WINS" (Local Play and spectators keep the build's line).
    let headline = if !d.spectator && !d.local_play {
        let title = panel(cx, "CanvasPanel", "DuelResult");
        place(cx, root, title, [595., 10., 730., 96.]);
        let id = label(
            cx,
            title,
            [0., 0., 730., 96.],
            if ids[0] == d.me { words::DUEL_WON } else { words::DUEL_LOST },
            68.,
            WHITE,
        );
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
    place(cx, root, head, [688., 171., 544., 73.]);
    entrance.reveal(cx, head, 0.49);
    for (j, color) in colors.into_iter().enumerate() {
        image(cx, head, [j as f64 * 275., 68., 269., 5.], None, color);
    }
    let headings = [words::DUEL_STATS, words::DUEL_MORE].map(|s| {
        let row = panel(cx, "CanvasPanel", "ComparisonTitle");
        place(cx, head, row, [0., 0., 544., 64.]);
        label(cx, row, [0., 0., 544., 64.], s, 35., WHITE);
        row
    });
    wd(cx, headings[1]).vis = Vis::Hidden;
    pages.push(headings);
    let summary = panel(cx, "CanvasPanel", "DuelTotals");
    let details = panel(cx, "CanvasPanel", "DuelDetails");
    for page in [summary, details] {
        place(cx, root, page, [688., 244., 544., 645.]);
    }
    wd(cx, details).vis = Vis::Hidden;
    pages.push([summary, details]);
    for (k, title) in titles.iter().enumerate() {
        let row = panel(cx, "CanvasPanel", "ComparisonRow");
        place(cx, summary, row, [0., k as f64 * 101., 544., 100.]);
        entrance.reveal(cx, row, 0.59 + 0.078 * k as f64);
        image(cx, row, [0., 0., 544., 100.], None, col(if k % 2 == 0 { 0x0e1831 } else { 0x192644 }));
        label(cx, row, [146., 0., 252., 100.], title, 27., WHITE);
        let values = data.map(|v| v[k]);
        let best = better(values, k == 1);
        for (j, v) in values.iter().enumerate() {
            let x = 9. + j as f64 * 402.;
            label(cx, row, [x, 0., 124., 100.], &v.to_string(), 51., if best == Some(j) { GOLD } else { WHITE });
        }
    }
    for (j, i) in ids.into_iter().enumerate() {
        let (award, badge) = highlight(d, i);
        if award.is_empty() {
            continue;
        }
        let a = panel(cx, "CanvasPanel", "DuelHighlight");
        place(cx, summary, a, [j as f64 * 279., 527., 265., 103.]);
        entrance.reveal(cx, a, 1.08);
        image(cx, a, [0., 0., 265., 103.], None, col(0x111d39));
        image(cx, a, [0., 0., 265., 4.], None, colors[j]);
        if let Some(t) = cx.view.bundle.result_art.get(badge).cloned() {
            image(cx, a, [11., 27., 50., 50.], Some(&t), WHITE);
        }
        label(cx, a, [65., 4., 188., 98.], &award, 25., WHITE);
    }
    let rows = ids.map(|i| detail_values(d, i));
    for (k, title) in words::DETAIL_ROWS.iter().enumerate() {
        let row = panel(cx, "CanvasPanel", "DetailRow");
        let y = k as f64 * 70. + if k >= 5 { 10. } else { 0. };
        place(cx, details, row, [0., y, 544., 69.]);
        image(cx, row, [0., 0., 544., 69.], None, col(if k % 2 == 0 { 0x0e1831 } else { 0x192644 }));
        label(cx, row, [120., 0., 304., 69.], title, 27., WHITE);
        let pair = rows.map(|v| v[k]);
        let missing = missing(d, k);
        let best = if missing || k >= 6 { None } else { better(pair, k == 5) };
        for (j, value) in pair.into_iter().enumerate() {
            let x = 5. + j as f64 * 424.;
            let text = if missing { "–".to_owned() } else { value.to_string() };
            label(cx, row, [x, 0., 110., 69.], &text, 39., if best == Some(j) { GOLD } else { WHITE });
        }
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
