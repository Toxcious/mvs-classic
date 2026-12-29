//! The menus' view: user widgets made into one tree.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---------- the menus' view: user widgets made into one tree ----------

/// The lowest and highest paint order of `kids`, 0 included.
pub(super) fn order_range(t: &Tree, kids: &[WidgetId]) -> (i32, i32) {
    let (mut lo, mut hi) = (0, 0);
    for &c in kids {
        let z = t.widget(c).paint_order;
        lo = lo.min(z);
        hi = hi.max(z);
    }
    (lo, hi)
}

impl Tree {
    /// A tree with no widget on bundle `b`: the menus' view makes its user widgets into it (`create`), each a root
    /// of its own until it is added to a parent.
    pub fn empty(b: &Bundle) -> Tree {
        Tree { refs: Arc::new(Refs::of(b)), scale: 1.0, ..Tree::default() }
    }

    /// CreateWidget of `class` named `name` into the tree, in no parent.
    pub fn create(&mut self, b: &Bundle, class: &str, name: &str) -> WidgetId {
        self.create_user(b, None, class, name)
    }

    /// A widget of type `kind` (a CanvasPanel) named `name` with the type's defaults, in no parent.
    pub fn create_plain(&mut self, b: &Bundle, kind: &str, name: &str) -> WidgetId {
        let empty = Value::Object(Default::default());
        let w = make_widget(b, kind, name, &empty, &empty, "");
        self.push(None, w, Node { ty: ty_of(kind), ..Node::default() })
    }

    /// The widget of node `n` (a widget type or a user class, its properties, slot and children: `new Widget(type,
    /// name, props, slotProps, slot)`) made into the tree, in no parent. A user class's controllers are not made
    /// (`MenuView::create` makes them).
    pub fn create_node(&mut self, b: &Bundle, n: &WData) -> WidgetId {
        let it = item_of(&mut self.recipes, b, n);
        self.stamp(&it, None)
    }

    /// The user widget class of `w` (a WBP_Quadrilateral's too), None for a plain widget.
    pub fn user_class(&self, w: WidgetId) -> Option<&str> {
        self.node(w).user.as_deref()
    }

    /// `w` and every widget under it, children before their parent.
    pub fn post_order(&self, w: WidgetId) -> Vec<WidgetId> {
        let mut out = Vec::new();
        self.post_order_into(w, &mut out);
        out
    }

    pub(super) fn post_order_into(&self, w: WidgetId, out: &mut Vec<WidgetId>) {
        for &c in &self.widget(w).children {
            self.post_order_into(c, out);
        }
        out.push(w);
    }

    /// `find_in` that answers None for a missing name.
    pub fn find_opt(&self, under: WidgetId, name: &str) -> Option<WidgetId> {
        self.lookup(under, under, name)
    }

    /// `child` put into `parent`'s children at `at` (the end when None or past it: Widget.add(child, at)).
    pub fn insert(&mut self, parent: WidgetId, child: WidgetId, at: Option<usize>) {
        self.remove(child);
        self.widget_mut(child).parent = Some(parent);
        let i = self.slot_index(parent, child, at);
        self.widget_mut(parent).children.insert(i, child);
        self.shape += 1;
    }

    /// The root of the subtree that holds `w`.
    pub fn top(&self, w: WidgetId) -> WidgetId {
        let mut r = w;
        while let Some(p) = self.widget(r).parent {
            r = p;
        }
        r
    }

    /// The widget names a cursor of its own (its Cursor property).
    pub fn has_cursor(&self, w: WidgetId) -> bool {
        self.node(w).cursor
    }

    /// WBP_Quadrilateral `w` made an outline by its owner: IsOutline and
    /// OutlineThickness written to its properties, then SetParameters' outline (`make_outline`).
    pub fn set_outline(&mut self, w: WidgetId, thickness: f64) {
        let i = self.at(w);
        let n = &mut self.nodes[i];
        if let Some(Value::Object(m)) = n.props.as_mut().map(Arc::make_mut) {
            m.insert("IsOutline".into(), Value::Bool(true));
            m.insert("OutlineThickness".into(), thickness.into());
        }
        let p = n.props.clone();
        make_outline(self.widget_mut(w), p.as_deref().unwrap_or(&NULL));
    }

    /// An owner's write of one property of user widget `w` (`props.<key> = v`), read by `w`'s controller later.
    pub fn set_prop(&mut self, w: WidgetId, key: &str, v: Value) {
        let i = self.at(w);
        if let Some(Value::Object(m)) = self.nodes[i].props.as_mut().map(Arc::make_mut) {
            m.insert(key.into(), v);
        }
    }

    /// The layout scale the last prepass measured `w` at (a text's wrapping and metrics use it).
    pub fn text_scale(&self, w: WidgetId) -> f64 {
        self.node(w).text_scale
    }

    /// The size the last layout arranged `w` at, Slate units.
    pub fn arranged_size(&self, w: WidgetId) -> [f64; 2] {
        let n = self.node(w);
        [n.w, n.h]
    }

    /// A WidgetSwitcher.
    pub fn is_switcher(&self, w: WidgetId) -> bool {
        self.node(w).ty == Ty::WidgetSwitcher
    }

    /// The widget count (ids run from 0 to it).
    pub fn len(&self) -> usize {
        self.widgets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.widgets.is_empty()
    }
}

