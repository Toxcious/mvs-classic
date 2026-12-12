//! Instantiating a widget tree from its blueprint.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---------- instantiate ----------

pub(super) fn num(v: &Value, k: &str) -> Option<f64> {
    v.get(k)?.as_f64()
}

pub(super) fn xy(v: Option<&Value>) -> Option<[Option<f64>; 2]> {
    let v = v?;
    Some([num(v, "X"), num(v, "Y")])
}

/// The tail of an enum value's name (`ESlateVisibility::Collapsed` -> `Collapsed`); empty for none.
pub(super) fn tail(v: Option<&Value>) -> &str {
    v.and_then(Value::as_str).map_or("", |s| s.rsplit("::").next().unwrap_or(""))
}

pub(super) fn margin_of(m: Option<&Value>) -> Margin {
    let g = |k| m.and_then(|m| num(m, k)).unwrap_or(0.0);
    Margin { l: g("Left"), t: g("Top"), r: g("Right"), b: g("Bottom") }
}

/// A linear colour (FLinearColor's members; a missing one 0, alpha 1); `d` when there is none.
pub(super) fn rgba_of(c: Option<&Value>, d: Rgba) -> Rgba {
    match c {
        Some(c) if c.is_object() => [
            num(c, "R").unwrap_or(0.0),
            num(c, "G").unwrap_or(0.0),
            num(c, "B").unwrap_or(0.0),
            num(c, "A").unwrap_or(1.0),
        ],
        _ => d,
    }
}

/// A brush's ResourceObject (a bundle name) as the object path the batches draw.
pub(crate) fn resolve(b: &Bundle, name: &str) -> String {
    if let Some(p) = b.materials.get(name) {
        return p.clone();
    }
    if let Some(t) = b.textures.get(name) {
        return t.entry().to_string();
    }
    name.to_string()
}

// Widget classes whose constructor sets Visibility SelfHitTestInvisible (panels, content boxes, user widgets); the
// others start Visible.
// Unverified: from the engine's public sources, not read from the exe's constructors.
pub(super) fn self_invisible(t: &str) -> bool {
    matches!(
        t,
        "User"
            | "Quad"
            | "Overlay"
            | "CanvasPanel"
            | "HorizontalBox"
            | "DynamicEntryBox"
            | "VerticalBox"
            | "GridPanel"
            | "UniformGridPanel"
            | "WrapBox"
            | "SizeBox"
            | "ScaleBox"
            | "WidgetSwitcher"
            | "InvalidationBox"
            | "RetainerBox"
            | "NamedSlot"
            | "Spacer"
            | "BackgroundBlur"
            | "SafeZone"
    )
}

pub(super) fn h_align(s: &str) -> Option<HAlign> {
    Some(match s {
        "HAlign_Left" => HAlign::Left,
        "HAlign_Center" => HAlign::Center,
        "HAlign_Right" => HAlign::Right,
        "HAlign_Fill" => HAlign::Fill,
        _ => return None,
    })
}

pub(super) fn v_align(s: &str) -> Option<VAlign> {
    Some(match s {
        "VAlign_Top" => VAlign::Top,
        "VAlign_Center" => VAlign::Center,
        "VAlign_Bottom" => VAlign::Bottom,
        "VAlign_Fill" => VAlign::Fill,
        _ => return None,
    })
}

pub(super) fn stretch_of(s: &str) -> Stretch {
    match s {
        "None" => Stretch::None,
        "Fill" => Stretch::Fill,
        "ScaleToFitX" => Stretch::ScaleToFitX,
        "ScaleToFitY" => Stretch::ScaleToFitY,
        "ScaleToFill" => Stretch::ScaleToFill,
        "ScaleBySafeZone" => Stretch::ScaleBySafeZone,
        "UserSpecified" => Stretch::UserSpecified,
        _ => Stretch::ScaleToFit,
    }
}

