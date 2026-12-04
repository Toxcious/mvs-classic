//! WBP_PlayOnline: the PLAY button at the bottom centre of the home screen.
//!
//! Owed to the match options' track: the cards' pictures held while the home screen is up (`matchOptionsPictures`).

use std::any::Any;
use std::sync::Arc;

use serde_json::{Value, json};

use super::controls::interactor::{batch_set_context, set_interactable};
use super::controls::{bind, find, focus_frame, prop_f64, wd};
use super::holiday_lights::{self, Bulb, Quad, Rng};
use super::modals::show_modal_generic;
use crate::element::MeshVertex;
use crate::menu::controller::{Controller, Cx};
use crate::menu::manager::Manager;
use crate::slate::{Painted, Vis, Widget};

/// PartyChange's NewModeText (@4116): FIGHT!
const FIGHT_TEXT: &str = "250CA85D4185D46D58D9FD8A24049621";

const H_FOCUS: u32 = 1;
const H_UNFOCUS: u32 = 2;
const H_CLICK: u32 = 3;
const H_CHANGE_MODE: u32 = 4;
const H_SUBMIT3: u32 = 5;

/// A Wobbler's TopLeft written before its Construct (OnInitialized @2847 / @2933): the struct variable the
/// quadrilateral reads at Construct.
fn set_wobbler_top_left(cx: &mut Cx<'_>, fc: &str, x: f64, y: f64) {
    let f = find(cx, fc);
    let q = cx.view.tree().find_in(f, "Wobbler");
    cx.view.tree_mut().set_prop(q, "TopLeft", json!({ "X": x, "Y": y }));
}

/// WBP_PlayOnline.
#[derive(Debug, Default)]
pub struct PlayOnline {
    interact_timer: f64,
    /// The PLAY! snow (`lay_winter`): the face's corners it was made for (`face_corners`), its quads and its bulbs.
    winter: Option<([f64; 7], Vec<Quad>, Vec<Bulb>)>,
}