/// Measure and arrange of the subtree `w` in `area` at the DPI `scale` (`layout` of one root). Each runs only
/// when running it would change something, so a layout skipped leaves what running it gives: the measure when its
/// last one was at another scale or no longer holds (an input below changed: a written widget's layout key,
/// `Tree::settle`; or an arrange changed a width or area it reads), the arrange when the measure ran, the area
/// changed or another root's arrange placed the widget since.
pub fn layout_widget(t: &mut Tree, fonts: &mut Fonts, w: WidgetId, area: Geometry, scale: f64) {
    layout_in(t, fonts, w, area, scale, false);
}

/// A fighter tag or target follows its projected position each frame.
pub(crate) fn layout_projected(t: &mut Tree, fonts: &mut Fonts, area: Geometry, scale: f64) {
    let root = t.root();
    layout_in(t, fonts, root, area, scale, true);
}

fn layout_in(t: &mut Tree, fonts: &mut Fonts, w: WidgetId, area: Geometry, scale: f64, projected: bool) {
    t.scale = scale;
    t.settle();
    let n = t.node(w);
    let measured = !n.dirty && n.measured_at == Some(scale.to_bits());
    let rect = [area.pos[0], area.pos[1], area.size[0], area.size[1]].map(f64::to_bits);
    if measured && n.arranged == Some(rect) {
        return;
    }
    // Child positions are relative to the root. When only its origin moves, paint
    // will carry them along. A collapsed root can have unmeasured children.
    if projected
        && measured
        && n.arranged.is_some_and(|last| last[2..] == rect[2..])
        && t.widget(w).parent.is_none()
        && t.widget(w).shown()
    {
        super::layout::place(t, w, area.pos[0], area.pos[1], area.size[0], area.size[1]);
    } else {
        if !measured {
            measure(t, fonts, w, scale);
        }
        arrange(t, w, area.pos[0], area.pos[1], area.size[0], area.size[1]);
    }
    t.laid_out(w, Some(rect));
}

/// Measure only of the subtree `w` (ForceLayoutPrepass): its desired size, Slate units. Run only when its last
/// measure was at another scale or no longer holds, as `layout_widget`'s.
pub fn measure_widget(t: &mut Tree, fonts: &mut Fonts, w: WidgetId, scale: f64) -> [f64; 2] {
    t.scale = scale;
    t.settle();
    let n = t.node(w);
    if n.dirty || n.measured_at != Some(scale.to_bits()) {
        measure(t, fonts, w, scale);
        t.laid_out(w, None);
    }
    t.desired_size(w)
}

/// The subtree `w`'s elements under the transform `m` (device pixels) at `opacity`, after its layout.
pub fn paint_widget(t: &Tree, fonts: &mut Fonts, out: &mut ElementList, w: WidgetId, m: [f64; 6], opacity: f64) {
    let mut p = Painter { t, fonts, out, painted: t.painted.borrow_mut(), zone: None, tint: [1.0; 3] };
    p.paint(w, &m, opacity, None);
}

/// The topmost widget of the subtree `w` at the device pixel (x, y) by the last paint: a shown,
/// hit-testable widget whose rect holds the point, children first in reverse paint order; a clipping widget's
/// children only inside it.
pub fn hit_test(t: &Tree, w: WidgetId, x: f64, y: f64) -> Option<WidgetId> {
    let wd = t.widget(w);
    if !wd.shown() || wd.vis == Vis::HitTestInvisible {
        return None;
    }
    let p = t.painted(w)?;
    let m = p.transform;
    let det = m[0] * m[3] - m[1] * m[2];
    if det == 0.0 {
        return None;
    }
    let (dx, dy) = (x - m[4], y - m[5]);
    let lx = (m[3] * dx - m[2] * dy) / det;
    let ly = (m[0] * dy - m[1] * dx) / det;
    let n = t.node(w);
    let inside = lx >= 0.0 && ly >= 0.0 && lx < n.w && ly < n.h;
    if wd.clip && !inside {
        return None;
    }
    let kids = if n.ty == Ty::WidgetSwitcher { t.kids(w) } else { wd.children.clone() };
    let (lo, hi) = order_range(t, &kids);
    let mut z = Some(hi);
    while let Some(at) = z {
        let mut next: Option<i32> = None;
        for &c in kids.iter().rev() {
            let k = t.widget(c).paint_order;
            if k == at {
                if let Some(r) = hit_test(t, c, x, y) {
                    return Some(r);
                }
            } else if k < at && next.is_none_or(|q| k > q) {
                next = Some(k);
            }
        }
        if lo == hi {
            break;
        }
        z = next;
    }
    (inside && wd.vis == Vis::Visible).then_some(w)
}

/// UI_Functions.IsVisibleInHierarchy: `w` and every ancestor shown, each the active
/// child of a WidgetSwitcher parent.
pub fn visible_in_hierarchy(t: &Tree, w: WidgetId) -> bool {
    t.at(w);
    let mut links = t.links.borrow_mut();
    links.update(&t.widgets, &t.nodes);
    let up = &links.up;
    let mut c = w.i;
    loop {
        let l = up[c as usize];
        if !l.shown {
            return false;
        }
        if l.parent == NO_LINK {
            return true;
        }
        let a = up[l.parent as usize].active;
        if a != ANY_CHILD && a != c {
            return false;
        }
        c = l.parent;
    }
}
