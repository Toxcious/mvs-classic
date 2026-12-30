//! The lineup heading shared by watchers and players in matches too large for the 3D face-off.
//! Measurements are in a 1600 by 900 layout, fitted to the pre-match canvas.

use crate::bundle::Rgba;
use crate::menu::controller::Cx;
use crate::menu::custom_text::large;
use crate::menu::lineup::Player;
use crate::menu::screens::stage_select::tree::{FACE, FACE_NAME, col, flat, panel, pt, text};
use crate::menu::widgets::controls::wd;
use crate::slate::{HAlign, Margin, StretchDir, Vis, WidgetId};

pub(crate) const SCALE: f64 = 1.6;
const GOLD: u32 = 0xffda25;
const WHITE: u32 = 0xf8fff8;

pub(crate) struct Labels<'a> {
    pub spectator: bool,
    pub mode: &'a str,
    pub stage: &'a str,
    pub map: &'a str,
}

#[derive(Debug)]
pub(crate) struct Header {
    pub(super) root: WidgetId,
    left: WidgetId,
    mode: WidgetId,
    shape: WidgetId,
    stage: WidgetId,
    map: WidgetId,
    title: WidgetId,
    tally: WidgetId,
    progress: WidgetId,
    pips: Vec<(WidgetId, WidgetId)>,
}

pub(crate) fn place(cx: &mut Cx<'_>, parent: WidgetId, child: WidgetId, rect: [f64; 4]) {
    let w = wd(cx, child);
    w.anchors = [0.; 4];
    w.align = [0.; 2];
    w.auto_size = false;
    rect_on_canvas(cx, child, rect);
    cx.view.tree_mut().add(parent, child);
}

fn rect_on_canvas(cx: &mut Cx<'_>, child: WidgetId, rect: [f64; 4]) {
    let [l, t, r, b] = rect.map(|v| SCALE * v);
    wd(cx, child).offsets = Margin { l, t, r, b };
}

/// A single line. Long player names and translated stage names shrink inside their own column.
pub(crate) fn line(
    cx: &mut Cx<'_>,
    parent: WidgetId,
    rect: [f64; 4],
    s: &str,
    size: f64,
    color: Rgba,
    align: HAlign,
) -> WidgetId {
    let fit = panel(cx, "ScaleBox", "LineupLineSize");
    wd(cx, fit).stretch_dir = StretchDir::DownOnly;
    place(cx, parent, fit, rect);
    let id = text(cx, "LineupLine", s, FACE, size * SCALE, 0., color);
    let w = wd(cx, id);
    w.h_align = align;
    w.upper = false;
    w.shadow_color = col(0x080f2b);
    w.shadow_offset = [0., 3. * SCALE];
    cx.view.tree_mut().add(fit, id);
    id
}

fn resize(cx: &mut Cx<'_>, label: WidgetId, rect: [f64; 4]) {
    let fit = cx.view.tree().widget(label).parent.expect("a lineup line has a ScaleBox");
    rect_on_canvas(cx, fit, rect);
}

fn mark(cx: &mut Cx<'_>, parent: WidgetId, rect: [f64; 4], tint: u32) -> WidgetId {
    let w = flat(cx, "LineupMark", [1.; 2], col(tint));
    place(cx, parent, w, rect);
    w
}

/// Folded corners and a central diamond in the spectator's eye.
fn eye(cx: &mut Cx<'_>, parent: WidgetId) {
    for sign in [-1., 1.] {
        let middle = mark(cx, parent, [58., 50. + sign * 9., 14., 4.], GOLD);
        wd(cx, middle).transform.shear = [-5., 0.];
        for side in [-1., 1.] {
            let w = mark(cx, parent, [57. + 11. * side, 50. + 4.5 * sign, 16., 4.], GOLD);
            wd(cx, w).transform.angle = -40. * side * sign;
        }
    }
    let iris = mark(cx, parent, [61., 48., 8., 8.], GOLD);
    wd(cx, iris).transform.angle = 45.;
}