impl PlayOnline {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(PlayOnline::default())
    }

    pub fn interactor(cx: &Cx<'_>) -> crate::slate::WidgetId {
        find(cx, "UI_Interactor")
    }

    /// SetOn @2665: WBP_QuadButton SelfHitTestInvisible either way.
    fn set_on(cx: &mut Cx<'_>) {
        let q = find(cx, "WBP_QuadButton");
        wd(cx, q).vis = Vis::SelfHitTestInvisible;
    }

    /// E1 @2331: SetOn(true); nothing when the manager has a modal `matchoptions`, else ShowModal-Generic(true,
    /// WBP_MatchOptions, "matchoptions", "") (every modal is dismissed first).
    fn clicked(cx: &mut Cx<'_>) {
        Self::set_on(cx);
        if cx.view.manager.get_modal("matchoptions").is_some() {
            return;
        }
        show_modal_generic(cx, true, "WBP_MatchOptions", "matchoptions", "");
    }

    /// @3194: nothing without CanChange (true in the class defaults; PartyChange @3984 sets it to not InParty), else as
    /// E1 but without SetOn.
    fn change_mode_clicked(cx: &mut Cx<'_>) {
        if cx.view.tree().props(cx.w).get("CanChange").and_then(Value::as_bool) == Some(false) {
            return;
        }
        if cx.view.manager.get_modal("matchoptions").is_some() {
            return;
        }
        show_modal_generic(cx, true, "WBP_MatchOptions", "matchoptions", "");
    }

    /// UpdateFWOTDTime: the first win bonus inactive (Deviation: the port has no first-win bonus, so it takes the inactive
    /// branch where the live game's capture showed it active).
    fn update_fwotd_time(cx: &mut Cx<'_>) {
        for (n, v) in [
            ("FWOTD_Strip", Vis::Collapsed),
            ("FWOTD_TextContainer", Vis::Collapsed),
            ("UI_FocusedCommon_Play", Vis::SelfHitTestInvisible),
            ("UI_FocusedCommon_PlayFWOTD", Vis::Collapsed),
        ] {
            let w = find(cx, n);
            wd(cx, w).vis = v;
        }
        Self::update_winter(cx);
    }

    /// UpdateFWOTDTime's Winter_Treatment @2550, the snow on the PLAY! button: shown while event_002 is active.
    // Deviation: the build shows it only while the first win bonus, which the port does not have, is also more than a
    // day away; the active event is the menu background the player chose. Its picture (festiversus_snow, made to lie
    // over FWOTD_Strip, which the port hides) is not drawn: `lay_winter` draws the port's own snow on the face.
    fn update_winter(cx: &mut Cx<'_>) {
        let shown = cx.prefs.ui.menu_background == holiday_lights::FESTIVERSUS;
        let vis = if shown { Vis::SelfHitTestInvisible } else { Vis::Hidden };
        let w = find(cx, "Winter_Treatment");
        if cx.view.tree().widget(w).vis != vis {
            wd(cx, w).vis = vis;
        }
    }

    /// CanShortcutPlay?: every input is evaluated (TimeIntervalCheck sets InteractTimer when it passes, whatever the
    /// others give).
    fn can_shortcut_play(&mut self, cx: &mut Cx<'_>) -> bool {
        let i = Self::interactor(cx);
        let modal = Manager::is_modal_active(cx.view);
        let now = cx.now();
        let d = now - self.interact_timer;
        let ready = d >= prop_f64(cx, "InteractInterval", 1.0) || d < 0.0;
        if ready {
            self.interact_timer = now;
        }
        let visible = cx.view.visible_in_hierarchy(cx.w);
        let in_context = Manager::is_in_current_context(cx, i, false, -1);
        let can = cx.view.manager.interactor(i).is_some_and(|s| s.get_interactable());
        !modal
            && in_context
            && Manager::is_focusable(cx, i)
            && can
            && visible
            && ready
            && !cx.view.manager.is_transitioning()
    }

    /// PartyChange(InParty) @3984: CanChange and interactorChangeMode's interactable are not InParty; in a party
    /// ButtonText "FIGHT!" (@4116) and GameModeChange plays at speed 1.65 (@4445).
    pub fn party_change(&mut self, cx: &mut Cx<'_>, in_party: bool) {
        cx.view.tree_mut().set_prop(cx.w, "CanChange", Value::Bool(!in_party));
        let m = find(cx, "interactorChangeMode");
        set_interactable(cx, m, !in_party);
        if !in_party {
            return;
        }
        let t = find(cx, "ButtonText");
        let text = cx.view.game_text(FIGHT_TEXT).to_string();
        wd(cx, t).text = text;
        let me = cx.w;
        cx.view.play_animation(me, "GameModeChange", false, 1.65, 1, false, false);
    }

    /// UpdateContext @3024: BatchSetContext(GetInteractors): interactorChangeMode, UI_Interactor and AutoPartyBoostBadges'
    /// six (UI_RestedXPBar is not in the menu bundle). The mode-suggestion callout has no controller (it stays
    /// Hidden), and CheckModeSuggestionTooltip shows it only for a new-content slug the port's preferences do not hold.
    pub fn update_context(&self, cx: &mut Cx<'_>, ctx: &str) {
        let badges = find(cx, "AutoPartyBoostBadges");
        let mut list = vec![find(cx, "interactorChangeMode"), Self::interactor(cx)];
        for n in [
            "BoostBadge_FWOTD",
            "BoostBadge_Party",
            "BoostBadge_TimedBoostXP",
            "BoostBadge_TimedBoostBP",
            "BoostBadge_TimedBoostGold",
            "UI_ButtonSecondary",
        ] {
            let b = cx.view.tree().find_in(badges, n);
            list.push(cx.view.tree().find_in(b, "UI_Interactor"));
        }
        batch_set_context(cx, &list, ctx);
    }
}

