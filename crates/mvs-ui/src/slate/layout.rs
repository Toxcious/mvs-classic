//! The layout pass.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---------- layout ----------

/// The area a tree is arranged in: its top left and size, Slate units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Geometry {
    pub pos: [f64; 2],
    pub size: [f64; 2],
}

/// Measure and arrange of `t` in `area` at the view's DPI `scale`. A ScaleBox whose
/// stretch depends on its area reads the area of the previous layout, as SScaleBox's prepass reads the last paint's.
pub fn layout(t: &mut Tree, fonts: &mut Fonts, area: Geometry, scale: f64) {
    t.scale = scale;
    if t.widgets.is_empty() {
        return;
    }
    let root = t.root();
    layout_widget(t, fonts, root, area, scale);
}

/// Measure only: each widget's desired size at the view's DPI `scale`, nothing arranged (a
/// ScaleBox keeps the area of its last layout).
pub fn measure_tree(t: &mut Tree, fonts: &mut Fonts, scale: f64) {
    t.scale = scale;
    if t.widgets.is_empty() {
        return;
    }
    let root = t.root();
    measure_widget(t, fonts, root, scale);
}

/// SScaleBox::ComputeContentScale (exe 1417cc720) for an area, from the child's desired size (cw, ch). The safe
/// zone scale (ScaleBySafeZone) is 1 here.
pub(super) fn scale_box_scale(w: &Widget, width: f64, height: f64, cw: f64, ch: f64) -> f64 {
    if w.stretch == Stretch::UserSpecified {
        return w.user_scale;
    }
    if w.stretch == Stretch::ScaleBySafeZone || cw == 0.0 || ch == 0.0 {
        return 1.0;
    }
    let k = match w.stretch {
        Stretch::ScaleToFit => (width / cw).min(height / ch),
        Stretch::ScaleToFitX => width / cw,
        Stretch::ScaleToFitY => height / ch,
        Stretch::ScaleToFill => (width / cw).max(height / ch),
        _ => 1.0,
    };
    match w.stretch_dir {
        StretchDir::DownOnly => k.min(1.0),
        StretchDir::UpOnly => k.max(1.0),
        StretchDir::Both => k,
    }
}

pub(super) fn pad_w(w: &Widget) -> f64 {
    w.pad.l + w.pad.r
}

pub(super) fn pad_h(w: &Widget) -> f64 {
    w.pad.t + w.pad.b
}

/// A TextBlock's font as the text module takes it.
pub(super) fn font_info(w: &Widget, last_width: f64) -> FontInfo {
    FontInfo {
        typeface: w.typeface.clone().unwrap_or_default(),
        size: w.font_size,
        letter_spacing: w.letter_spacing,
        outline: w.outline,
        shadow: w.shadow_offset,
        wrap: crate::text::wrap_width(w.auto_wrap, last_width, w.wrap_at),
        separate_fill_alpha: w.separate_fill,
        even_digits: w.even_digits,
    }
}

