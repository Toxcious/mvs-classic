//! Waves results. The left panel carries the fighter and the right keeps the score and retry together.

use std::{any::Any, sync::Arc};

use serde_json::json;

use super::{WavesResult, best_value, play_again, tally, variant_name};
use crate::bundle::Rgba;
use crate::element::MeshVertex;
use crate::menu::controller::{Controller, Cx, Handler};
use crate::menu::custom_text::{self as words, waves as labels};
use crate::menu::lineup::fighter_art;
use crate::menu::manager::{Manager, Modal};
use crate::menu::screens::stage_select::tree::{FACE, FACE_NAME, alpha, col, panel, picture, pt, text};
use crate::menu::view::MenuView;
use crate::menu::widgets::common::ModalBase;
use crate::menu::widgets::controls::buttons::{ButtonMain, ButtonSecondary};
use crate::menu::widgets::controls::interactor::{batch_set_context, set_focused};
use crate::menu::widgets::controls::wd;
use crate::menu::widgets::match_options::WAVES_INSTRUCTIONS;
use crate::menu::widgets::modals::show_modal_generic;
use crate::slate::{HAlign, Margin, StretchDir, VAlign, WidgetId};

pub(crate) const CLASS: &str = "WavesResult";
pub(crate) const MODAL: &str = "wavesResult";
const AGAIN: u32 = 1;
const BACK: u32 = 2;
const SUBMIT: u32 = 3;
const WHITE: Rgba = [1.; 4];
const GOLD: u32 = 0xffdc25;
type Rect = [f64; 4];

#[derive(Default, Debug)]
struct Page {
    base: ModalBase,
    buttons: Vec<WidgetId>,
    field: WidgetId,
    viewport: [f64; 2],
    action: Option<u32>,
}

pub(crate) fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
    Box::<Page>::default()
}

impl Controller for Page {
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        let Some(run) = cx.view.session.waves.last.take() else { return };
        let root = canvas(cx);
        self.field = background(cx, root);
        self.resize(cx);
        let skin =
            cx.view.session.waves.pick.as_ref().filter(|p| p.character == run.character).map(|p| p.skin.as_str());
        let (fighter, tex) =
            fighter_art(cx.view, &run.character, skin).unwrap_or_else(|| (run.character.clone(), String::new()));
        runner(cx, root, &fighter, &tex);
        score(cx, root, &run, &fighter);
        // A run launched directly from the command line can have no saved pick to retry.
        let waves = &cx.view.session.waves;
        let retry = waves.pick.is_some() && waves.variant.is_some();
        if retry {
            self.buttons.push(button(cx, root, AGAIN, [1118., 681., 306., 62.]));
        }
        let x = if retry { 877. } else { 1042. };
        self.buttons.push(button(cx, root, BACK, [x, 681., 215., 62.]));
    }

    fn as_modal(&mut self) -> Option<&mut dyn Modal> {
        Some(self)
    }

    fn tick(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        self.resize(cx);
    }

    fn navigation_start(&mut self, _cx: &mut Cx<'_>, _id: u32) -> Option<WidgetId> {
        self.buttons.first().copied()
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        // Moving the mouse off a button clears focus. Give the first keyboard submit
        // a target before the manager dispatches it, leaving a stick pointer alone.
        if id == SUBMIT
            && arg.downcast_ref::<i32>() == Some(&0)
            && !cx.view.manager.cursor_mode[0]
            && cx.view.manager.get_currently_focused(0).is_none()
            && let Some(&first) = self.buttons.first()
            && Manager::is_in_current_context(cx, first, false, 0)
        {
            Manager::set_focused(cx, first);
        }
        // Finish dispatching the button click before removing its interactor.
        if self.action.is_none() && matches!(id, AGAIN | BACK) {
            self.action = Some(id);
            cx.view.delay(0., Handler { owner: cx.w, id });
        }
    }

    fn resume(&mut self, cx: &mut Cx<'_>, _id: u32) {
        Manager::dismiss_modal(cx, MODAL);
    }

    fn destruct(&mut self, cx: &mut Cx<'_>) {
        cx.view.manager.on_submit.remove_owner(cx.w);
        cx.view.manager.navigation_start.remove(&self.base.context);
        cx.view.set_covering(cx.w, false);
    }
}

impl Modal for Page {
    fn pre_show(&mut self, cx: &mut Cx<'_>, id: &str) {
        self.base.pre_show(cx, id);
    }