/// The Widget constructor: the widget of type `t` from its properties `p`, its slot's `s` and
/// the slot's type.
pub(super) fn make_widget(b: &Bundle, t: &str, name: &str, p: &Value, s: &Value, slot: &str) -> Widget {
    let mut w = Widget { kind: t.to_string(), name: name.to_string(), ..Widget::default() };
    // UButtonSlot's default padding is (4, 2); the other slots' is 0.
    w.pad = if slot == "ButtonSlot" && s.get("Padding").is_none() {
        Margin { l: 4.0, t: 2.0, r: 4.0, b: 2.0 }
    } else {
        margin_of(s.get("Padding"))
    };
    let (dh, dv) = match slot {
        "OverlaySlot" | "UniformGridSlot" => (HAlign::Left, VAlign::Top),
        "ScaleBoxSlot" | "ButtonSlot" => (HAlign::Center, VAlign::Center),
        _ => (HAlign::Fill, VAlign::Fill),
    };
    w.h_align = h_align(tail(s.get("HorizontalAlignment"))).unwrap_or(dh);
    w.v_align = v_align(tail(s.get("VerticalAlignment"))).unwrap_or(dv);
    let size = s.get("Size");
    w.fill = if tail(size.and_then(|z| z.get("SizeRule"))) == "Fill" {
        size.and_then(|z| num(z, "Value")).unwrap_or(1.0)
    } else {
        0.0
    };
    w.vis = Vis::by_name(tail(p.get("Visibility"))).unwrap_or(if self_invisible(t) {
        Vis::SelfHitTestInvisible
    } else {
        Vis::Visible
    });
    if let Some(rt) = p.get("RenderTransform") {
        let tr = xy(rt.get("Translation")).unwrap_or([None; 2]);
        let sc = xy(rt.get("Scale")).unwrap_or([None; 2]);
        let sh = xy(rt.get("Shear")).unwrap_or([None; 2]);
        w.transform.translation = [tr[0].unwrap_or(0.0), tr[1].unwrap_or(0.0)];
        w.transform.scale = [sc[0].unwrap_or(1.0), sc[1].unwrap_or(1.0)];
        w.transform.shear = [sh[0].unwrap_or(0.0), sh[1].unwrap_or(0.0)];
        w.transform.angle = num(rt, "Angle").unwrap_or(0.0);
    }
    if let Some(pv) = xy(p.get("RenderTransformPivot")) {
        w.transform.pivot = [pv[0].unwrap_or(0.5), pv[1].unwrap_or(0.5)];
    }
    w.opacity = num(p, "RenderOpacity").unwrap_or(1.0);
    let c = p.get("ColorAndOpacity");
    let c = c.and_then(|c| c.get("SpecifiedColor")).or(c.filter(|c| c.get("R").is_some()));
    w.color = rgba_of(c, [1.0; 4]);
    if let Some(br) = p.get("Brush") {
        let sz = xy(br.get("ImageSize")).unwrap_or([None; 2]);
        w.brush_w = sz[0].unwrap_or(32.0);
        w.brush_h = sz[1].unwrap_or(32.0);
        w.tex = br.get("ResourceObject").and_then(Value::as_str).map(|n| resolve(b, n));
        w.brush_tint = rgba_of(br.get("TintColor").and_then(|c| c.get("SpecifiedColor")), [1.0; 4]);
    }
    match t {
        "TextBlock" => {
            let tx = p.get("Text");
            w.text = tx
                .and_then(|x| x.get("CultureInvariantString").or(x.get("SourceString")))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let f = p.get("Font").unwrap_or(&NULL);
            w.typeface = f.get("TypefaceFontName").and_then(Value::as_str).map(str::to_string);
            w.font_size = num(f, "Size").unwrap_or(24.0);
            let o = f.get("OutlineSettings").unwrap_or(&NULL);
            w.outline = num(o, "OutlineSize").unwrap_or(0.0);
            w.outline_color = rgba_of(o.get("OutlineColor"), [0.0, 0.0, 0.0, 1.0]);
            w.outline_shadows = o.get("bApplyOutlineToDropShadows").and_then(Value::as_bool).unwrap_or(false);
            w.separate_fill = o.get("bSeparateFillAlpha").and_then(Value::as_bool).unwrap_or(false);
            let so = xy(p.get("ShadowOffset")).unwrap_or([None; 2]);
            w.shadow_offset = [so[0].unwrap_or(1.0), so[1].unwrap_or(1.0)];
            w.shadow_color = rgba_of(p.get("ShadowColorAndOpacity"), [0.0; 4]);
            w.letter_spacing = num(f, "LetterSpacing").unwrap_or(0.0);
            w.font_mat = f.get("FontMaterial").and_then(Value::as_str).map(|n| resolve(b, n));
            w.upper = tail(p.get("TextTransformPolicy")) == "ToUpper";
            w.line_height = num(p, "LineHeightPercentage").unwrap_or(1.0);
            w.justify = match tail(p.get("Justification")) {
                "Center" => Justify::Center,
                "Right" => Justify::Right,
                _ => Justify::Left,
            };
            w.wrap_at = num(p, "WrapTextAt").unwrap_or(0.0);
            w.auto_wrap = p.get("AutoWrapText").and_then(Value::as_bool).unwrap_or(false);
        }
        "Border" => {
            // The content padding is the BorderSlot's (UBorder keeps the two in sync).
            let bg = p.get("Background").unwrap_or(&NULL);
            let draw_as = tail(bg.get("DrawAs"));
            if draw_as != "NoDrawType" {
                let res = bg.get("ResourceObject").and_then(Value::as_str);
                w.solid = res.is_none();
                w.tex = res.map(|n| resolve(b, n));
                let sz = xy(bg.get("ImageSize")).unwrap_or([None; 2]);
                w.brush_w = sz[0].unwrap_or(32.0);
                w.brush_h = sz[1].unwrap_or(32.0);
                w.box_margin = (draw_as == "Box").then(|| margin_of(bg.get("Margin")));
            }
            w.brush_color = rgba_of(p.get("BrushColor"), [1.0; 4]);
            // A brush without a resource: its own tint multiplies in (FSlateBrush.TintColor x BrushColor).
            let tint = bg.get("TintColor").and_then(|c| c.get("SpecifiedColor"));
            if w.solid && tint.is_some() {
                let k = rgba_of(tint, [1.0; 4]);
                w.brush_color = std::array::from_fn(|i| w.brush_color[i] * k[i]);
            }
        }
        "SizeBox" => {
            let ov = |k: &str, v: &str| {
                if p.get(k).and_then(Value::as_bool).unwrap_or(false) { num(p, v).unwrap_or(0.0) } else { f64::NAN }
            };
            w.w_override = ov("bOverride_WidthOverride", "WidthOverride");
            w.h_override = ov("bOverride_HeightOverride", "HeightOverride");
            w.min_w = ov("bOverride_MinDesiredWidth", "MinDesiredWidth");
            w.min_h = ov("bOverride_MinDesiredHeight", "MinDesiredHeight");
            w.max_w = ov("bOverride_MaxDesiredWidth", "MaxDesiredWidth");
            w.max_h = ov("bOverride_MaxDesiredHeight", "MaxDesiredHeight");
        }
        "ScaleBox" => {
            w.stretch = stretch_of(tail(p.get("Stretch")));
            w.stretch_dir = match tail(p.get("StretchDirection")) {
                "DownOnly" => StretchDir::DownOnly,
                "UpOnly" => StretchDir::UpOnly,
                _ => StretchDir::Both,
            };
            w.user_scale = num(p, "UserSpecifiedScale").unwrap_or(1.0);
            // SScaleBox::OnPaint (exe 1417f63f0): these stretches clip the content to the box when its own
            // clipping is Inherit.
            if matches!(w.stretch, Stretch::ScaleToFitX | Stretch::ScaleToFitY | Stretch::ScaleToFill) {
                w.clip = true;
            }
        }
        "Spacer" => {
            let sz = xy(p.get("Size")).unwrap_or([None; 2]);
            w.brush_w = sz[0].unwrap_or(1.0);
            w.brush_h = sz[1].unwrap_or(1.0);
        }
        "WidgetSwitcher" => w.active = num(p, "ActiveWidgetIndex").unwrap_or(0.0) as i32,
        "Throbber" => {
            let img = p.get("Image").unwrap_or(&NULL);
            let sz = xy(img.get("ImageSize")).unwrap_or([None; 2]);
            w.brush_w = sz[0].unwrap_or(32.0);
            w.brush_h = sz[1].unwrap_or(32.0);
            w.tex = img.get("ResourceObject").and_then(Value::as_str).map(|n| resolve(b, n));
            w.color = rgba_of(img.get("TintColor").and_then(|c| c.get("SpecifiedColor")), [1.0; 4]);
            w.pieces = num(p, "NumberOfPieces").map_or(3, |v| v as u32);
            w.throb_h = p.get("bAnimateHorizontally").and_then(Value::as_bool).unwrap_or(true);
            w.throb_v = p.get("bAnimateVertically").and_then(Value::as_bool).unwrap_or(true);
            w.throb_opacity = p.get("bAnimateOpacity").and_then(Value::as_bool).unwrap_or(true);
        }
        "CircularThrobber" => {
            // UCircularThrobber's defaults (as SCircularThrobber's, exe 14120e240): 6 pieces, period 0.75, radius 16;
            // the piece is FCoreStyle "Throbber.CircleChunk" (Common/Throbber_Piece, 8 x 8) unless the Image brush
            // names one.
            let img = p.get("Image").unwrap_or(&NULL);
            let sz = xy(img.get("ImageSize")).unwrap_or([None; 2]);
            w.brush_w = sz[0].unwrap_or(8.0);
            w.brush_h = sz[1].unwrap_or(8.0);
            w.tex = Some(
                img.get("ResourceObject")
                    .and_then(Value::as_str)
                    .map_or_else(|| slate_entry(b, "Slate_Throbber_Piece"), |n| resolve(b, n)),
            );
            w.color = rgba_of(img.get("TintColor").and_then(|c| c.get("SpecifiedColor")), [1.0; 4]);
            w.pieces = num(p, "NumberOfPieces").map_or(6, |v| v as u32);
            w.radius = num(p, "Radius").unwrap_or(16.0);
            w.period = num(p, "Period").unwrap_or(0.75);
        }
        "EditableTextBox" => {
            w.brush_color = rgba_of(
                p.get("WidgetStyle").and_then(|s| s.get("BackgroundColor")).and_then(|c| c.get("SpecifiedColor")),
                [1.0; 4],
            );
            w.clip = true;
        }
        "RichTextBlock" => {
            w.text = p
                .get("Text")
                .and_then(|x| x.get("CultureInvariantString").or(x.get("SourceString")))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            w.style_set = p.get("TextStyleSet").and_then(Value::as_str).map(str::to_string);
            w.decorators = p
                .get("DecoratorClasses")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(|c| c.rsplit(['.', '/']).next().unwrap_or("").to_string())
                        .collect()
                })
                .unwrap_or_default();
            w.line_height = num(p, "LineHeightPercentage").unwrap_or(1.0);
            w.justify = match tail(p.get("Justification")) {
                "Center" => Justify::Center,
                "Right" => Justify::Right,
                _ => Justify::Left,
            };
            w.wrap_at = num(p, "WrapTextAt").unwrap_or(0.0);
            w.auto_wrap = p.get("AutoWrapText").and_then(Value::as_bool).unwrap_or(false);
        }
        "UniformGridPanel" => {
            w.slot_pad = margin_of(p.get("SlotPadding"));
            w.min_slot = [num(p, "MinDesiredSlotWidth").unwrap_or(0.0), num(p, "MinDesiredSlotHeight").unwrap_or(0.0)];
        }
        "WrapBox" => {
            let ip = xy(p.get("InnerSlotPadding")).unwrap_or([None; 2]);
            w.wrap_pad = [ip[0].unwrap_or(0.0), ip[1].unwrap_or(0.0)];
            // UWrapBox: bExplicitWrapSize takes WrapSize (constructor default 500), else the allotted width
            w.wrap_size = if p.get("bExplicitWrapSize").and_then(Value::as_bool).unwrap_or(false) {
                num(p, "WrapSize").unwrap_or(500.0)
            } else {
                -1.0
            };
        }
        "GridPanel" => {
            let list = |k: &str| -> Vec<f64> {
                p.get(k)
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_f64).collect())
                    .unwrap_or_default()
            };
            w.col_fill = list("ColumnFill");
            w.row_fill = list("RowFill");
        }
        "ScrollBox" => {
            w.horiz = tail(p.get("Orientation")) == "Orient_Horizontal";
            w.bar_style = Some(Box::new(crate::menu::scroll::BarStyle::of(p)));
        }
        "BackgroundBlur" => {
            // The class defaults of UBackgroundBlur (the constructor 1425913f0): BlurStrength 0, bApplyAlphaToBlur true.
            w.blur = num(p, "BlurStrength").unwrap_or(0.0);
            w.blur_apply_alpha = p.get("bApplyAlphaToBlur").and_then(Value::as_bool).unwrap_or(true);
        }
        _ => {}
    }
    w.row = num(s, "Row").map_or(0, |v| v as i32);
    w.col = num(s, "Column").map_or(0, |v| v as i32);
    w.row_span = num(s, "RowSpan").map_or(1, |v| (v as i32).max(1));
    w.col_span = num(s, "ColumnSpan").map_or(1, |v| (v as i32).max(1));
    w.layer = num(s, "Layer").map_or(0, |v| v as i32);
    if let Some(ld) = s.get("LayoutData") {
        let a = ld.get("Anchors").unwrap_or(&NULL);
        let mn = xy(a.get("Minimum")).unwrap_or([None; 2]);
        let mx = xy(a.get("Maximum")).unwrap_or([None; 2]);
        w.anchors = [mn[0].unwrap_or(0.0), mn[1].unwrap_or(0.0), mx[0].unwrap_or(0.0), mx[1].unwrap_or(0.0)];
        if let Some(o) = ld.get("Offsets") {
            w.offsets = margin_of(Some(o));
        }
        let al = xy(ld.get("Alignment")).unwrap_or([None; 2]);
        w.align = [al[0].unwrap_or(0.0), al[1].unwrap_or(0.0)];
    }
    w.auto_size = s.get("bAutoSize").and_then(Value::as_bool).unwrap_or(false);
    // A ScrollBox clips: UScrollBox's constructor (1425966f0) sets ClipToBounds. Three of the menu bundle store Inherit
    // (UI_SocialPanel's left and search lists, UI_ContextMenu); those keep the clip of the inner scroll panel, which
    // SScrollBox::Construct builds with its own ClipToBounds argument.
    // Unverified: that part is from the 4.26 source, not read in the exe.
    w.clip = w.clip || tail(p.get("Clipping")).starts_with("ClipToBounds") || t == "ScrollBox";
    w
}

