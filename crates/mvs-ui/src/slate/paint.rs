//! The paint pass.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---------- paint ----------

/// Affine [a b c d e f]: x' = a x + c y + e, y' = b x + d y + f.
pub(super) type M = [f64; 6];

/// p . q
pub(super) fn mul(p: &M, q: [f64; 6]) -> M {
    [
        p[0] * q[0] + p[2] * q[1],
        p[1] * q[0] + p[3] * q[1],
        p[0] * q[2] + p[2] * q[3],
        p[1] * q[2] + p[3] * q[3],
        p[0] * q[4] + p[2] * q[5] + p[4],
        p[1] * q[4] + p[3] * q[5] + p[5],
    ]
}

/// The pixel rect (x0, y0, x1, y1) a transformed local rect covers.
pub(crate) fn bounds(m: &M, w: f64, h: f64) -> [f64; 4] {
    bounds_x(m, 0.0, w, h)
}

/// `bounds` of the local rect from `x0` to `x1` across and 0 to `h` down.
pub(super) fn bounds_x(m: &M, x0: f64, x1: f64, h: f64) -> [f64; 4] {
    let pts =
        [(x0, 0.0), (x1, 0.0), (x0, h), (x1, h)].map(|(x, y)| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]));
    let xs = pts.map(|p| p.0);
    let ys = pts.map(|p| p.1);
    let lo = |v: [f64; 4]| v.into_iter().fold(f64::INFINITY, f64::min);
    let hi = |v: [f64; 4]| v.into_iter().fold(f64::NEG_INFINITY, f64::max);
    [lo(xs), lo(ys), hi(xs), hi(ys)]
}

/// The convex polygon `p` cut to the convex polygon `z` (Sutherland-Hodgman; either winding): empty when they do
/// not meet.
pub(super) fn intersect(p: &[[f64; 2]], z: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let n = z.len();
    let area: f64 = (0..n).map(|i| z[i][0] * z[(i + 1) % n][1] - z[(i + 1) % n][0] * z[i][1]).sum();
    if area == 0.0 {
        return Vec::new();
    }
    let sign = area.signum();
    let mut out = p.to_vec();
    for i in 0..n {
        if out.is_empty() {
            break;
        }
        let (a, b) = (z[i], z[(i + 1) % n]);
        let side = |v: [f64; 2]| sign * ((b[0] - a[0]) * (v[1] - a[1]) - (b[1] - a[1]) * (v[0] - a[0]));
        let input = std::mem::take(&mut out);
        for (k, &q0) in input.iter().enumerate() {
            let q1 = input[(k + 1) % input.len()];
            let (d0, d1) = (side(q0), side(q1));
            if d0 >= 0.0 {
                out.push(q0);
            }
            if (d0 >= 0.0) != (d1 >= 0.0) {
                let t = d0 / (d0 - d1);
                out.push([q0[0] + (q1[0] - q0[0]) * t, q0[1] + (q1[1] - q0[1]) * t]);
            }
        }
    }
    out
}

/// An editable text caret's width for its line height.
pub(super) fn caret_width(height: f64) -> f64 {
    (0.08 * height).clamp(1.0, 2.0)
}

/// A colour with its alpha times a.
pub(super) fn tint_of(c: Rgba, a: f64) -> Rgba {
    [c[0], c[1], c[2], c[3] * a]
}

pub(super) struct Painter<'a> {
    pub(super) t: &'a Tree,
    pub(super) fonts: &'a mut Fonts,
    pub(super) out: &'a mut ElementList,
    /// The tree's last paint of each widget, written as each is painted (a widget not painted keeps its last one).
    pub(super) painted: std::cell::RefMut<'a, Vec<Option<Painted>>>,
    /// The zone of the rotated or sheared ClipToBounds widgets the paint is under (their rects' intersection).
    pub(super) zone: Option<Zone>,
    /// The colour the paint is under: the user widgets' ColorAndOpacity above it (SCompoundWidget::OnPaint blends
    /// its ColorAndOpacity into the widget style's ColorAndOpacityTint, which every element below multiplies in;
    /// the alpha goes with the inherited opacity).
    pub(super) tint: [f64; 3],
}