    fn post_show(&mut self, cx: &mut Cx<'_>, _instructions: &str, _extra: &str) {
        let Some(&first) = self.buttons.first() else {
            Manager::dismiss_modal(cx, MODAL);
            return;
        };
        cx.view.set_covering(cx.w, true);
        cx.view.manager.on_submit.add(Handler { owner: cx.w, id: SUBMIT });
        let ctx = cx.view.manager.new_guid();
        batch_set_context(cx, &self.buttons, &ctx);
        cx.view.manager.navigation_start.insert(ctx.clone(), Handler { owner: cx.w, id: 0 });
        self.base.context = ctx;
        set_focused(cx, first, false);
    }

    fn get_modal_context(&self) -> String {
        self.base.get_modal_context()
    }

    fn request_dismiss(&mut self, cx: &mut Cx<'_>, _reason: &str, from_cancel: bool) {
        if from_cancel && self.action.is_none() {
            self.action = Some(BACK);
        }
        Manager::dismiss_modal(cx, MODAL);
    }

    fn pre_dismiss(&mut self, cx: &mut Cx<'_>) {
        self.base.pre_dismiss(cx);
    }

    fn post_dismiss(&mut self, cx: &mut Cx<'_>) {
        match self.action.take() {
            Some(AGAIN) if play_again(cx) => {}
            Some(AGAIN | BACK) => {
                show_modal_generic(cx, true, "WBP_MatchOptions", "matchoptions", WAVES_INSTRUCTIONS);
            }
            _ => {}
        }
    }
}

fn place(cx: &mut Cx<'_>, parent: WidgetId, child: WidgetId, [l, t, r, b]: Rect) {
    let w = wd(cx, child);
    w.anchors = [0.; 4];
    w.align = [0.; 2];
    w.auto_size = false;
    w.offsets = Margin { l, t, r, b };
    cx.view.tree_mut().add(parent, child);
}

fn canvas(cx: &mut Cx<'_>) -> WidgetId {
    let root = cx.w;
    // On wide and tall displays cover the Home scene even outside the fitted stage.
    let fill = picture(cx, "WavesBackdrop", None, [1.; 2], col(0x0c1937));
    let w = wd(cx, fill);
    w.anchors = [0., 0., 1., 1.];
    w.offsets = Margin::default();
    cx.view.tree_mut().add(root, fill);
    let fit = panel(cx, "ScaleBox", "WavesFit");
    let w = wd(cx, fit);
    w.anchors = [0., 0., 1., 1.];
    w.offsets = Margin::default();
    cx.view.tree_mut().add(root, fit);
    let frame = panel(cx, "SizeBox", "WavesFrame");
    let w = wd(cx, frame);
    w.w_override = 1600.;
    w.h_override = 900.;
    w.h_align = HAlign::Center;
    cx.view.tree_mut().add(fit, frame);
    let page = panel(cx, "CanvasPanel", "WavesPage");
    let w = wd(cx, page);
    w.h_align = HAlign::Fill;
    w.v_align = VAlign::Fill;
    w.clip = true;
    cx.view.tree_mut().add(frame, page);
    page
}

fn art(cx: &mut Cx<'_>, root: WidgetId, r: Rect, tex: Option<&str>, tint: Rgba) -> WidgetId {
    if let Some(t) = tex {
        cx.view.load_texture(t);
    }
    let image = picture(cx, "WavesArt", tex, [r[2], r[3]], tint);
    place(cx, root, image, r);
    image
}

/// The same fit centers a complete line and makes long names and records shrink together.
fn line(cx: &mut Cx<'_>, root: WidgetId, rect: Rect) -> WidgetId {
    let fit = panel(cx, "ScaleBox", "WavesLineFit");
    wd(cx, fit).stretch_dir = StretchDir::DownOnly;
    place(cx, root, fit, rect);
    let row = panel(cx, "HorizontalBox", "WavesLine");
    wd(cx, row).h_align = HAlign::Center;
    cx.view.tree_mut().add(fit, row);
    row
}

fn label(cx: &mut Cx<'_>, row: WidgetId, s: &str, size: f64, color: Rgba) -> WidgetId {
    let id = text(cx, "WavesLabel", s, FACE, size, 0., color);
    let w = wd(cx, id);
    w.shadow_color = col(0x0c1937);
    w.shadow_offset = [0., 4.];
    cx.view.tree_mut().add(row, id);
    id
}