/// The entry of an engine Slate style texture by its bundle name (a bundle built without it: the name).
pub(super) fn slate_entry(b: &Bundle, name: &str) -> String {
    b.textures.get(name).map_or_else(|| name.to_string(), |t| t.entry().to_string())
}

pub(super) fn ty_of(t: &str) -> Ty {
    match t {
        "VerticalBox" => Ty::VerticalBox,
        // CommonUI's DynamicEntryBox (UI_GlyphEntries' entryBox), a horizontal row of the entries made at run time; the
        // controller gives each entry its half of EntrySpacing as slot padding.
        // Unverified: from the 4.26 source (SDynamicEntryBox), the exe's is not decoded.
        "HorizontalBox" | "DynamicEntryBox" => Ty::HorizontalBox,
        "SizeBox" => Ty::SizeBox,
        "ScaleBox" => Ty::ScaleBox,
        "CanvasPanel" => Ty::CanvasPanel,
        "WidgetSwitcher" => Ty::WidgetSwitcher,
        "Border" => Ty::Border,
        "Image" => Ty::Image,
        "TextBlock" => Ty::TextBlock,
        "Spacer" => Ty::Spacer,
        "ScrollBox" => Ty::ScrollBox,
        "GridPanel" => Ty::GridPanel,
        "UniformGridPanel" => Ty::UniformGridPanel,
        "WrapBox" => Ty::WrapBox,
        "Throbber" => Ty::Throbber,
        "CircularThrobber" => Ty::CircularThrobber,
        "EditableTextBox" => Ty::EditableTextBox,
        "BackgroundBlur" => Ty::BackgroundBlur,
        "RichTextBlock" => Ty::RichTextBlock,
        // Overlay, InvalidationBox, RetainerBox, NamedSlot, Button and the like: content panels.
        _ => Ty::Panel,
    }
}