impl Controller for PlayOnline {
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        let i = Self::interactor(cx);
        // OnFocus @2299 / OnUnfocus @2315: SetOn; OnClick @2331
        bind(cx, i, |s| &mut s.on_focus, H_FOCUS);
        bind(cx, i, |s| &mut s.on_unfocus, H_UNFOCUS);
        bind(cx, i, |s| &mut s.on_click, H_CLICK);
        let m = find(cx, "interactorChangeMode");
        bind(cx, m, |s| &mut s.on_click, H_CHANGE_MODE);
        // @2833 SetInputShortcutBindings @4708: the manager's OnSubmit3 (the UISubmit3 label beside PLAY!)
        let me = cx.w;
        cx.view.manager.on_submit3.add(crate::menu::controller::Handler { owner: me, id: H_SUBMIT3 });
        set_wobbler_top_left(cx, "UI_FocusedCommon_PlayFWOTD", 0.0, 0.15);
        set_wobbler_top_left(cx, "UI_FocusedCommon_Play", 0.0, 0.08);
        // Then @173 waits with Delay(0) until BP_FighterGameInstance.ClientHydraManager is valid, which the port never has
        // (Deviation: the calendar events, the first-win tooltip and Setup Manual Navigation are not run).
    }

    fn construct(&mut self, cx: &mut Cx<'_>) {
        let i = Self::interactor(cx);
        let m = find(cx, "interactorChangeMode");
        for (fc, iw) in [("UI_FocusedCommon_Play", i), ("UI_FocusedCommon_PlayFWOTD", i), ("UI_FocusedCommon_Mode", m)]
        {
            let f = find(cx, fc);
            focus_frame(cx, f, iw);
        }
        let t = find(cx, "ButtonText");
        wd(cx, t).text = "PLAY!".into();
        Self::update_fwotd_time(cx);
    }

    /// (the port's own) The background switch changes the active event while the button shows.
    fn tick(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        Self::update_winter(cx);
        self.lay_winter(cx);
    }

    fn destruct(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        cx.view.manager.on_submit3.remove(crate::menu::controller::Handler { owner: me, id: H_SUBMIT3 });
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, _arg: &dyn Any) {
        match id {
            H_FOCUS | H_UNFOCUS => Self::set_on(cx),
            H_CLICK => Self::clicked(cx),
            H_CHANGE_MODE => Self::change_mode_clicked(cx),
            // OnSubmit3 @4670: CanShortcutPlay? then the click's path @2331 (no interactor click, so no confirm sound)
            H_SUBMIT3 if self.can_shortcut_play(cx) => Self::clicked(cx),
            _ => {}
        }
    }
}

/// (the port's own) The snow on the PLAY! face, in Slate units in the face's frame: x along its top edge from the top
/// left corner, y down its slanted sides (negative above the edge). Its mounds and drips (centre, half width, height),
/// uneven on purpose; how far it rises over the edge and hangs over the face; how far its ends round past the sides
/// and hang there; the shadow it casts below it.
const SNOW_MOUNDS: [[f64; 3]; 7] = [
    [26.0, 55.0, 2.6],
    [110.0, 80.0, 5.0],
    [196.0, 50.0, 1.8],
    [293.0, 105.0, 5.8],
    [390.0, 60.0, 2.4],
    [466.0, 80.0, 4.4],
    [547.0, 50.0, 3.0],
];
const SNOW_DRIPS: [[f64; 3]; 5] =
    [[66.0, 15.0, 8.0], [196.0, 11.0, 5.0], [262.0, 17.0, 11.0], [438.0, 13.0, 7.0], [521.0, 10.0, 5.5]];
/// Where the pack hangs lower: broad sags under the drips, as deep snow sags.
const SNOW_SAGS: [[f64; 3]; 6] = [
    [40.0, 48.0, 8.0],
    [148.0, 64.0, 15.0],
    [238.0, 26.0, 5.0],
    [342.0, 72.0, 19.0],
    [468.0, 38.0, 7.0],
    [538.0, 34.0, 12.0],
];
const SNOW_UP: f64 = 2.5;
const SNOW_DOWN: f64 = 18.0;
const SNOW_CAP: f64 = 8.0;
const SNOW_DROOP: f64 = 6.0;
const SNOW_SHADOW: f64 = 6.0;
/// How deep the top of the pack, seen from above, reaches before it turns to its front, and how soft that crease is.
const SNOW_TOP: f64 = 7.0;
const SNOW_CREASE: f64 = 1.3;
/// Its colours (linear): the top, the crease, the front from its lit top to its shaded foot, the rim under it, the
/// shadow on the face.
const SNOW_WHITE: [f64; 4] = [1.0, 1.0, 1.0, 1.0];
const SNOW_CREASED: [f64; 4] = [0.861, 0.906, 0.977, 1.0];
const SNOW_LIT: [f64; 4] = [0.890, 0.931, 1.0, 1.0];
const SNOW_BLUE: [f64; 4] = [0.539, 0.694, 0.913, 1.0];
const SNOW_RIM: [f64; 4] = [0.40, 0.53, 0.82, 1.0];
const SNOW_SHADE: [f64; 4] = [0.10, 0.013, 0.0, 0.32];