fn outline(cx: &mut Cx<'_>, id: WidgetId) {
    let w = wd(cx, id);
    w.outline = 4.;
    w.outline_color = col(0x081635);
    w.shadow_offset = [0.; 2];
}

fn background(cx: &mut Cx<'_>, root: WidgetId) -> WidgetId {
    let tex = cx
        .view
        .session
        .waves
        .stage
        .as_deref()
        .and_then(|name| cx.view.map(name))
        .map(|m| m.data.texture)
        .filter(|s| !s.is_empty());
    let tex = tex.as_deref().unwrap_or("MapBG_TreeFort");
    let [tw, th] = cx.view.bundle.textures.get(tex).map_or([1., 1.], |t| [f64::from(t.w), f64::from(t.h)]);
    let scale = (1600. / tw.max(1.)).max(900. / th.max(1.));
    let (w, h) = (tw * scale, th * scale);
    art(cx, root, [(1600. - w) / 2., (900. - h) / 2., w, h], Some(tex), WHITE);
    let field = art(cx, root, [0., 0., 1600., 900.], None, WHITE);
    let dots = art(cx, root, [-1060., 402., 1650., 399.], Some("halftone_jagged"), alpha(WHITE, 0.19));
    wd(cx, dots).transform.angle = -6.;
    field
}

impl Page {
    /// Mesh vertices use physical pixels. Rebuild only when the centered canvas moves.
    fn resize(&mut self, cx: &mut Cx<'_>) {
        let [w, h] = cx.view.viewport_pixels();
        if self.viewport == [w, h] {
            return;
        }
        self.viewport = [w, h];
        let k = (w / 1600.).min(h / 900.);
        let vertex = |[x, y]: [f64; 2], color| MeshVertex {
            pos: [w / 2. + (x - 800.) * k, h / 2. + (y - 450.) * k],
            color,
            ..Default::default()
        };
        let mut quads = Vec::new();
        // Fade the stage underneath the tally, keeping a little more detail at the zigzag edge.
        let mut band = |x: f64, next: f64, a: Rgba, b: Rgba, top: f64, bottom: f64| {
            quads.push([
                vertex([x, top], a),
                vertex([next, top], b),
                vertex([x, bottom], a),
                vertex([next, bottom], b),
            ]);
        };
        let navy = col(0x0c1937);
        band(0., 1000., alpha(navy, 0.45), alpha(navy, 0.97), 0., 900.);
        band(1000., 1600., alpha(navy, 0.97), alpha(navy, 0.94), 0., 900.);
        let ink = col(0x112040);
        band(745., 980., alpha(ink, 0.), ink, 320., 466.);
        band(980., 1340., ink, ink, 320., 466.);
        band(1340., 1570., ink, alpha(ink, 0.), 320., 466.);
        // The contour and its rays share the same centre and endpoints.
        let centre = [523., 444.];
        let edge = [[0., 0.], [752., 0.], [640., 360.], [752., 342.], [496., 900.], [0., 900.], [0., 0.]];
        for (pair, steps) in edge.windows(2).zip([6, 3, 1, 5, 4, 8]) {
            let at = |t: f64| std::array::from_fn(|i| pair[0][i] + t * (pair[1][i] - pair[0][i]));
            let bright = col(0x069bf8);
            let tint = |[x, y]: [f64; 2]| {
                let t = ((x + y * 0.52) / 820.).clamp(0., 1.);
                let dark = col(0x183d95);
                std::array::from_fn(|i| dark[i] + (bright[i] - dark[i]) * t)
            };
            let mid = vertex(centre, bright);
            quads.push([mid, mid, vertex(pair[0], tint(pair[0])), vertex(pair[1], tint(pair[1]))]);
            let white = alpha(WHITE, 0.085);
            let mid = vertex(centre, white);
            for j in 0..steps {
                let t = f64::from(j) / f64::from(steps);
                quads.push([mid, mid, vertex(at(t), white), vertex(at(t + 0.14 / f64::from(steps)), white)]);
            }
        }
        wd(cx, self.field).mesh = Some(Arc::new(quads));
    }
}