/// An instance's properties over its class's defaults (instanceProps): structs merge member by member at any
/// depth, arrays and scalars replace; an FText is one value and replaces.
pub(super) fn instance_props(base: &Value, over: &Value) -> Value {
    let mut out = match base {
        Value::Object(m) => m.clone(),
        _ => serde_json::Map::new(),
    };
    merge_props(&mut out, over);
    Value::Object(out)
}

/// `over`'s members written over `out`'s (instance_props' merge).
pub(super) fn merge_props(out: &mut serde_json::Map<String, Value>, over: &Value) {
    let is_text = |o: &serde_json::Map<String, Value>| {
        ["CultureInvariantString", "SourceString", "LocalizedString", "TableId"].iter().any(|k| o.contains_key(*k))
    };
    let Value::Object(o) = over else { return };
    for (k, v) in o {
        match (v, out.get_mut(k)) {
            (Value::Object(vo), Some(Value::Object(bo))) if !is_text(vo) && !is_text(bo) => merge_props(bo, v),
            _ => {
                out.insert(k.clone(), v.clone());
            }
        }
    }
}

/// The recipe of a user widget instance (instantiate): a wrapper carrying the instance's slot and widget properties
/// around the class tree. WBP_Quadrilateral becomes a single quad: SetParameters gives its Image the
/// MaterialOverride brush at SizeOverride, ColorAndOpacity = Color (IsColorOverride off), and the dynamic material's
/// Parameters the corners and EdgeFalloff = Sharpness.
#[allow(clippy::too_many_arguments)]
pub(super) fn user_item(
    r: &mut Recipes,
    b: &Bundle,
    cls: &str,
    name: &str,
    p: &Value,
    s: &Value,
    slot: &str,
    ns: Option<&indexmap::IndexMap<String, WData>>,
) -> Item {
    let cd = b.widgets.get(cls);
    let props = instance_props(cd.map_or(&NULL, |c| &c.defaults), p);
    let quad = cls == "WBP_Quadrilateral";
    let mut w = make_widget(b, if quad { "Quad" } else { "User" }, name, &props, s, slot);
    w.kind = cls.to_string();
    let node = Node {
        ty: if quad { Ty::Quad } else { Ty::User },
        user: Some(Arc::from(cls)),
        cursor: has_cursor(&props),
        ..Node::default()
    };
    if quad {
        let mut q = Vec::new();
        for k in ["TopLeft", "TopRight", "BottomLeft", "BottomRight"] {
            let c = props.get(k).unwrap_or(&NULL);
            q.push((format!("{k}_X"), num(c, "X").unwrap_or(0.0) as f32));
            q.push((format!("{k}_Y"), num(c, "Y").unwrap_or(0.0) as f32));
        }
        q.push(("EdgeFalloff".to_string(), num(&props, "Sharpness").unwrap_or(0.0) as f32));
        w.tex = props.get("MaterialOverride").and_then(Value::as_str).map(|n| resolve(b, n));
        let sz = xy(props.get("SizeOverride")).unwrap_or([None; 2]);
        w.brush_w = sz[0].unwrap_or(256.0);
        w.brush_h = sz[1].unwrap_or(256.0);
        w.color = rgba_of(props.get("Color"), [1.0; 4]);
        // the instance's own ColorAndOpacity (the user widget's tint) multiplies its Image's colour
        let tint = p.get("ColorAndOpacity").filter(|c| c.get("R").is_some());
        let outline = props.get("IsOutline").and_then(Value::as_bool).unwrap_or(false);
        let color_override = props.get("IsColorOverride").and_then(Value::as_bool).unwrap_or(false);
        // The quad's material instance with SetParameters' scalars (made at the first paint).
        let mut mid = w.tex.as_deref().map(Mid::of);
        if let Some(m) = &mut mid {
            for (k, v) in &q {
                m.set_scalar(k, *v);
            }
        }
        w.quad = Some(q);
        if outline {
            w.mid = mid;
            make_outline(&mut w, &props);
        } else {
            if color_override {
                // SetParameters @694: an IsColorOverride Image stays white; its UpdateColor(Color) @779 -> @422-524
                // writes Color to the material's ColorA and ColorB.
                let c = w.color.map(|x| x as f32);
                w.color = [1.0; 4];
                if let Some(m) = &mut mid {
                    m.set_vector("ColorA", c);
                    m.set_vector("ColorB", c);
                }
            }
            w.mid = mid;
            if let Some(k) = tint {
                let k = rgba_of(Some(k), [1.0; 4]);
                w.color = std::array::from_fn(|i| w.color[i] * k[i]);
            }
        }
        return Item::User {
            w,
            n: Node { props: Some(Arc::new(props)), ..node },
            class: None,
            pad: None,
            named: Vec::new(),
        };
    }
    let class = cd.and_then(|_| class_item(r, b, cls));
    // UUserWidget Padding: the instance's fields over the class default's.
    let pad = props.get("Padding").map(|p| margin_of(Some(p)));
    let named = ns.into_iter().flatten().map(|(k, n)| (k.clone(), item_of(r, b, n))).collect();
    Item::User { w, n: Node { props: Some(Arc::new(props)), ..node }, class, pad, named }
}

