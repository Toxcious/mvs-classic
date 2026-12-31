//! (the port's own) The leaderboards news page's picture: three fighters on a winners' podium, the beta's full
//! portraits on steps of the port's own, over the page's galaxy.

use crate::bundle::Rgba;
use crate::menu::controller::Cx;
use crate::menu::screens::stage_select::tree::{FACE_NAME, col, panel, picture, text};
use crate::menu::widgets::controls::wd;
use crate::slate::{HAlign, Margin, VAlign, Vis, WidgetId};

/// The page's background: the beta's guild dungeon galaxy, bright at its foot on the left and dark under the text.
pub const GALAXY: &str = "/Game/Panda_Main/UI/GuildDungeon/DungeonBackground/GuildDungeonBG_01.GuildDungeonBG_01";

/// One place on the podium, in the page's units (2560 by 1440).
struct Step {
    place: &'static str,
    /// The step's middle and its top, and its width.
    at: [f64; 2],
    width: f64,
    color: u32,
    /// The fighter's portrait, its side, and where on it the feet stand (0 to 1).
    portrait: &'static str,
    side: f64,
    feet: [f64; 2],
}

/// The dark that rises up a step's face from its foot: a white gradient of the beta's, tinted.
const SHADE: &str = "/Game/Panda_Main/UI/Credits/ui_grad_up.ui_grad_up";
const SHADE_COLOR: Rgba = [0.004, 0.006, 0.03, 0.85];
/// The steps go down past the page's band.
const STEP_FOOT: f64 = 1440.0;
/// The lip on a step: its height, and how far it stands out on each side.
const LIP: [f64; 2] = [26.0, 10.0];

/// Back to front: the winner stands before the others.
const STEPS: [Step; 3] = [
    Step {
        place: "2",
        at: [310.0, 1010.0],
        width: 360.0,
        color: 0x8fa3c4,
        portrait: "/Game/Panda_Main/Characters/WonderWomanV2/UI/FullPortrait_WW.FullPortrait_WW",
        side: 720.0,
        feet: [0.64, 0.965],
    },
    Step {
        place: "3",
        at: [1085.0, 1075.0],
        width: 330.0,
        color: 0xb8693a,
        portrait: "/Game/Panda_Main/Characters/BugsBunnyV2/UI/FullPortrait_Bugs.FullPortrait_Bugs",
        side: 720.0,
        feet: [0.45, 0.92],
    },
    Step {
        place: "1",
        at: [705.0, 900.0],
        width: 430.0,
        color: 0xf5b01c,
        portrait: "/Game/Panda_Main/Characters/Finn/UI/FullPortrait_Finn.FullPortrait_Finn",
        side: 730.0,
        feet: [0.52, 0.945],
    },
];

fn shade(c: u32, k: f64) -> Rgba {
    let [r, g, b, a] = col(c);
    [r * k, g * k, b * k, a]
}

fn place(cx: &mut Cx<'_>, canvas: WidgetId, w: WidgetId, [l, t, r, b]: [f64; 4]) {
    let x = wd(cx, w);
    x.anchors = [0.0; 4];
    x.align = [0.0; 2];
    x.auto_size = false;
    x.offsets = Margin { l, t, r, b };
    cx.view.tree_mut().add(canvas, w);
}

/// The podium, to put in the page's root over its background.
pub fn podium(cx: &mut Cx<'_>) -> WidgetId {
    let canvas = panel(cx, "CanvasPanel", "NewsPodium");
    let x = wd(cx, canvas);
    (x.h_align, x.v_align, x.vis) = (HAlign::Fill, VAlign::Fill, Vis::HitTestInvisible);
    for s in &STEPS {
        let [x, y] = s.at;
        let left = x - s.width / 2.0;
        cx.view.load_texture(SHADE);
        let mut block = |rect: [f64; 4], k: f64| {
            let w = picture(cx, "PodiumStep", None, [rect[2], rect[3]], shade(s.color, k));
            place(cx, canvas, w, rect);
        };
        block([left, y, s.width, STEP_FOOT - y], 0.55);
        block([left, y + LIP[0], s.width, 0.5 * LIP[0]], 0.25);
        block([left - LIP[1], y, s.width + 2.0 * LIP[1], LIP[0]], 1.0);
        let w = picture(cx, "PodiumShade", Some(SHADE), [s.width, STEP_FOOT - y], SHADE_COLOR);
        place(cx, canvas, w, [left, y + 1.5 * LIP[0], s.width, STEP_FOOT - y - 1.5 * LIP[0]]);
        let n = text(cx, "PodiumPlace", s.place, FACE_NAME, 145.0, 0.0, shade(s.color, 1.35));
        place(cx, canvas, n, [x, y + 38.0, 0.0, 0.0]);
        let w = wd(cx, n);
        (w.align, w.auto_size) = ([0.5, 0.0], true);
    }
    for s in &STEPS {
        cx.view.load_texture(s.portrait);
        let w = picture(cx, "PodiumFighter", Some(s.portrait), [s.side; 2], [1.0; 4]);
        // (the feet a little in on the lip)
        let y = s.at[1] + 0.4 * LIP[0];
        place(cx, canvas, w, [s.at[0] - s.feet[0] * s.side, y - s.feet[1] * s.side, s.side, s.side]);
    }
    canvas
}