impl PlayOnline {
    /// (the port's own) The PLAY! snow: a soft cap over the button's face (WBP_QuadButton, as last painted), its ends
    /// rounded over the corners, drawn in place of the event's strip; the focus outline goes round it. The snow is
    /// made again only when the face moves: each frame only its lights twinkle.
    fn lay_winter(&mut self, cx: &mut Cx<'_>) {
        let image = find(cx, "Image_36");
        let winter = find(cx, "Winter_Treatment");
        let face = find(cx, "WBP_QuadButton");
        let t = cx.view.tree();
        if !t.widget(winter).shown() {
            return;
        }
        let Some(p) = t.painted(face) else {
            wd(cx, image).mesh = Some(Arc::default());
            return;
        };
        let corners = face_corners(t.widget(face), p);
        if self.winter.as_ref().is_none_or(|(c, _, _)| *c != corners) {
            let (quads, bulbs) = snow_shape(corners);
            self.winter = Some((corners, quads, bulbs));
        }
        let Some((_, snow, bulbs)) = &self.winter else { return };
        let now = cx.now();
        let tw: Vec<f64> = bulbs.iter().map(|b| b.twinkle(now)).collect();
        let mut quads = snow.clone();
        for (b, &tw) in bulbs.iter().zip(&tw) {
            holiday_lights::bloom(&mut quads, b, tw);
        }
        for (b, &tw) in bulbs.iter().zip(&tw) {
            holiday_lights::bulb(&mut quads, b, tw, false);
        }
        wd(cx, image).mesh = Some(Arc::new(quads));
    }
}

/// Raised-cosine mounds (centre, half width, height) summed at `x`.
fn soft(x: f64, spec: &[[f64; 3]]) -> f64 {
    spec.iter()
        .map(|&[c, w, h]| {
            let t = ((x - c).abs() / w).min(1.0);
            h * (0.5 + 0.5 * (std::f64::consts::PI * t).cos())
        })
        .sum()
}

/// The cap's top and bottom at `x` on a face `len` long (None: past its rounded ends).
fn snow_profile(x: f64, len: f64) -> Option<(f64, f64)> {
    let mut top = -(SNOW_UP + soft(x, &SNOW_MOUNDS));
    let mut bot =
        SNOW_DOWN + 1.6 * (x / 41.0 + 0.7).sin() * (x / 17.0 + 2.0).sin() + soft(x, &SNOW_SAGS) + soft(x, &SNOW_DRIPS);
    for (end, side) in [(0.0, -1.0), (len, 1.0)] {
        let near = (1.0 - (x - end).abs() / 40.0).max(0.0).powi(2);
        bot += SNOW_DROOP * near;
        top += 2.5 * near;
        let past = ((x - end) * side).max(0.0) / SNOW_CAP;
        if past >= 1.0 {
            return None;
        }
        if past > 0.0 {
            let f = (1.0 - past * past).sqrt();
            let mid = 0.5 * (top + bot);
            top = mid + (top - mid) * f;
            bot = mid + (bot - mid) * f;
        }
    }
    Some((top, bot))
}

/// The face `q` painted as `p`: its top left, top right and bottom left corners (pixels) and its pixels per Slate unit.
fn face_corners(q: &Widget, p: Painted) -> [f64; 7] {
    let m = p.transform;
    let corner = |k: &str| {
        let s = |axis: &str| {
            let n = format!("{k}_{axis}");
            q.quad.iter().flatten().find(|(a, _)| *a == n).map_or(0.0, |(_, v)| f64::from(*v))
        };
        let (x, y) = (s("X") * p.size[0], s("Y") * p.size[1]);
        [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]
    };
    let (tl, tr, bl) = (corner("TopLeft"), corner("TopRight"), corner("BottomLeft"));
    [tl[0], tl[1], tr[0], tr[1], bl[0], bl[1], m[0].hypot(m[1])]
}