/// The recipe of class `cls`'s own tree, made on its first use.
pub(super) fn class_item(r: &mut Recipes, b: &Bundle, cls: &str) -> Option<Arc<Item>> {
    if let Some(it) = r.classes.get(cls) {
        return Some(it.clone());
    }
    let it = Arc::new(item_of(r, b, &b.widgets.get(cls)?.root));
    r.classes.insert(cls.to_string(), it.clone());
    Some(it)
}

/// UUserWidget::SetPadding: the padding of the SObjectWidget's child slot around the widget tree's root (the root's
/// `pad` here).
// Unverified: from the 4.26 source, not read in the exe.
pub(super) fn set_user_padding(t: &mut Tree, w: WidgetId, m: Margin) {
    if t.node(w).ty != Ty::User {
        return;
    }
    let Some(&root) = t.widget(w).children.first() else { return };
    if t.node(root).foreign {
        return;
    }
    t.widget_mut(root).pad = m;
}

/// WBP_Quadrilateral SetParameters with IsOutline: the Image goes into the RetainerBox, whose effect material is an
/// instance of MI_Quad_Masked with ColorA = ColorB = Color and the corners (@3356: EdgeFalloff = Sharpness); the
/// Image is scaled by 1 - OutlineThickness (@1832) and its own EdgeFalloff is Lerp(Sharpness x (1 + thickness),
/// Sharpness, scale.X) (@2392). The retained Image is painted without the instance's tint; the box takes it.
pub(crate) fn make_outline(w: &mut Widget, p: &Value) {
    let t = num(p, "OutlineThickness").unwrap_or(0.0);
    let sharp = num(p, "Sharpness").unwrap_or(0.0);
    let color = rgba_of(p.get("Color"), [1.0; 4]);
    w.color = if p.get("IsColorOverride").and_then(Value::as_bool).unwrap_or(false) { [1.0; 4] } else { color };
    let tint = p.get("ColorAndOpacity").filter(|c| c.get("R").is_some());
    let mut q = w.quad.clone().unwrap_or_default();
    w.retained = Some(Retained { quad: q.clone(), color, scale: [1.0 - t, 1.0 - t], tint: rgba_of(tint, [1.0; 4]) });
    let a = sharp * (1.0 + t);
    let edge = (a + (1.0 - t) * (sharp - a)) as f32;
    if let Some(e) = q.iter_mut().find(|e| e.0 == "EdgeFalloff") {
        e.1 = edge;
    }
    w.quad = Some(q);
    if let Some(m) = &mut w.mid {
        m.set_scalar("EdgeFalloff", edge);
    }
}