fn runner(cx: &mut Cx<'_>, root: WidgetId, name: &str, tex: &str) {
    if !tex.is_empty() {
        for (x, y, tint) in [(-28., 36., alpha(col(0x142868), 0.46)), (-19., 30., WHITE)] {
            let pose = art(cx, root, [x, y, 825., 825.], Some(tex), tint);
            wd(cx, pose).name = "Icon".into();
        }
    }
    let plate = panel(cx, "CanvasPanel", "WavesNameplate");
    wd(cx, plate).transform.angle = -3.;
    place(cx, root, plate, [153., 729., 430., 84.]);
    for (y, h, tint) in [(9., 84., alpha(col(0x0e1849), 0.4)), (0., 84., col(GOLD)), (0., 77., col(0x008ff4))] {
        let bar = art(cx, plate, [0., y, 430., h], None, tint);
        wd(cx, bar).transform.shear = [-10., 0.];
    }
    let row = line(cx, plate, [20., 2., 390., 72.]);
    let title = label(cx, row, name, 48., col(GOLD));
    outline(cx, title);
}

fn score(cx: &mut Cx<'_>, root: WidgetId, r: &WavesResult, name: &str) {
    let gold = col(GOLD);
    let mode = line(cx, root, [810., 124., 680., 58.]);
    label(cx, mode, words::WAVES_RESULT_TITLE, 31., gold);
    let variant = label(cx, mode, &format!("/   {}", variant_name(r.variant)), 31., WHITE);
    wd(cx, variant).pad.l = 18.;
    let head = line(cx, root, [790., 170., 720., 140.]);
    if r.new_record {
        let record = label(cx, head, &format!("{}!", words::WAVES_NEW_RECORD), 94., gold);
        wd(cx, record).transform.angle = -3.;
    } else {
        label(cx, head, if r.cleared { labels::CLEARED } else { labels::RUN_OVER }, 94., WHITE);
    }
    let (count, target, unit) = tally(r);
    let row = line(cx, root, [820., 302., 660., 176.]);
    let score = label(cx, row, &count, 133., gold);
    outline(cx, score);
    let digits = wd(cx, score);
    digits.typeface = Some(FACE_NAME.into());
    digits.letter_spacing = -45.;
    if let Some(goal) = target {
        let id = label(cx, row, &format!("/ {goal}"), 65., col(0xbbdaf4));
        outline(cx, id);
        let w = wd(cx, id);
        w.pad.l = 16.;
        w.transform.translation = [0., 24.];
    }
    let row = line(cx, root, [845., 465., 610., 55.]);
    label(cx, row, unit, 29., WHITE);
    let bar = art(cx, root, [873., 547., 555., 66.], None, alpha(col(0x081737), 0.75));
    wd(cx, bar).transform.shear = [-6., 0.];
    art(cx, root, [876., 547., 555., 2.], None, alpha(col(0x4ba0ba), 0.6));
    let record = line(cx, root, [888., 552., 524., 56.]);
    let trophy = picture(cx, "WavesTrophy", Some("ui_icons_trophy_victory"), [40., 40.], gold);
    wd(cx, trophy).v_align = VAlign::Center;
    cx.view.tree_mut().add(record, trophy);
    for (s, color) in [(labels::best(name), WHITE), (best_value(r), col(0x8df9f1))] {
        let id = label(cx, record, &s, 27., color);
        let w = wd(cx, id);
        w.upper = false;
        w.pad.l = 18.;
        w.shadow_offset = [0.; 2];
    }
}

fn button(cx: &mut Cx<'_>, root: WidgetId, action: u32, rect: Rect) -> WidgetId {
    let primary = action == AGAIN;
    let id = MenuView::create(cx, if primary { "UI_ButtonMain" } else { "UI_ButtonSecondary" });
    let click = Handler { owner: cx.w, id: action };
    let t = cx.view.tree_mut();
    let w = t.widget_mut(id);
    w.name = if primary { "WavesAgain" } else { "WavesBack" }.into();
    t.set_prop(id, "OverrideSize", json!({"X":rect[2], "Y":rect[3]}));
    t.set_prop(id, "FontSize", json!(pt(if primary { 31. } else { 22. })));
    if primary {
        t.set_prop(id, "ShowInputLabel", json!(false));
        cx.visit::<ButtonMain, _>(id, |b, cx| {
            b.set_label(cx, &words::WAVES_PLAY_AGAIN.to_uppercase());
            b.on_click.add(click);
        });
    } else {
        t.set_prop(id, "Show Input Label", json!(false));
        cx.visit::<ButtonSecondary, _>(id, |b, cx| {
            b.init(cx, &labels::BACK.to_uppercase());
            b.on_click.add(click);
        });
    }
    place(cx, root, id, rect);
    cx.view.tree().find_in(id, "UI_Interactor")
}