/// The cap's quads over the face of `corners` (`face_corners`): per column across it, the shadow, then the snow from
/// its top (as seen from above) over the crease and down its front to its rim, each edge softened over a pixel; and
/// the Christmas lights buried in its front (`holiday_lights`), whose quads, their glow on the snow under them, go
/// over these.
fn snow_shape(corners: [f64; 7]) -> (Vec<Quad>, Vec<Bulb>) {
    let [tl, tr, bl] = [[corners[0], corners[1]], [corners[2], corners[3]], [corners[4], corners[5]]];
    let px = corners[6];
    let unit = |a: [f64; 2], b: [f64; 2]| {
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let l = x.hypot(y).max(1e-6);
        ([x / l, y / l], l)
    };
    let (along, edge) = unit(tl, tr);
    let (down, _) = unit(tl, bl);
    if px <= 0.0 || edge <= 0.0 {
        return (Vec::new(), Vec::new());
    }
    let len = edge / px;
    let place = |x: f64, y: f64| [tl[0] + (along[0] * x + down[0] * y) * px, tl[1] + (along[1] * x + down[1] * y) * px];
    let feather = 1.0 / px;
    let mix = |a: [f64; 4], b: [f64; 4], t: f64| -> [f64; 4] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) };
    let clear = |c: [f64; 4]| [c[0], c[1], c[2], 0.0];
    // (a column's rows, top down: the top seen from above, the crease, then the front by its share of the rest; each
    // row's depth below the column's top and its colour)
    let rows = |t: f64, b: f64| -> [(f64, [f64; 4]); 8] {
        let front = |k: f64| {
            let d = SNOW_TOP + SNOW_CREASE + (b - t - SNOW_TOP - SNOW_CREASE).max(0.0) * k;
            (d, mix(SNOW_LIT, SNOW_BLUE, k.powf(1.2)))
        };
        [
            (0.0, SNOW_WHITE),
            (SNOW_TOP - SNOW_CREASE, SNOW_WHITE),
            (SNOW_TOP, SNOW_CREASED),
            front(0.0),
            front(0.25),
            front(0.5),
            front(0.75),
            front(1.0),
        ]
        .map(|(d, c)| ((t + d).min(b), c))
    };
    let step = 1.5;
    let mut cols = Vec::new();
    let mut x = -SNOW_CAP;
    while x <= len + SNOW_CAP {
        if let Some((top, bot)) = snow_profile(x, len) {
            cols.push((x, top, bot));
        }
        x += step;
    }
    let mut shadow = Vec::new();
    let mut snow = Vec::new();
    for w in cols.windows(2) {
        let [(x0, t0, b0), (x1, t1, b1)] = [w[0], w[1]];
        let vert = |x: f64, y: f64, c: [f64; 4]| MeshVertex { pos: place(x, y), uv: [0.0; 2], color: c };
        let rim = (SNOW_RIM, 1.6);
        if x0 > 0.0 && x1 < len {
            let s0 = MeshVertex { pos: place(x0, b0), uv: [0.0; 2], color: SNOW_SHADE };
            let s1 = MeshVertex { pos: place(x1, b1), uv: [0.0; 2], color: SNOW_SHADE };
            let e0 = MeshVertex { pos: place(x0, b0 + SNOW_SHADOW), uv: [0.0; 2], color: clear(SNOW_SHADE) };
            let e1 = MeshVertex { pos: place(x1, b1 + SNOW_SHADOW), uv: [0.0; 2], color: clear(SNOW_SHADE) };
            shadow.push([s0, s1, e0, e1]);
        }
        // the rows from the top down, the last band the rim
        let (r0, r1) = (rows(t0, b0), rows(t1, b1));
        for k in 0..r0.len() - 1 {
            snow.push([
                vert(x0, r0[k].0, r0[k].1),
                vert(x1, r1[k].0, r1[k].1),
                vert(x0, r0[k + 1].0, r0[k + 1].1),
                vert(x1, r1[k + 1].0, r1[k + 1].1),
            ]);
        }
        let rim0 = (b0 - rim.1).max(t0);
        let rim1 = (b1 - rim.1).max(t1);
        let low = SNOW_BLUE;
        snow.push([vert(x0, rim0, low), vert(x1, rim1, low), vert(x0, b0, rim.0), vert(x1, b1, rim.0)]);
        // a pixel of soft edge over the top and under the rim
        snow.push([
            vert(x0, t0 - feather, clear(SNOW_WHITE)),
            vert(x1, t1 - feather, clear(SNOW_WHITE)),
            vert(x0, t0, SNOW_WHITE),
            vert(x1, t1, SNOW_WHITE),
        ]);
        snow.push([
            vert(x0, b0, rim.0),
            vert(x1, b1, rim.0),
            vert(x0, b0 + feather, clear(rim.0)),
            vert(x1, b1 + feather, clear(rim.0)),
        ]);
    }
    shadow.extend(snow);
    // the lights: buried to their glass a little above the pack's foot, at gaps and tilts of their own
    let mut rng = Rng::new(0x5eed_51ab);
    let (s, c) = (-down[0], down[1]);
    let tilt = s.atan2(c);
    let mut bulbs = Vec::new();
    let mut last = usize::MAX;
    let mut x = 14.0 + rng.range(0.0, 10.0);
    while x < len - 10.0 {
        if let Some((_, bot)) = snow_profile(x, len) {
            let size = rng.range(1.45, 1.65);
            let y = bot - rng.range(3.1, 5.4) - 4.5 * size;
            let angle = tilt + rng.range(-28.0, 28.0).to_radians();
            bulbs.push(Bulb::random(&mut rng, place(x, y), angle, size * px, &mut last));
        }
        x += rng.range(52.0, 88.0);
    }
    (shadow, bulbs)
}