/// The Cursor property set.
pub(super) fn has_cursor(p: &Value) -> bool {
    match p.get("Cursor") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(_) => true,
    }
}

/// The recipe of widget data `n` (a widget type or a user class, its properties, slot and children).
pub(super) fn item_of(r: &mut Recipes, b: &Bundle, n: &WData) -> Item {
    if b.widgets.contains_key(&n.t) || n.t.starts_with("UI_") || n.t.starts_with("WBP_") {
        let ns = (!n.ns.is_empty()).then_some(&n.ns);
        return user_item(r, b, &n.t, &n.n, &n.p, &n.s, &n.st, ns);
    }
    let ty = ty_of(&n.t);
    let w = make_widget(b, &n.t, &n.n, &n.p, &n.s, &n.st);
    let mut kids = Vec::with_capacity(n.c.len() + 1);
    if ty == Ty::EditableTextBox {
        kids.push(editable_text_item(b, n));
    }
    kids.extend(n.c.iter().map(|c| item_of(r, b, c)));
    Item::Plain { w, n: Node { ty, cursor: has_cursor(&n.p), ..Node::default() }, kids }
}

/// SEditableTextBox (Unverified: from the 4.26 source, not read in this build's exe): an SBorder drawing the style's
/// background for the state (normal, or one image for hovered and focused; FCoreStyle "NormalEditableTextBox":
/// Common/TextBox and Common/TextBox_Hovered as Box brushes with margin 4/16) tinted BackgroundColor, around the
/// SEditableText (style Padding, default (4, 2); centred vertically) in the style's font and ForegroundColor, at
/// least MinimumDesiredWidth wide. The text is a child TextBlock named <name>.Text.
pub(super) fn editable_text_item(b: &Bundle, n: &WData) -> Item {
    let st = n.p.get("WidgetStyle").unwrap_or(&NULL);
    let fg = st.get("ForegroundColor").and_then(|c| c.get("SpecifiedColor"));
    let props = serde_json::json!({
        "Font": st.get("Font").cloned().unwrap_or_else(|| serde_json::json!({})),
        "ColorAndOpacity": { "SpecifiedColor": fg.cloned().unwrap_or_else(|| serde_json::json!({"R": 0, "G": 0, "B": 0, "A": 1})) },
        "ShadowOffset": { "X": 0, "Y": 0 },
        "Visibility": "HitTestInvisible",
    });
    let slot = serde_json::json!({
        "Padding": st.get("Padding").cloned().unwrap_or_else(|| serde_json::json!({"Left": 4, "Top": 2, "Right": 4, "Bottom": 2})),
        "VerticalAlignment": "VAlign_Center",
    });
    let mut w = make_widget(b, "TextBlock", &format!("{}.Text", n.n), &props, &slot, "");
    w.min_text_w = num(&n.p, "MinimumDesiredWidth").unwrap_or(0.0);
    Item::Plain { w, n: Node { ty: Ty::TextBlock, ..Node::default() }, kids: Vec::new() }
}

/// The widget class `class` instantiated as a tree whose root is named `name`.
pub fn instantiate(b: &Bundle, class: &str, name: &str) -> Tree {
    let mut t = Tree { refs: Arc::new(Refs::of(b)), scale: 1.0, ..Tree::default() };
    t.create_user(b, None, class, name);
    t
}