/// The prepass: `scale` is the layout scale (the view's DPI x every ScaleBox's content scale
/// above). SScaleBox::CustomPrepass (exe 1417dec80) and GetRelativeLayoutScale (1417e2930): for a stretch that
/// depends on the area the child is prepassed at the incoming scale, the content scale is computed from that and
/// the area of the last arrange (none before the first: unset, layout scale 1), and the child is prepassed again at
/// the incoming scale x the content scale.
pub(super) fn measure(t: &mut Tree, fonts: &mut Fonts, w: WidgetId, scale: f64) {
    t.seen(w, scale);
    t.node_mut(w).text_scale = scale as f32 as f64;
    // SWidget::Prepass_Internal leaves a collapsed child out: nothing below it is measured.
    if t.widget(w).vis == Vis::Collapsed {
        let n = t.node_mut(w);
        n.dw = 0.0;
        n.dh = 0.0;
        return;
    }
    for c in t.widget(w).children.clone() {
        measure(t, fonts, c, scale);
    }
    let ty = t.node(w).ty;
    if ty == Ty::ScaleBox {
        let c = t.widget(w).children.iter().copied().find(|c| t.widget(*c).vis != Vis::Collapsed);
        let (cw, ch) = c.map_or((0.0, 0.0), |c| (t.node(c).dw, t.node(c).dh));
        let x = t.widget(w);
        let last = t.node(w).last;
        let k = match c {
            None => None,
            Some(_) if !x.stretch.needs_area() => Some(scale_box_scale(x, 0.0, 0.0, cw, ch)),
            Some(_) if last[0] >= 0.0 => Some(scale_box_scale(x, last[0], last[1], cw, ch)),
            Some(_) => None,
        };
        let n = t.node_mut(w);
        n.norm = [cw, ch];
        n.content_scale = k;
        if let (Some(c), Some(k)) = (c, k)
            && k != 1.0
            && k > 0.0
        {
            measure(t, fonts, c, scale * k);
        }
    }
    let kids = t.kids(w);
    let max_w = |t: &Tree| kids.iter().map(|c| t.node(*c).dw + pad_w(t.widget(*c))).fold(0.0, f64::max);
    let max_h = |t: &Tree| kids.iter().map(|c| t.node(*c).dh + pad_h(t.widget(*c))).fold(0.0, f64::max);
    let (dw, dh) = match ty {
        Ty::TextBlock => {
            // FSlateTextRun::Measure (exe 1417a6620): the shaped width plus the outline at both ends of the run and
            // |shadow X|. Each line is LineHeightPercentage x (GetMaxHeight above + below the baseline) tall
            // (FTextLayout::CreateLineViewBlocks).
            let x = t.widget(w);
            let f = font_info(x, t.node(w).w);
            let m = fonts.measure(&f, &x.shown_text(), t.node(w).text_scale);
            (
                (m.width + 2.0 * x.outline + x.shadow_offset[0].abs()).max(x.min_text_w),
                m.lines.len() as f64 * m.height * x.line_height,
            )
        }
        Ty::Image | Ty::Quad | Ty::Spacer => (t.widget(w).brush_w, t.widget(w).brush_h),
        Ty::CanvasPanel => {
            // SConstraintCanvas::ComputeDesiredSize: each child's auto or slot size, plus its offset where docked
            // to the left / top edge.
            let (mut dw, mut dh) = (0.0f64, 0.0f64);
            for &c in &kids {
                let x = t.widget(c);
                let [x0, y0, x1, y1] = x.anchors;
                let sw = if x.auto_size { t.node(c).dw } else { x.offsets.r };
                let sh = if x.auto_size { t.node(c).dh } else { x.offsets.b };
                let docked = |a: f64, b: f64| a == b && (a == 0.0 || a == 1.0);
                dw = dw.max(sw + if docked(x0, x1) { x.offsets.l.abs() } else { 0.0 });
                dh = dh.max(sh + if docked(y0, y1) { x.offsets.t.abs() } else { 0.0 });
            }
            (dw, dh)
        }
        Ty::ScaleBox => {
            // SScaleBox::ComputeDesiredSize (exe 1417cd750): a stretch that depends on the area reports the child's
            // normalised desired size (no slot padding; ScaleToFitX / ScaleToFitY scale the other axis by the
            // content scale), the others the compound widget's size x the content scale.
            let x = t.widget(w);
            let n = t.node(w);
            match kids.first() {
                None => (0.0, 0.0),
                Some(_) if x.stretch.needs_area() => {
                    let k = n.content_scale.filter(|k| *k != 0.0);
                    (
                        n.norm[0] * if x.stretch == Stretch::ScaleToFitY { k.unwrap_or(1.0) } else { 1.0 },
                        n.norm[1] * if x.stretch == Stretch::ScaleToFitX { k.unwrap_or(1.0) } else { 1.0 },
                    )
                }
                Some(&c) => {
                    let k = n.content_scale.unwrap_or(1.0);
                    ((t.node(c).dw + pad_w(t.widget(c))) * k, (t.node(c).dh + pad_h(t.widget(c))) * k)
                }
            }
        }
        Ty::CircularThrobber => (2.0 * t.widget(w).radius, 2.0 * t.widget(w).radius),
        Ty::Throbber => {
            // a row of pieces, each an SBorder (padding 2) around the piece image
            let x = t.widget(w);
            (f64::from(x.pieces) * (x.brush_w + 4.0), x.brush_h + 4.0)
        }
        Ty::GridPanel => {
            // SGridPanel::ComputeDesiredSize: the sum of the desired cell sizes (grid_cells)
            grid_cells(t, w, &kids);
            let n = t.node(w);
            (n.grid_cols.iter().sum(), n.grid_rows.iter().sum())
        }
        Ty::ScrollBox if t.widget(w).horiz => {
            // SScrollPanel::ComputeDesiredSize (horizontal): the children's widths with their padding summed, the
            // tallest; SScrollBox's vertical box adds the bar's row under it.
            // Unverified, as the arrange below.
            (kids.iter().map(|c| t.node(*c).dw + pad_w(t.widget(*c))).sum(), max_h(t) + t.widget(w).bar_h)
        }
        Ty::UniformGridPanel => {
            // SUniformGridPanel::ComputeDesiredSize: columns x rows cells of the largest child's desired size plus the
            // panel's slot padding (at least the minimum slot size).
            // Unverified: from the engine's source, the exe's SUniformGridPanel is not decoded.
            let x = t.widget(w);
            let p = x.slot_pad;
            let cw = kids.iter().map(|c| (t.node(*c).dw + p.l + p.r).max(x.min_slot[0])).fold(0.0, f64::max);
            let ch = kids.iter().map(|c| (t.node(*c).dh + p.t + p.b).max(x.min_slot[1])).fold(0.0, f64::max);
            let cols = kids.iter().map(|c| t.widget(*c).col + 1).max().unwrap_or(0).max(0);
            let rows = kids.iter().map(|c| t.widget(*c).row + 1).max().unwrap_or(0).max(0);
            (cw * f64::from(cols), ch * f64::from(rows))
        }
        Ty::WrapBox => {
            // SWrapBox::ComputeDesiredSize: the lines' extent at the wrap width (the last allotted width when that is
            // the wrap width)
            let x = t.widget(w);
            let wrap = if x.wrap_size >= 0.0 { x.wrap_size } else { t.node(w).w };
            wrap_lines(t, w, &kids, wrap, None)
        }
        Ty::VerticalBox | Ty::ScrollBox => (max_w(t), kids.iter().map(|c| t.node(*c).dh + pad_h(t.widget(*c))).sum()),
        Ty::HorizontalBox => (kids.iter().map(|c| t.node(*c).dw + pad_w(t.widget(*c))).sum(), max_h(t)),
        _ => {
            // Overlay, SizeBox, user widgets, invalidation / retainer boxes.
            let (mut dw, mut dh) = (max_w(t), max_h(t));
            let x = t.widget(w);
            // SBox::ComputeDesiredSize: a box whose child is Collapsed has no desired size at all; a box without a
            // child keeps its overrides and minimums.
            // Unverified: from the 4.26 engine source (SBox.cpp), the exe's SBox is not decoded.
            if ty == Ty::SizeBox && !(!x.children.is_empty() && kids.is_empty()) {
                // SBox::ComputeDesiredSizeForBox: an override wins; otherwise the child's size clamped up to the
                // minimum, then down to the maximum.
                if !x.w_override.is_nan() {
                    dw = x.w_override;
                } else {
                    if !x.min_w.is_nan() {
                        dw = dw.max(x.min_w);
                    }
                    if !x.max_w.is_nan() {
                        dw = dw.min(x.max_w);
                    }
                }
                if !x.h_override.is_nan() {
                    dh = x.h_override;
                } else {
                    if !x.min_h.is_nan() {
                        dh = dh.max(x.min_h);
                    }
                    if !x.max_h.is_nan() {
                        dh = dh.min(x.max_h);
                    }
                }
                // (the port's own) a box kept at an aspect grows on its short side to it: fillPage's box, whose
                // minimum and maximum have that aspect, so the grown side stays within its maximum. Not in SBox.
                if x.keep_aspect > 0.0 && x.w_override.is_nan() && x.h_override.is_nan() && dw > 0.0 && dh > 0.0 {
                    let wide = dh * x.keep_aspect;
                    if dw < wide * (1.0 - 1e-6) {
                        dw = wide;
                    } else if dw > wide * (1.0 + 1e-6) {
                        dh = dw / x.keep_aspect;
                    }
                }
            }
            (dw, dh)
        }
    };
    let n = t.node_mut(w);
    n.dw = dw;
    n.dh = dh;
}