impl Painter<'_> {
    pub(super) fn push(&mut self, clip: Option<[f64; 4]>, effects: DrawEffects, mut e: Element) {
        if self.tint != [1.0; 3] {
            let k = self.tint;
            let mul = |c: &mut Rgba| (0..3).for_each(|i| c[i] *= k[i]);
            match &mut e {
                Element::Box(b) => mul(&mut b.tint),
                Element::Text(x) => {
                    mul(&mut x.color);
                    mul(&mut x.outline_color);
                }
                Element::Material(m) => mul(&mut m.tint),
                Element::Line(l) => mul(&mut l.color),
                Element::Mesh(r) => mul(&mut r.tint),
                Element::Retained(r) => mul(&mut r.tint),
                Element::Blur(_) => {}
            }
        }
        let layer = i32::try_from(self.out.elements.len()).unwrap_or(i32::MAX);
        self.out.push_zoned(layer, clip, self.zone.clone(), effects, e);
    }

    pub(super) fn children(&mut self, w: WidgetId, m: &M, a: f64, clip: Option<[f64; 4]>) {
        let t = self.t;
        let x = t.widget(w);
        if t.node(w).ty == Ty::WidgetSwitcher {
            if let Some(&c) = usize::try_from(x.active).ok().and_then(|i| x.children.get(i))
                && t.widget(c).vis != Vis::Collapsed
            {
                self.paint(c, m, a, clip);
            }
            return;
        }
        let (lo, hi) = order_range(t, &x.children);
        if lo == hi {
            for &c in &x.children {
                self.paint(c, m, a, clip);
            }
            return;
        }
        // each paint order from the lowest, equal ones in child order
        let mut z = Some(lo);
        while let Some(at) = z {
            let mut next: Option<i32> = None;
            for &c in &x.children {
                let k = t.widget(c).paint_order;
                if k == at {
                    self.paint(c, m, a, clip);
                } else if k > at && next.is_none_or(|n| k < n) {
                    next = Some(k);
                }
            }
            z = next;
        }
    }

    pub(super) fn paint(&mut self, w: WidgetId, parent: &M, alpha: f64, clip: Option<[f64; 4]>) {
        let t = self.t;
        let x = t.widget(w);
        // A user widget's ColorAndOpacity (UUserWidget::SetColorAndOpacity -> its SObjectWidget's) tints its whole
        // content.
        if t.node(w).ty == Ty::User && x.color != [1.0; 4] {
            let outer = self.tint;
            self.tint = std::array::from_fn(|i| outer[i] * x.color[i]);
            self.paint_one(w, parent, alpha * x.color[3], clip);
            self.tint = outer;
        } else {
            self.paint_one(w, parent, alpha, clip);
        }
    }

    pub(super) fn paint_one(&mut self, w: WidgetId, parent: &M, alpha: f64, clip: Option<[f64; 4]>) {
        let t = self.t;
        let x = t.widget(w);
        if !x.shown() {
            return;
        }
        let n = t.node(w);
        let r = &x.transform;
        let (pxs, pys) = (r.pivot[0] * n.w, r.pivot[1] * n.h);
        // T(x, y) . layout scale . T(pivot) . T(translation) . R . Shear . S . T(-pivot)
        let mut m = mul(parent, [n.ls, 0.0, 0.0, n.ls, n.x, n.y]);
        m = mul(&m, [1.0, 0.0, 0.0, 1.0, pxs + r.translation[0], pys + r.translation[1]]);
        if r.angle != 0.0 {
            let (sn, cs) = r.angle.to_radians().sin_cos();
            m = mul(&m, [cs, sn, -sn, cs, 0.0, 0.0]);
        }
        if r.shear != [0.0, 0.0] {
            m = mul(&m, [1.0, r.shear[1].to_radians().tan(), r.shear[0].to_radians().tan(), 1.0, 0.0, 0.0]);
        }
        m = mul(&m, [r.scale[0], 0.0, 0.0, r.scale[1], -pxs * r.scale[0], -pys * r.scale[1]]);
        self.painted[w.index()] = Some(Painted { transform: m, size: [n.w, n.h] });
        let a = alpha * x.opacity;
        if a <= 0.0 {
            // Nothing is drawn, but the subtree keeps its place for the hit test: SWidget::Paint adds a widget to
            // the hit test grid by its visibility, not its opacity. (A BackgroundBlur whose strength does not follow the
            // alpha still has its pass.)
            if n.ty == Ty::BackgroundBlur {
                self.blur(w, &m, 0.0, clip);
            }
            self.children(w, &m, 0.0, clip);
            return;
        }
        // PFG.DisablePixelSnapping 1 (UI_Manager OnInitialized): no element is snapped to the pixel grid.
        let geometry = PaintGeometry { size: [n.w, n.h], transform: m };
        let none = DrawEffects::NONE;
        // SImage: ColorAndOpacity x the brush's TintColor
        let color: Rgba = std::array::from_fn(|i| x.color[i] * x.brush_tint[i]);
        #[cfg(feature = "custom-fighters")]
        if let Some(key) =
            x.tex.as_deref().filter(|k| mvs_data::is_package_key(k) || self.out.lab_portraits.contains_key(*k))
        {
            let picture = self.out.lab_portraits.get(key);
            let template = t.refs.path("M_Shaggy_Base_CharSelectPortrait");
            if let (Some(mid), Some(atlas)) = (&x.mid, picture)
                && t.refs.materials.contains(template)
                && let Some(material) = crate::lab_body::roster_material(template, mid, atlas)
            {
                let e = MaterialEl {
                    geometry,
                    material,
                    tint: tint_of(color, a),
                    margin: None,
                    image: [x.brush_w, x.brush_h],
                };
                self.push(clip, none, Element::Material(e));
                return;
            }
            // The costume picker's Icon sits over its own rectangular ItemBG and rarity stripe.
            let icon = picture.is_some() && x.name == "Icon";
            let mut portrait = crate::lab_body::portrait(&geometry, key, a, picture, icon);
            if !icon && let Some(back) = crate::lab_body::tile_backing(&geometry, a) {
                self.push(clip, none, back);
            }
            // The local picker dims unavailable fighters through the brush.
            if let Element::Mesh(mesh) = &mut portrait {
                mesh.tint = tint_of(color, a);
            }
            self.push(clip, none, portrait);
            return;
        }
        let brush = x.tex.as_deref().map(|p| t.refs.path(p));
        if let Some(quads) = &x.mesh {
            let e = MeshEl { tint: tint_of(color, a), quads: quads.clone(), ..Default::default() };
            self.push(clip, none, Element::Mesh(e));
            return;
        }
        match n.ty {
            Ty::Image => match brush {
                Some(tex) if t.refs.materials.contains(tex) => {
                    // Material brushes: vertex colour = ColorAndOpacity x the brush's tint x the inherited opacity.
                    let material = x.mid.clone().unwrap_or_else(|| Mid::of(tex));
                    let e = MaterialEl {
                        geometry,
                        material,
                        tint: tint_of(color, a),
                        margin: None,
                        image: [x.brush_w, x.brush_h],
                    };
                    self.push(clip, none, Element::Material(e));
                }
                tex => {
                    let e = BoxEl {
                        geometry,
                        texture: tex.map(str::to_string),
                        margin: None,
                        tint: tint_of(color, a),
                        uv: [0.0, 0.0, 1.0, 1.0],
                        tile: [false; 2],
                    };
                    self.push(clip, none, Element::Box(e));
                }
            },
            Ty::Quad => {
                let Some(tex) = brush else { return self.children(w, &m, a, clip) };
                let material = x.mid.clone().unwrap_or_else(|| {
                    let mut mid = Mid::of(tex);
                    for (k, v) in x.quad.iter().flatten() {
                        mid.set_scalar(k, *v);
                    }
                    mid
                });
                // An outline (IsOutline): the Image is the RetainerBox's content, drawn into a target of the
                // widget's size under its render scale about the centre, tinted by its own colour (not the inherited
                // opacity); then the box's effect material (an MI_Quad_Masked instance with the corners and ColorA =
                // ColorB = the outline's colour) reads that target as its Mask, tinted by the instance's
                // ColorAndOpacity x the opacity.
                if let Some(ol) = &x.retained {
                    let mut effect = Mid::of(&t.refs.quad_masked);
                    for (k, v) in &ol.quad {
                        effect.set_scalar(k, *v);
                    }
                    let c = ol.color.map(|v| v as f32);
                    effect.set_vector("ColorA", c);
                    effect.set_vector("ColorB", c);
                    let content = MaterialEl {
                        geometry: PaintGeometry { size: [n.w * ol.scale[0], n.h * ol.scale[1]], transform: m },
                        material,
                        tint: x.color,
                        margin: None,
                        image: [x.brush_w, x.brush_h],
                    };
                    let e =
                        RetainedEl { geometry, content, content_scale: ol.scale, effect, tint: tint_of(ol.tint, a) };
                    let fx = DrawEffects(DrawEffects::PRE_MULTIPLIED_ALPHA.0 | DrawEffects::NO_GAMMA.0);
                    self.push(clip, fx, Element::Retained(Box::new(e)));
                    return;
                }
                let e = MaterialEl {
                    geometry,
                    material,
                    tint: tint_of(x.color, a),
                    margin: None,
                    image: [x.brush_w, x.brush_h],
                };
                self.push(clip, none, Element::Material(e));
            }
            Ty::Border => {
                if let Some(tex) = brush {
                    if t.refs.materials.contains(tex) {
                        // FSlateElementBatcher::AddBoxElement: the margins are fractions of the brush's image size
                        // and keep UV 0 -> margin in the corners. Vertex colour = BrushColor x the inherited opacity.
                        let material = x.mid.clone().unwrap_or_else(|| Mid::of(tex));
                        let e = MaterialEl {
                            geometry,
                            material,
                            tint: tint_of(x.brush_color, a),
                            margin: x.box_margin,
                            image: [x.brush_w, x.brush_h],
                        };
                        self.push(clip, none, Element::Material(e));
                    } else {
                        let e = BoxEl {
                            geometry,
                            texture: Some(tex.to_string()),
                            margin: x.box_margin,
                            tint: tint_of(x.brush_color, a),
                            uv: [0.0, 0.0, 1.0, 1.0],
                            tile: [false; 2],
                        };
                        self.push(clip, none, Element::Box(e));
                    }
                } else if x.solid {
                    // A brush without a resource draws the white texture: a solid BrushColor quad.
                    let e = BoxEl {
                        geometry,
                        texture: None,
                        margin: None,
                        tint: tint_of(x.brush_color, a),
                        uv: [0.0, 0.0, 1.0, 1.0],
                        tile: [false; 2],
                    };
                    self.push(clip, none, Element::Box(e));
                }
            }
            Ty::TextBlock => self.text(w, &m, a, clip),
            Ty::Throbber => self.throbber(w, &m, a, clip),
            Ty::CircularThrobber => self.circular_throbber(w, &m, a, clip),
            Ty::EditableTextBox => {
                let name = if x.edit_hot { "Slate_TextBox_Hovered" } else { "Slate_TextBox" };
                if let Some(tex) = t.refs.slate(name) {
                    let e = BoxEl {
                        geometry,
                        texture: Some(tex.to_string()),
                        margin: Some(Margin { l: 0.25, t: 0.25, r: 0.25, b: 0.25 }),
                        tint: tint_of(x.brush_color, a),
                        uv: [0.0, 0.0, 1.0, 1.0],
                        tile: [false; 2],
                    };
                    self.push(clip, none, Element::Box(e));
                }
                return self.editable_text(w, &m, a, clip);
            }
            Ty::BackgroundBlur => self.blur(w, &m, a, clip),
            _ => {}
        }
        // ClipToBounds: the children clip to this widget's transformed rect: its pixel bounds as a
        // scissor rect and, when it is rotated or sheared, the rect itself as a zone (FSlateClippingZone, which Slate
        // draws by the stencil).
        if !x.clip {
            return self.children(w, &m, a, clip);
        }
        let bleed = x.clip_bleed;
        let b = bounds_x(&m, -bleed, n.w + bleed, n.h);
        let clip = Some(match clip {
            Some(c) => [b[0].max(c[0]), b[1].max(c[1]), b[2].min(c[2]), b[3].min(c[3])],
            None => b,
        });
        if m[1].abs() < 1e-9 && m[2].abs() < 1e-9 {
            return self.children(w, &m, a, clip);
        }
        let corners: Vec<[f64; 2]> = [(-bleed, 0.0), (n.w + bleed, 0.0), (n.w + bleed, n.h), (-bleed, n.h)]
            .iter()
            .map(|&(px, py)| [m[0] * px + m[2] * py + m[4], m[1] * px + m[3] * py + m[5]])
            .collect();
        let zone: Zone = match &self.zone {
            Some(z) => intersect(&corners, z).into(),
            None => corners.into(),
        };
        let outer = self.zone.replace(zone);
        self.children(w, &m, a, clip);
        self.zone = outer;
    }

    /// UBackgroundBlur's pass at the widget's place in the order (menu/blur.rs): what was drawn before it, blurred
    /// inside the widget's geometry. The strength is its SetBlurStrength or animated value, else its tree's, times the
    /// alpha it is painted with under bApplyAlphaToBlur; 0 or less: no pass.
    // Deviation: a rotated or sheared blur takes the clip of its bounding box, not of its geometry.
    pub(super) fn blur(&mut self, w: WidgetId, m: &M, alpha: f64, clip: Option<[f64; 4]>) {
        let t = self.t;
        let x = t.widget(w);
        let n = t.node(w);
        let strength = x.blur_set.unwrap_or(x.blur) * if x.blur_apply_alpha { alpha } else { 1.0 };
        if strength.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || n.w <= 0.0 || n.h <= 0.0 {
            return;
        }
        let e = BlurEl { geometry: PaintGeometry { size: [n.w, n.h], transform: *m }, strength };
        self.push(clip, DrawEffects::NONE, Element::Blur(e));
    }

    /// SThrobber (Unverified: from the 4.26 source, not read in this build's exe): piece i runs a 1.5 s linear curve
    /// that starts 0.05 s x i into a looping sequence (1.6 s for three pieces); its content scale on the animated axes
    /// (and its alpha with bAnimateOpacity) is sin(2 pi x the curve), so a piece is gone for the second half of its
    /// curve. The image is centred in its piece.
    pub(super) fn throbber(&mut self, w: WidgetId, m: &M, a: f64, clip: Option<[f64; 4]>) {
        let t = self.t;
        let x = t.widget(w);
        let n = t.node(w);
        let Some(tex) = x.tex.as_deref().map(|p| t.refs.path(p)).filter(|p| t.refs.materials.contains(*p)) else {
            return;
        };
        let total = f64::from(x.pieces.saturating_sub(1)) * 0.05 + 1.5;
        let time = t.time % total;
        let cw = x.brush_w + 4.0;
        let x0 = (n.w - f64::from(x.pieces) * cw) / 2.0;
        for i in 0..x.pieces {
            let v = (2.0 * std::f64::consts::PI * ((time - f64::from(i) * 0.05) / 1.5).clamp(0.0, 1.0)).sin();
            let pw = x.brush_w * if x.throb_h { v } else { 1.0 };
            let ph = x.brush_h * if x.throb_v { v } else { 1.0 };
            let alpha = x.color[3] * a * if x.throb_opacity { v } else { 1.0 };
            if pw <= 0.0 || ph <= 0.0 || alpha <= 0.0 {
                continue;
            }
            let at = mul(m, [1.0, 0.0, 0.0, 1.0, x0 + f64::from(i) * cw + (cw - pw) / 2.0, (n.h - ph) / 2.0]);
            let e = MaterialEl {
                geometry: PaintGeometry { size: [pw, ph], transform: at },
                material: Mid::of(tex),
                tint: [x.color[0], x.color[1], x.color[2], alpha],
                margin: None,
                image: [pw, ph],
            };
            self.push(clip, DrawEffects::NONE, Element::Material(e));
        }
    }

    /// SCircularThrobber::OnPaint (Unverified: from the 4.26 source): piece i of N at angle 2 pi / N x i + the phase of
    /// the period, on a circle that keeps the piece inside the widget, scaled (i + 1) / N.
    pub(super) fn circular_throbber(&mut self, w: WidgetId, m: &M, a: f64, clip: Option<[f64; 4]>) {
        let t = self.t;
        let x = t.widget(w);
        let n = t.node(w);
        let phase = (t.time / x.period % 1.0) * 2.0 * std::f64::consts::PI;
        let (ox, oy) = ((n.w - x.brush_w) / 2.0, (n.h - x.brush_h) / 2.0);
        for i in 0..x.pieces {
            let ang = 2.0 * std::f64::consts::PI / f64::from(x.pieces) * f64::from(i) + phase;
            let k = f64::from(i + 1) / f64::from(x.pieces);
            let at = mul(m, [1.0, 0.0, 0.0, 1.0, ox + ox * ang.sin(), oy + oy * ang.cos()]);
            let e = BoxEl {
                geometry: PaintGeometry { size: [x.brush_w * k, x.brush_h * k], transform: at },
                texture: x.tex.as_deref().map(|p| t.refs.path(p).to_string()),
                margin: None,
                tint: tint_of(x.color, a),
                uv: [0.0, 0.0, 1.0, 1.0],
                tile: [false; 2],
            };
            self.push(clip, DrawEffects::NONE, Element::Box(e));
        }
    }

    /// An EditableTextBox's text (SEditableText): cut to the box and scrolled left so the caret stays inside the
    /// box's padding.
    // Unverified: SEditableText's clipping and its scroll to the caret (FSlateEditableTextLayout's ScrollOffset) are
    // from the 4.26 source; the scroll here follows the caret alone (the text's start in view until the caret passes
    // the right edge, then the caret at that edge), not the source's offset that stays where it was.
    pub(super) fn editable_text(&mut self, w: WidgetId, m: &M, a: f64, clip: Option<[f64; 4]>) {
        let t = self.t;
        let n = t.node(w);
        let mut scroll = 0.0;
        if let Some(&c) = t.widget(w).children.first() {
            let (cx, cn) = (t.widget(c), t.node(c));
            if cx.caret >= 0 {
                let f = font_info(cx, cn.w);
                let before: String = cx.text.chars().take(usize::try_from(cx.caret).unwrap_or(0)).collect();
                let at = self.fonts.measure(&f, &before, cn.text_scale).width;
                let height = self.fonts.measure(&f, "", cn.text_scale).height;
                // the text's padding is the same on both sides (the style's Padding, (4, 2) by default)
                let right = n.w - cn.x;
                scroll = (cn.x + at + caret_width(height) - right).max(0.0);
            }
        }
        let b = bounds(m, n.w, n.h);
        let clip = Some(match clip {
            Some(c) => [b[0].max(c[0]), b[1].max(c[1]), b[2].min(c[2]), b[3].min(c[3])],
            None => b,
        });
        self.children(w, &mul(m, [1.0, 0.0, 0.0, 1.0, -scroll, 0.0]), a, clip);
    }

    /// An editable text's caret (Unverified: FSlateEditableTextLayout / SlateEditableTextTypes of the 4.26 source):
    /// before the character at its index, the line's height tall and 8% of that wide (1 to 2
    /// units), in the text colour; shown for the first and last quarter of each second since it last moved.
    pub(super) fn caret(&mut self, w: WidgetId, m: &M, a: f64, clip: Option<[f64; 4]>) {
        let t = self.t;
        let x = t.widget(w);
        let n = t.node(w);
        if (2.0 * std::f64::consts::PI * (t.time - x.caret_time)).cos() < 0.0 {
            return;
        }
        let f = font_info(x, n.w);
        let before: String = x.text.chars().take(usize::try_from(x.caret).unwrap_or(0)).collect();
        let at = self.fonts.measure(&f, &before, n.text_scale).width;
        let height = self.fonts.measure(&f, "", n.text_scale).height;
        let geometry =
            PaintGeometry { size: [caret_width(height), height], transform: mul(m, [1.0, 0.0, 0.0, 1.0, at, 0.0]) };
        let e = BoxEl { geometry, tint: tint_of(x.color, a), uv: [0.0, 0.0, 1.0, 1.0], ..BoxEl::default() };
        self.push(clip, DrawEffects::NONE, Element::Box(e));
    }

    /// A TextBlock's runs. FTextLayout::CreateLineViewBlocks (exe 1417988c0): line i is
    /// i x the run height x LineHeightPercentage under the top; FTextLayout::JustifyLayout (exe 1417a5fa0) and
    /// FSlateTextBlockLayout::OnPaint (14182ee20) offset a line by (allotted width - line width) x 0.5 (Center) or
    /// x 1 (Right). The drop shadow first (a non-zero offset and alpha), with the outline when
    /// bApplyOutlineToDropShadows, in the shadow colour; then the outline and the fill.
    pub(super) fn text(&mut self, w: WidgetId, m: &M, a: f64, clip: Option<[f64; 4]>) {
        let t = self.t;
        let x = t.widget(w);
        let n = t.node(w);
        if x.caret >= 0 {
            self.caret(w, m, a, clip);
        }
        let text = x.shown_text();
        if text.is_empty() {
            return;
        }
        let s = n.text_scale;
        let f = font_info(x, n.w);
        let metrics = self.fonts.measure(&f, &text, s);
        let run = self.fonts.shape(&f, &text, s);
        let origins: Vec<[f64; 2]> =
            (0..metrics.lines.len()).map(|i| metrics.line_origin(i, &f, n.w, x.justify, x.line_height)).collect();
        // The glyphs in pixels at the layout scale, each line placed and justified.
        // (a shadow draws its glyphs in its own colour, an emoji as its silhouette in place of its layers)
        // Deviation: the build disables pixel snapping. Static Local Play labels
        // opt in so fractional centering doesn't filter a native-size glyph.
        let snap = x.snap_glyphs && (m[0] - s).abs() < 1e-6 && (m[3] - s).abs() < 1e-6 && m[1] == 0. && m[2] == 0.;
        let placed = |dx: f64, dy: f64, outline: bool, shadow: bool| ShapedRun {
            glyphs: run
                .glyphs
                .iter()
                .filter(|g| outline || !g.outline)
                .filter(|g| g.part != if shadow { GlyphPart::Layer } else { GlyphPart::Silhouette })
                .map(|g| {
                    let o = origins.get(g.line as usize).copied().unwrap_or([0.0; 2]);
                    let mut g = *g;
                    g.x += (o[0] + dx) * s;
                    g.y += (o[1] + dy) * s;
                    if snap {
                        g.x = (m[4] + g.x).round() - m[4];
                        g.y = (m[5] + g.y).round() - m[5];
                    }
                    if shadow {
                        g.part = GlyphPart::Whole;
                    }
                    g
                })
                .collect(),
        };
        // The element's transform puts 1 / the layout scale in front of the glyphs' pixels.
        let geometry =
            PaintGeometry { size: [n.w * s, n.h * s], transform: mul(m, [1.0 / s, 0.0, 0.0, 1.0 / s, 0.0, 0.0]) };
        let material = x.font_mat.as_ref().map(|p| x.font_mid.clone().unwrap_or_else(|| Mid::of(p)));
        let [sx, sy] = x.shadow_offset;
        if (sx != 0.0 || sy != 0.0) && x.shadow_color[3] > 0.0 {
            let e = TextEl {
                geometry,
                run: placed(sx, sy, x.outline_shadows && x.outline > 0.0, true),
                color: tint_of(x.shadow_color, a),
                outline_color: tint_of(x.shadow_color, a),
                material: material.clone(),
            };
            self.push(clip, DrawEffects::NONE, Element::Text(e));
        }
        let e = TextEl {
            geometry,
            run: placed(0.0, 0.0, x.outline > 0.0, false),
            color: tint_of(x.color, a),
            outline_color: tint_of(x.outline_color, a),
            material,
        };
        self.push(clip, DrawEffects::NONE, Element::Text(e));
    }
}

/// The tree's elements at `opacity`, after its layout: the root under the view's DPI scale.
pub fn paint(t: &Tree, fonts: &mut Fonts, out: &mut ElementList, opacity: f64) {
    if t.widgets.is_empty() {
        return;
    }
    let mut p = Painter { t, fonts, out, painted: t.painted.borrow_mut(), zone: None, tint: [1.0; 3] };
    let s = t.scale;
    p.paint(t.root(), &[s, 0.0, 0.0, s, 0.0, 0.0], opacity, None);
}
