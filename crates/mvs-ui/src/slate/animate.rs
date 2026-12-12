//! The widget animations.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---------- widget animations ----------

/// The bundles' tick resolution.
pub(super) const TICKS: f64 = 60000.0;

/// FMovieSceneFloatChannel evaluation at a tick: constant extrapolation, linear / constant / cubic Hermite keys and
/// weighted tangents.
pub fn eval_channel(ch: &Channel, t: f64) -> Option<f64> {
    let n = ch.t.len();
    if n == 0 {
        return ch.def;
    }
    if t <= ch.t[0] {
        return Some(ch.v[0][0]);
    }
    if t >= ch.t[n - 1] {
        return Some(ch.v[n - 1][0]);
    }
    let mut i = 0;
    while t >= ch.t[i + 1] {
        i += 1;
    }
    let (k0, k1) = (&ch.v[i], &ch.v[i + 1]);
    let at = |k: &Vec<f64>, j: usize| k.get(j).copied().unwrap_or(0.0);
    let (v0, mode, leave) = (k0[0], at(k0, 1), at(k0, 3));
    let (leave_w, wm0) = (at(k0, 5), at(k0, 6));
    let (v1, arrive) = (k1[0], at(k1, 2));
    let (arrive_w, wm1) = (at(k1, 4), at(k1, 6));
    let dt = ch.t[i + 1] - ch.t[i];
    let u = (t - ch.t[i]) / dt;
    if mode == 1.0 {
        return Some(v0);
    }
    if mode == 0.0 {
        return Some(v0 + (v1 - v0) * u);
    }
    // Weighted tangents (UE 4.26 MovieSceneFloatChannel EvalForTwoKeys): key 1 weighted on its leave side (modes 2,
    // 3) or key 2 on its arrive side (1, 3). The tangent's angle and weight place each Bezier handle in (seconds,
    // value); the curve parameter is the root of the time Bezier at the normalised time.
    if wm0 >= 2.0 || wm1 == 1.0 || wm1 == 3.0 {
        let x = dt / TICKS;
        let handle = |slope: f64, w: f64, weighted: bool| {
            let a = (slope * TICKS).atan();
            let len = if weighted { w } else { (x * x + slope * TICKS * x * (slope * TICKS * x)).sqrt() / 3.0 };
            (a.cos() * len, a.sin() * len)
        };
        let (x1, y1) = handle(leave, leave_w, wm0 >= 2.0);
        let (x2, y2) = handle(arrive, arrive_w, wm1 == 1.0 || wm1 == 3.0);
        let s = bezier_time(x1 / x, (x - x2) / x, u);
        return Some(bezier(v0, v0 + y1, v1 - y2, v1, s));
    }
    let (u2, u3) = (u * u, u * u * u);
    Some(
        (2.0 * u3 - 3.0 * u2 + 1.0) * v0
            + (u3 - 2.0 * u2 + u) * leave * dt
            + (-2.0 * u3 + 3.0 * u2) * v1
            + (u3 - u2) * arrive * dt,
    )
}

pub(super) fn bezier(p0: f64, p1: f64, p2: f64, p3: f64, s: f64) -> f64 {
    let r = 1.0 - s;
    r * r * r * p0 + 3.0 * r * r * s * p1 + 3.0 * r * s * s * p2 + s * s * s * p3
}