/// SGridPanel::ComputeDesiredCellSizes: per column and row the largest (desired size + padding) / span of the
/// children that span it, with one more entry of 0 at the end (the partial sums' total). The counts come from every
/// slot, a collapsed one too (SGridPanel::NotifySlotChanged).
pub(super) fn grid_cells(t: &mut Tree, w: WidgetId, kids: &[WidgetId]) {
    let (mut nc, mut nr) = (0usize, 0usize);
    for &c in &t.widget(w).children {
        let x = t.widget(c);
        nc = nc.max(usize::try_from(x.col + x.col_span).unwrap_or(0));
        nr = nr.max(usize::try_from(x.row + x.row_span).unwrap_or(0));
    }
    // (the node's vectors of the last measure, written again)
    let n = t.node_mut(w);
    let (mut cols, mut rows) = (std::mem::take(&mut n.grid_cols), std::mem::take(&mut n.grid_rows));
    cols.clear();
    cols.resize(nc + 1, 0.0);
    rows.clear();
    rows.resize(nr + 1, 0.0);
    for &c in kids {
        let x = t.widget(c);
        let cw = (t.node(c).dw + pad_w(x)) / f64::from(x.col_span);
        let ch = (t.node(c).dh + pad_h(x)) / f64::from(x.row_span);
        for i in x.col..x.col + x.col_span {
            if let Some(v) = usize::try_from(i).ok().and_then(|i| cols.get_mut(i)) {
                *v = v.max(cw);
            }
        }
        for i in x.row..x.row + x.row_span {
            if let Some(v) = usize::try_from(i).ok().and_then(|i| rows.get_mut(i)) {
                *v = v.max(ch);
            }
        }
    }
    let n = t.node_mut(w);
    n.grid_cols = cols;
    n.grid_rows = rows;
}