impl Header {
    pub(crate) fn new(cx: &mut Cx<'_>, board: WidgetId, labels: Labels<'_>, players: &[Player], ffa: bool) -> Self {
        let root = panel(cx, "CanvasPanel", "LineupHeading");
        wd(cx, root).vis = Vis::HitTestInvisible;
        place(cx, board, root, [0., 0., 1600., 145.]);
        let left = panel(cx, "CanvasPanel", "LineupMode");
        place(cx, root, left, [0., 0., 420., 110.]);
        let mut sides = Vec::new();
        for p in players {
            if !sides.contains(&p.team) {
                sides.push(p.team);
            }
        }
        let shape = if ffa {
            // UI_PM_ModeLabel's FFAText.
            cx.view.game_text("0ABB0A3F43B89BD6A9FB1E8029AF6935").to_uppercase()
        } else if let [a, b] = sides.as_slice() {
            let count = |team| players.iter().filter(|p| p.team == team).count();
            large::versus(count(*a), count(*b))
        } else {
            large::teams(sides.len())
        };
        let (x, caption) = if labels.spectator {
            eye(cx, left);
            (92., large::spectating(&shape))
        } else {
            (47., shape)
        };
        let mode = line(cx, left, [x, 34., 340., 36.], labels.mode, 27., col(GOLD), HAlign::Left);
        wd(cx, mode).upper = true;
        let shape = line(cx, left, [47., 67., 350., 32.], &caption, 22., col(WHITE), HAlign::Left);
        let stage = line(cx, root, [1200., 33., 353., 30.], "", 20., col(GOLD), HAlign::Right);
        let map = line(cx, root, [1200., 62., 353., 40.], "", 28., col(WHITE), HAlign::Right);
        wd(cx, map).typeface = Some(FACE_NAME.into());
        wd(cx, map).upper = true;
        let title = line(cx, root, [410., 20., 780., 72.], "", 56., col(WHITE), HAlign::Center);
        wd(cx, title).upper = true;
        wd(cx, title).shadow_offset = [0., 5. * SCALE];

        let tally = panel(cx, "HorizontalBox", "LineupProgress");
        let w = wd(cx, tally);
        w.anchors = [0.; 4];
        w.align = [0.5, 0.5];
        w.auto_size = true;
        w.offsets = Margin { l: 800. * SCALE, t: 109. * SCALE, ..Margin::default() };
        w.vis = Vis::Collapsed;
        cx.view.tree_mut().add(root, tally);
        let mut pips = Vec::with_capacity(players.len());
        for _ in players {
            let size = panel(cx, "SizeBox", "LineupPipSize");
            let w = wd(cx, size);
            w.w_override = 13. * SCALE;
            w.h_override = 13. * SCALE;
            w.pad.r = 7. * SCALE;
            w.transform.shear = [-10., 0.];
            let canvas = panel(cx, "CanvasPanel", "LineupPip");
            wd(cx, canvas).h_align = HAlign::Fill;
            wd(cx, canvas).v_align = crate::slate::VAlign::Fill;
            cx.view.tree_mut().add(size, canvas);
            cx.view.tree_mut().add(tally, size);
            let edge = mark(cx, canvas, [0., 0., 13., 13.], 0xa9d2dc);
            let fill = mark(cx, canvas, [2., 2., 9., 9.], 0x101c38);
            pips.push((edge, fill));
        }
        let progress = text(cx, "LineupCount", "", FACE, 23. * SCALE, 0., col(WHITE));
        wd(cx, progress).upper = false;
        wd(cx, progress).pad.l = 8. * SCALE;
        cx.view.tree_mut().add(tally, progress);
        let header = Self { root, left, mode, shape, stage, map, title, tally, progress, pips };
        header.stage(cx, labels.stage, labels.map);
        header
    }

    pub(crate) fn stage(&self, cx: &mut Cx<'_>, stage: &str, map: &str) {
        wd(cx, self.stage).text = if map.is_empty() { String::new() } else { stage.to_owned() };
        wd(cx, self.map).text = map.to_owned();
    }

    pub(crate) fn title(&self, cx: &mut Cx<'_>, title: &str, compact: bool) {
        wd(cx, self.title).text = title.to_owned();
        let (x, center, width, size, right) =
            if compact { (495., 1055., 500., 46., 253.) } else { (0., 800., 780., 56., 353.) };
        wd(cx, self.title).font_size = pt(size * SCALE);
        wd(cx, self.left).transform.translation = [x * SCALE, 0.];
        let left_width = if compact { 245. } else { 350. };
        let mode = cx.view.tree().widget(self.mode).parent.expect("the mode's ScaleBox");
        wd(cx, mode).offsets.r = left_width * SCALE;
        resize(cx, self.shape, [47., 67., left_width, 32.]);
        resize(cx, self.title, [center - width / 2., 20., width, 72.]);
        resize(cx, self.stage, [1553. - right, 33., right, 30.]);
        resize(cx, self.map, [1553. - right, 62., right, 40.]);
        wd(cx, self.tally).offsets.l = center * SCALE;
    }

    pub(crate) fn progress(&self, cx: &mut Cx<'_>, locked: usize, perks: bool) {
        wd(cx, self.tally).vis = Vis::HitTestInvisible;
        for (i, &(edge, fill)) in self.pips.iter().enumerate() {
            wd(cx, edge).color = col(if i < locked { GOLD } else { 0xa9d2dc });
            wd(cx, fill).vis = if i < locked { Vis::Collapsed } else { Vis::HitTestInvisible };
        }
        wd(cx, self.progress).text = large::progress(locked, self.pips.len(), perks);
    }

    pub(crate) fn hide_progress(&self, cx: &mut Cx<'_>) {
        wd(cx, self.tally).vis = Vis::Collapsed;
    }
}