/// The parameter where the Bezier (0, x1, x2, 1) equals alpha: BezierToPower + SolveCubic (Cardano), taking the
/// single root, or the largest root inside [0, 1] of several (0 when none is).
pub(super) fn bezier_time(x1: f64, x2: f64, alpha: f64) -> f64 {
    let a = x1;
    let b = x2 - x1;
    let c = 1.0 - x2;
    let d = b - a;
    let c3 = c - b - d;
    let c2 = 3.0 * d;
    let c1 = 3.0 * a;
    let c0 = -alpha;
    // The engine divides by the cubic coefficient; evenly spaced handles make it 0 and the time linear.
    if c3.abs() < 1e-12 {
        return alpha;
    }
    let (aa, bb, cc) = (c2 / c3, c1 / c3, c0 / c3);
    let p = (1.0 / 3.0) * ((-1.0 / 3.0) * aa * aa + bb);
    let q = 0.5 * ((2.0 / 27.0) * aa * aa * aa - (1.0 / 3.0) * aa * bb + cc);
    let disc = q * q + p * p * p;
    let zero = |v: f64| v.abs() < 1e-8;
    let roots: Vec<f64> = if zero(disc) {
        if zero(q) { vec![0.0] } else { vec![2.0 * (-q).cbrt(), -(-q).cbrt()] }
    } else if disc < 0.0 {
        let phi = (1.0 / 3.0) * (-q / (-p * p * p).sqrt()).acos();
        let k = 2.0 * (-p).sqrt();
        let pi = std::f64::consts::PI;
        vec![k * phi.cos(), -k * (phi + pi / 3.0).cos(), -k * (phi - pi / 3.0).cos()]
    } else {
        vec![(disc.sqrt() - q).cbrt() - (disc.sqrt() + q).cbrt()]
    };
    let roots: Vec<f64> = roots.into_iter().map(|r| r - aa / 3.0).collect();
    if roots.len() == 1 {
        return roots[0];
    }
    roots
        .into_iter()
        .filter(|r| (0.0..=1.0).contains(r))
        .fold(None, |m: Option<f64>, r| Some(m.map_or(r, |m| m.max(r))))
        .unwrap_or(0.0)
}

/// A section's channel at t; None where the section has none.
pub(super) fn chan(s: &Section, k: &str, t: f64) -> Option<f64> {
    s.ch.get(k).and_then(|c| eval_channel(c, t))
}