/// SGridPanel CalculateStretchedCellSizes and ComputePartialSums: a cell of fill coefficient 0 keeps its desired
/// size, the others share what is left of the allotted size by coefficient; then each entry becomes the offset of its
/// cell (the last one the total).
pub(super) fn stretch_cells(cells: &[f64], fill: &[f64], allotted: f64, out: &mut Vec<f64>) {
    let k = |i: usize| fill.get(i).copied().unwrap_or(0.0);
    let (mut total, mut fixed) = (0.0, 0.0);
    for (i, c) in cells.iter().enumerate() {
        if k(i) == 0.0 {
            fixed += c;
        }
        total += k(i);
    }
    let free = (allotted - fixed).max(0.0);
    let mut sum = 0.0;
    out.clear();
    for (i, c) in cells.iter().enumerate() {
        let size = if k(i) > 0.0 { if total > 0.0 { k(i) / total * free } else { 0.0 } } else { *c };
        out.push(sum);
        sum += size;
    }
}

/// A WrapBox slot placed: the child, its slot's x and y, the slot's width and its line's height.
pub(super) type WrapSlot = (WidgetId, f64, f64, f64, f64);

/// SWrapBox's FChildArranger: the children in lines, each in a slot of its desired size plus its slot padding; a
/// child whose right bound passes the wrap width starts the next line (never the first of a line); the slots are
/// InnerSlotPadding apart and a line's slots take its tallest one's height. Returns the extent; each slot into
/// `out` when given (cleared first).
// Unverified: from the 4.26 engine source, the exe's SWrapBox is not decoded; bFillEmptySpace and bForceNewLine of a
// slot are not modelled (the bundle's one wrap box has neither).
pub(super) fn wrap_lines(
    t: &Tree,
    w: WidgetId,
    kids: &[WidgetId],
    wrap: f64,
    mut out: Option<&mut Vec<WrapSlot>>,
) -> (f64, f64) {
    let pad = t.widget(w).wrap_pad;
    let (mut x, mut y, mut line_h, mut right) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    // (the line's slots are the last `line` of `out`: their y and height are set when it ends)
    let mut line = 0usize;
    let end_line = |out: &mut Option<&mut Vec<WrapSlot>>, line: usize, y: f64, line_h: f64| {
        if let Some(o) = out {
            let n = o.len();
            for s in &mut o[n - line..] {
                (s.2, s.4) = (y, line_h);
            }
        }
    };
    if let Some(o) = &mut out {
        o.clear();
    }
    for &c in kids {
        let cw = t.node(c).dw + pad_w(t.widget(c));
        let ch = t.node(c).dh + pad_h(t.widget(c));
        if line > 0 && x + cw > wrap {
            end_line(&mut out, line, y, line_h);
            line = 0;
            x = 0.0;
            y += line_h + pad[1];
            line_h = 0.0;
        }
        if let Some(o) = &mut out {
            o.push((c, x, 0.0, cw, 0.0));
        }
        line += 1;
        right = right.max(x + cw);
        x += cw + pad[0];
        line_h = line_h.max(ch);
    }
    end_line(&mut out, line, y, line_h);
    (right, y + line_h)
}

/// AlignChild (LayoutUtils.h, as inlined in SOverlay::OnArrangeChildren, exe 1416c7870): the size is the desired
/// size clamped to the area less the padding; a centred child sits at (area - size) / 2 + leading - trailing
/// padding. Returns (offset, size).
pub(super) fn align(mode: u8, allotted: f64, m0: f64, m1: f64, desired: f64) -> (f64, f64) {
    let avail = allotted - m0 - m1;
    if mode == 3 {
        return (m0, avail);
    }
    let size = desired.min(avail);
    let o = match mode {
        1 => (allotted - size) * 0.5 + m0 - m1,
        2 => allotted - m1 - size,
        _ => m0,
    };
    (o, size)
}

pub(super) fn place(t: &mut Tree, w: WidgetId, x: f64, y: f64, width: f64, height: f64) {
    // (an auto-wrapping text's and a wrap box's measure read the width of the last arrange)
    let k = &t.widgets[w.index()];
    let reads_width = match t.node(w).ty {
        Ty::TextBlock => k.auto_wrap,
        Ty::WrapBox => k.wrap_size < 0.0,
        _ => false,
    };
    let n = t.node_mut(w);
    let moved = reads_width && n.w.to_bits() != width.to_bits();
    n.arranged = None;
    n.x = x;
    n.y = y;
    n.w = width;
    n.h = height;
    if moved {
        t.invalidate(w);
    }
}

/// A ScrollBox's largest offset set and its offset kept inside it (an output of the arrange, not a write that lays
/// it out again: its layout key takes the clamped offset); the offset.
pub(super) fn clamp_scroll(t: &mut Tree, w: WidgetId, max: f64) -> f64 {
    let i = w.index();
    let x = &mut t.widgets[i];
    x.scroll_max = max;
    x.scroll = x.scroll.max(0.0).min(max);
    if let Some(k) = &mut t.nodes[i].key {
        k.scroll = x.scroll.to_bits();
    }
    x.scroll
}