/// `anim` of the tree's widget `owner` evaluated at `sec`: its tracks' values set on the
/// widgets; the event keys passed between `from_sec` and `sec` are the caller's (AnimData.events). Bindings resolve
/// in the owner's own tree only (UWidgetTree::FindWidget does not enter child user widgets); unresolved tracks do
/// nothing; unkeyed channels keep the widget's value.
///
/// Float and 2D transform tracks are entity sections in this build: the sequence updater imports the sections that
/// contain the frame number of the current time (FSequenceUpdater_Flat::Update, exe 1423fb870: one point, not the
/// swept range), so a section the time has left keeps the last value it gave. Its lower bound is inclusive, the
/// upper one inclusive unless excl. The other tracks (colour, byte, margin, material) run through the legacy
/// evaluator: a section the swept range [from_sec, sec] overlaps is evaluated at sec even when sec has passed its
/// end.
// Unverified: the legacy rule is not decoded.
pub fn apply_anim(t: &mut Tree, owner: WidgetId, anim: &AnimData, sec: f64, from_sec: f64) {
    let at = anim.range[0] + sec * anim.res;
    let at0 = anim.range[0] + from_sec.min(sec) * anim.res;
    // The frame number; the epsilon keeps a time meant to be a whole tick from flooring to the one before.
    let frame = (at + 1e-6).floor();
    for tr in &anim.tracks {
        let w = if tr.widget == "$root" { Some(owner) } else { t.lookup(owner, owner, &tr.widget) };
        let Some(w) = w else { continue };
        let entity = tr.kind == "MovieScene2DTransformTrack" || tr.kind == "MovieSceneFloatTrack";
        let prop = tr.prop.as_deref().unwrap_or("");
        for s in &tr.sections {
            if entity {
                if s.range[0].is_some_and(|r| frame < r) {
                    continue;
                }
                if s.range[1].is_some_and(|r| if s.excl { frame >= r } else { frame > r }) {
                    continue;
                }
            } else if s.range[0].is_some_and(|r| at < r) || s.range[1].is_some_and(|r| at0 > r) {
                continue;
            }
            let x = t.widget_mut(w);
            match tr.kind.as_str() {
                "MovieScene2DTransformTrack" => {
                    // The section's TransformMask (EMovieScene2DTransformChannel: TranslationX 1, TranslationY 2,
                    // Rotation 4, ScaleX 8, ScaleY 16, ShearX 32, ShearY 64; none = all) names the channels it
                    // animates: a channel outside it is not evaluated.
                    let mask = s.mask.unwrap_or(127);
                    let r = &mut x.transform;
                    let set = |bit: u32, k: &str, v: &mut f64| {
                        if mask & bit != 0
                            && let Some(c) = chan(s, k, at)
                        {
                            *v = c;
                        }
                    };
                    set(1, "Translation", &mut r.translation[0]);
                    set(2, "Translation[1]", &mut r.translation[1]);
                    set(4, "Rotation", &mut r.angle);
                    set(8, "Scale", &mut r.scale[0]);
                    set(16, "Scale[1]", &mut r.scale[1]);
                    set(32, "Shear", &mut r.shear[0]);
                    set(64, "Shear[1]", &mut r.shear[1]);
                }
                "MovieSceneByteTrack" if prop == "Visibility" => {
                    if let Some(v) = chan(s, "ByteCurve", at) {
                        x.vis = Vis::from_byte(v as u8);
                    }
                }
                "MovieSceneFloatTrack" if prop == "BlurStrength" => {
                    // the strength the blur's pass reads
                    if let Some(v) = chan(s, "FloatCurve", at) {
                        x.blur_set = Some(v);
                    }
                }
                "MovieSceneFloatTrack" if prop == "WidthOverride" || prop == "HeightOverride" => {
                    // USizeBox::SetWidthOverride / SetHeightOverride (what the property track calls): the value, and
                    // the override on.
                    if let Some(v) = chan(s, "FloatCurve", at) {
                        if prop == "WidthOverride" {
                            x.w_override = v;
                        } else {
                            x.h_override = v;
                        }
                    }
                }
                "MovieSceneVectorTrack" if prop == "Size" => {
                    // A Spacer's Size (a vector track, channels X "Curves" and Y "Curves[1]"; a channel without keys
                    // leaves its axis as it is).
                    // Unverified: this build's vector sections run through the legacy evaluator like the colour
                    // ones; the sections of the bundle cover their animation's whole range, where the two rules
                    // agree.
                    if let Some(v) = chan(s, "Curves", at) {
                        x.brush_w = v;
                    }
                    if let Some(v) = chan(s, "Curves[1]", at) {
                        x.brush_h = v;
                    }
                }
                "MovieSceneFloatTrack" if prop == "RenderOpacity" => {
                    if let Some(v) = chan(s, "FloatCurve", at) {
                        x.opacity = v;
                    }
                }
                "MovieSceneColorTrack" => {
                    let c = if prop == "ShadowColorAndOpacity" { &mut x.shadow_color } else { &mut x.color };
                    for (i, k) in ["RedCurve", "GreenCurve", "BlueCurve", "AlphaCurve"].into_iter().enumerate() {
                        if let Some(v) = chan(s, k, at) {
                            c[i] = v;
                        }
                    }
                }
                "MovieSceneMarginTrack" if prop == "LayoutData.Offsets" => {
                    // The widget's canvas panel slot offsets (a slot binding).
                    let o = &mut x.offsets;
                    for (k, v) in [
                        ("LeftCurve", &mut o.l),
                        ("TopCurve", &mut o.t),
                        ("RightCurve", &mut o.r),
                        ("BottomCurve", &mut o.b),
                    ] {
                        if let Some(c) = chan(s, k, at) {
                            *v = c;
                        }
                    }
                }
                "MovieSceneMarginTrack" if prop == "Padding" => {
                    // A user widget's Padding (UUserWidget::SetPadding, set_user_padding); a channel without keys
                    // leaves its side as it is.
                    if t.node(w).ty != Ty::User {
                        continue;
                    }
                    let Some(&c) = t.widget(w).children.first() else { continue };
                    let o = &mut t.widget_mut(c).pad;
                    for (k, v) in [
                        ("LeftCurve", &mut o.l),
                        ("TopCurve", &mut o.t),
                        ("RightCurve", &mut o.r),
                        ("BottomCurve", &mut o.b),
                    ] {
                        if let Some(c) = chan(s, k, at) {
                            *v = c;
                        }
                    }
                }
                "MovieSceneWidgetMaterialTrack" => {
                    // Scalar parameters of the brush's dynamic material (channels 'S:<name>').
                    let Some(m) = &mut x.mid else { continue };
                    for (k, c) in &s.ch {
                        if let Some(name) = k.strip_prefix("S:")
                            && let Some(v) = eval_channel(c, at)
                        {
                            m.set_scalar(name, v as f32);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