pub(super) fn arrange(t: &mut Tree, w: WidgetId, x: f64, y: f64, width: f64, height: f64) {
    place(t, w, x, y, width, height);
    let kids = t.kids(w);
    match t.node(w).ty {
        Ty::VerticalBox | Ty::HorizontalBox => {
            let vert = t.node(w).ty == Ty::VerticalBox;
            let main_pad = |c: &Widget| if vert { pad_h(c) } else { pad_w(c) };
            let main = |t: &Tree, c: WidgetId| {
                let x = t.widget(c);
                if vert { t.node(c).dh + pad_h(x) } else { t.node(c).dw + pad_w(x) }
            };
            let fixed: f64 =
                kids.iter().map(|&c| if t.widget(c).fill != 0.0 { main_pad(t.widget(c)) } else { main(t, c) }).sum();
            let weights: f64 = kids.iter().map(|c| t.widget(*c).fill).sum();
            let free = ((if vert { height } else { width }) - fixed).max(0.0);
            let mut at = 0.0;
            for c in kids {
                let x = t.widget(c);
                let span = if x.fill != 0.0 { free * x.fill / weights + main_pad(x) } else { main(t, c) };
                let (dw, dh) = (t.node(c).dw, t.node(c).dh);
                if vert {
                    let (ox, sw) = align(h_axis(x.h_align), width, x.pad.l, x.pad.r, dw);
                    let (oy, sh) = align(v_axis(x.v_align), span, x.pad.t, x.pad.b, dh);
                    arrange(t, c, ox, at + oy, sw, sh);
                } else {
                    let (ox, sw) = align(h_axis(x.h_align), span, x.pad.l, x.pad.r, dw);
                    let (oy, sh) = align(v_axis(x.v_align), height, x.pad.t, x.pad.b, dh);
                    arrange(t, c, at + ox, oy, sw, sh);
                }
                at += span;
            }
        }
        Ty::ScrollBox if t.widget(w).horiz => {
            // SScrollPanel::OnArrangeChildren (horizontal, ArrangeChildHorizontalAndReturnOffset): each child gets its
            // desired width, laid along x from -the scroll offset, and is aligned in the panel's height by its slot
            // (AlignChild<Orient_Vertical>: VAlign and the top / bottom padding). The panel is the box less the bar's
            // row under it (SScrollBox::ConstructHorizontalLayout: an SVerticalBox of the panel, fill, and the bar,
            // auto height).
            // Unverified: from the 4.26 source, the exe's SScrollBox / SScrollPanel are not decoded; the panel's 1
            // unit end padding and overscroll are not modelled.
            let total: f64 = kids.iter().map(|&c| t.node(c).dw + pad_w(t.widget(c))).sum();
            let panel_h = (height - t.widget(w).bar_h).max(0.0);
            let max = (total - width).max(0.0);
            let mut at = -clamp_scroll(t, w, max);
            for c in kids {
                let k = t.widget(c);
                let (oy, sh) = align(v_axis(k.v_align), panel_h, k.pad.t, k.pad.b, t.node(c).dh);
                let (dw, pl, pr) = (t.node(c).dw, k.pad.l, k.pad.r);
                arrange(t, c, at + pl, oy, dw, sh);
                at += dw + pl + pr;
            }
        }
        Ty::ScrollBox => {
            // SScrollPanel::OnArrangeChildren (vertical): each child gets its desired height, stacked from -the scroll
            // offset; the offset is kept inside the content.
            // Unverified: from the engine's public behaviour, the exe's SScrollBox is not decoded (the scroll bar,
            // overscroll and animated wheel scrolling are menu/scroll.rs's or not modelled).
            let total: f64 = kids.iter().map(|&c| t.node(c).dh + pad_h(t.widget(c))).sum();
            let max = (total - height).max(0.0);
            let mut at = -clamp_scroll(t, w, max);
            for c in kids {
                let k = t.widget(c);
                let (ox, sw) = align(h_axis(k.h_align), width, k.pad.l, k.pad.r, t.node(c).dw);
                let (dh, pt, pb) = (t.node(c).dh, k.pad.t, k.pad.b);
                arrange(t, c, ox, at + pt, sw, dh);
                at += dh + pt + pb;
            }
        }
        Ty::GridPanel => {
            // SGridPanel::OnArrangeChildren: the desired cell sizes of the measure stretched by the fill coefficients,
            // made partial sums; a child gets the cells it spans and is aligned in them with its padding.
            // Unverified: from the engine's source, the exe's SGridPanel is not decoded; Nudge is not modelled. The
            // children stand in Layer order (Tree::add).
            // (the node's vectors of the last arrange, written again)
            let n = t.node_mut(w);
            let (mut cols, mut rows) = (std::mem::take(&mut n.grid_x), std::mem::take(&mut n.grid_y));
            {
                let x = t.widget(w);
                stretch_cells(&t.node(w).grid_cols, &x.col_fill, width, &mut cols);
                stretch_cells(&t.node(w).grid_rows, &x.row_fill, height, &mut rows);
            }
            for c in kids {
                let k = t.widget(c);
                let at = |v: &[f64], i: i32| usize::try_from(i).ok().and_then(|i| v.get(i)).copied().unwrap_or(0.0);
                let (x0, y0) = (at(&cols, k.col), at(&rows, k.row));
                let (cw, ch) = (at(&cols, k.col + k.col_span) - x0, at(&rows, k.row + k.row_span) - y0);
                let (ox, sw) = align(h_axis(k.h_align), cw, k.pad.l, k.pad.r, t.node(c).dw);
                let (oy, sh) = align(v_axis(k.v_align), ch, k.pad.t, k.pad.b, t.node(c).dh);
                arrange(t, c, x0 + ox, y0 + oy, sw, sh);
            }
            let n = t.node_mut(w);
            n.grid_x = cols;
            n.grid_y = rows;
        }
        Ty::WrapBox => {
            let wrap = if t.widget(w).wrap_size >= 0.0 { t.widget(w).wrap_size } else { width };
            // (the tree's slot list, taken while the children arrange: a wrap box inside makes its own)
            let mut slots = std::mem::take(&mut t.wrap_slots);
            wrap_lines(t, w, &kids, wrap, Some(&mut slots));
            for &(c, sx, sy, sw, sh) in &slots {
                let k = t.widget(c);
                let (ox, cw) = align(h_axis(k.h_align), sw, k.pad.l, k.pad.r, t.node(c).dw);
                let (oy, ch) = align(v_axis(k.v_align), sh, k.pad.t, k.pad.b, t.node(c).dh);
                arrange(t, c, sx + ox, sy + oy, cw, ch);
            }
            t.wrap_slots = slots;
        }
        Ty::UniformGridPanel => {
            // SUniformGridPanel::OnArrangeChildren: the area in equal cells; a child is aligned in its cell with the
            // panel's slot padding.
            let cols = kids.iter().map(|c| t.widget(*c).col + 1).max().unwrap_or(1).max(1);
            let rows = kids.iter().map(|c| t.widget(*c).row + 1).max().unwrap_or(1).max(1);
            let (cw, ch) = (width / f64::from(cols), height / f64::from(rows));
            let p = t.widget(w).slot_pad;
            for c in kids {
                let k = t.widget(c);
                let (ox, sw) = align(h_axis(k.h_align), cw, p.l, p.r, t.node(c).dw);
                let (oy, sh) = align(v_axis(k.v_align), ch, p.t, p.b, t.node(c).dh);
                arrange(t, c, cw * f64::from(k.col) + ox, ch * f64::from(k.row) + oy, sw, sh);
            }
        }
        Ty::CanvasPanel => {
            // SConstraintCanvas::ArrangeChildren: a stretched axis spans its anchors minus the offsets; otherwise
            // the child sits at anchor + offset - alignment x size, sized by its desired size (auto) or the slot
            // size.
            for c in kids {
                let x = t.widget(c);
                let [x0, y0, x1, y1] = x.anchors;
                let o = x.offsets;
                let sw = if x.auto_size { t.node(c).dw } else { o.r };
                let sh = if x.auto_size { t.node(c).dh } else { o.b };
                let (cx, cw) = if x0 != x1 {
                    let cx = x0 * width + o.l;
                    (cx, x1 * width - cx - o.r)
                } else {
                    (x0 * width + o.l - sw * x.align[0], sw)
                };
                let (cy, ch) = if y0 != y1 {
                    let cy = y0 * height + o.t;
                    (cy, y1 * height - cy - o.b)
                } else {
                    (y0 * height + o.t - sh * x.align[1], sh)
                };
                arrange(t, c, cx, cy, cw, ch);
            }
        }
        Ty::ScaleBox => {
            // SScaleBox::OnArrangeChildren (exe 1417e8750): the scale is the prepass's content scale, or computed
            // from this area when that is unset. Stretch Fill gives the child the area; otherwise the child is
            // aligned with its desired size x the scale and keeps its desired size, a Fill alignment taking the
            // area / scale (the padding only moves it), under a layout scale. The area is remembered (OnPaint
            // 1417f63f0) for the next prepass.
            let n = t.node_mut(w);
            let moved = n.last.map(f64::to_bits) != [width.to_bits(), height.to_bits()];
            n.last = [width, height];
            if moved {
                t.invalidate(w);
            }
            let Some(&c) = kids.first() else { return };
            let (cdw, cdh) = (t.node(c).dw, t.node(c).dh);
            let k = t.node(w).content_scale.unwrap_or_else(|| scale_box_scale(t.widget(w), width, height, cdw, cdh));
            if t.widget(w).stretch == Stretch::Fill {
                arrange(t, c, 0.0, 0.0, width, height);
                t.node_mut(c).ls = k;
                return;
            }
            // AlignChild as inlined there: the scaled desired size is not clamped to the area.
            let off = |mode: u8, allotted: f64, m0: f64, m1: f64, size: f64| match mode {
                1 => (allotted - size) * 0.5 + m0 - m1,
                2 => allotted - size - m1,
                _ => m0,
            };
            let x = t.widget(c);
            let (ha, va) = (h_axis(x.h_align), v_axis(x.v_align));
            let ox = off(ha, width, x.pad.l, x.pad.r, cdw * k);
            let oy = off(va, height, x.pad.t, x.pad.b, cdh * k);
            arrange(t, c, ox, oy, if ha == 3 { width / k } else { cdw }, if va == 3 { height / k } else { cdh });
            t.node_mut(c).ls = k;
        }
        _ => {
            for c in kids {
                let x = t.widget(c);
                let (ox, sw) = align(h_axis(x.h_align), width, x.pad.l, x.pad.r, t.node(c).dw);
                let (oy, sh) = align(v_axis(x.v_align), height, x.pad.t, x.pad.b, t.node(c).dh);
                arrange(t, c, ox, oy, sw, sh);
            }
        }
    }
}
