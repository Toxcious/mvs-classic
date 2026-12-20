//! Finn_Shop's world-space widgets: its four WidgetComponents and its Price / PriceShadow texts, drawn by the
//! HUD before the screen layer's widgets.

use mvs_sim::World;
use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::actors::{ActorId, ActorRef};
use mvs_sim::chars::finn::state::finn_of;

use crate::bundle::{Bundle, Rgba};
use crate::element::{DrawEffects, Element, ElementList, PaintGeometry, TextEl};
use crate::hud::common;
use crate::hud::input_label::InputLabels;
use crate::slate::{Geometry, Tree, WidgetId, instantiate, layout_widget, paint_widget};
use crate::text::{FontInfo, Fonts};

const WIDGETS: [&str; 4] = ["UI_Finn_Shop_Cancel", "UI_Finn_Shop_Boots", "UI_Finn_Shop_Armor_Buns", "UI_Finn_Shop_BMO"];
const REL_X: [f64; 4] = [-150.0, -50.0, 50.0, 150.0];
const DRAW_SIZE: f64 = 500.0;
/// Finn_Shop CDO CantBuyTint.
const CANT_BUY_TINT: f64 = 0.75;
/// Finn_Shop CDO UnselectedOpacity.
const UNSELECTED_OPACITY: f64 = 0.5;
const CAN_BUY: Rgba = [1.0, 1.0, 1.0, 1.0];
const CANT_BUY: Rgba = [CANT_BUY_TINT, CANT_BUY_TINT, CANT_BUY_TINT, 1.0];
/// Finn_Shop CDO CanAffordColor FFF300 and CantAffordColor FF0000 (sRGB bytes), linear.
const CAN_AFFORD: Rgba = [1.0, 0.896269, 0.0, 1.0];
const CANT_AFFORD: Rgba = [1.0, 0.0, 0.0, 1.0];
/// PriceShadow_GEN_VARIABLE TextRenderColor (0, 0, 0, 153).
const SHADOW: Rgba = [0.0, 0.0, 0.0, 153.0 / 255.0];
/// Price_GEN_VARIABLE / PriceShadow_GEN_VARIABLE RelativeLocation (X, Y, Z), under the Capsule.
const PRICE_REL: [f64; 3] = [50.0, 0.000_121_974_71, 100.0];
const SHADOW_REL: [f64; 3] = [54.0, -1.0, 96.0];
/// The texts' line height, cm: WorldSize 24 x RelativeScale3D 3.
// Unverified: TextRenderComponent's WorldSize is not set by the class (the C++ default, not read in the exe); 24 is
// the TS's value, taken as the line's height (ascent + descent).
const LINE_CM: f64 = 24.0 * 3.0;
/// The texts' layout size, points: a 96 pixel em, stretched to the line's height on screen.
const PRICE_PT: f64 = 72.0;
/// The face the texts are drawn in (a PFG typeface's font face).
const PRICE_FACE: &str = "TT_Norms_Pro_ExtraBold_Italic";

/// One shop as the last World step left it.
#[derive(Clone, Copy, Debug)]
struct Seen {
    x: f64,
    y: f64,
    /// The root's scale (the sim's size scale): the widgets' places and scales.
    k: f64,
    selection: i32,
    affordable: [bool; 4],
    prices: [f64; 4],
    /// The selection changed since the shop was first seen: the price text is in its plain form.
    moved: bool,
}

/// A shop's selection when the HUD first saw it, and whether it has changed since.
#[derive(Clone, Copy, Debug)]
struct First {
    id: ActorId,
    selection: i32,
    moved: bool,
}

/// One of the four widgets.
#[derive(Debug)]
struct Slot {
    t: Tree,
    root: WidgetId,
    backing: WidgetId,
}

/// FinnShopWidgets: CancelWidget, BootsWidget, ArmorBunsWidget and BmoWidget:
/// Space World (the class default; DrawSize the class default 500 x 500, pivot 0.5), under the Capsule at relative X
/// -150, -50, 50, 150 (Y within 0.001, Z 0), yaw 90, scale 0.5, bVisible false; the actor's rotation is yaw -90 (@15,
/// @109, and again on a facing change @13819), so each quad faces +X with its slots along the screen, Cancel on the
/// left. Each holds a UI_Finn_Shop_* tree: a CanvasPanel whose centred Overlay (offset -128, -128) holds a 256 x 256
/// Backing image (Finn_Shop_Cancel / Finn_Shop_Boot / Finn_Shop_Armor_Buns / Finn_Shop_BMO). Their IntroFlash and
/// LoopingRotate animations are never played (no graph plays them; LoopingRotate names a Rotator the trees lack).
/// Shown with the shop's widgets (@211-313: FinnShopFields.visible). The per-slot pass (@1196-2494, from BeginPlay and
/// UpdateSelectionMulticast): SetTintColorAndOpacity(RGB = affordable ? 1 : CantBuyTint 0.75, A = selected ? 1 :
/// UnselectedOpacity 0.5) and SetRelativeScale3D(selected ? 0.5 : 0.25).
/// Drawn before the screen layer's widgets: each widget painted through the affine map the camera's projection gives
/// its quad (its centre and two edge points).
/// Price and PriceShadow (TextRenderComponents under the Capsule, Font Norms-ExtraboldItalic-Cached, EHTA_Center,
/// top aligned (the default), yaw 90 (the world's yaw 0: read from +X), scale 3, bVisible false) at (50, 0, 100) /
/// (54, -1, 96), shown with the widgets (@143-177). The text: BeginPlay @7166-7298 Conv_IntToText(the Boots price x
/// 100, grouping true @7208: "1,100"); each selection change @11383-12312 Conv_IntToString(prices[selection] x 100)
/// ("1100"), an empty text for Cancel (@11410). Price's colour CanAffordColor / CantAffordColor by whether the wallet
/// covers the selected price (@6888, @13031: the sim's `affordable`); PriceShadow keeps its template colour.
// Deviation: the texts are drawn over the scene beneath the widgets (the oracle's order: its texts were in the
// translucent pass, its widgets over the scene), in TT_Norms_Pro_ExtraBold_Italic through the HUD's fonts:
// Norms-ExtraboldItalic-Cached's own glyph pages are not imported and DefaultTextMaterialOpaque is not read.
// Unverified: the BeginPlay form is kept until the HUD sees the selection change (a selection event that leaves it
// where it was is not seen).
// Deviation: the quads are drawn over the scene rather than as translucent world quads (a fighter in front of them
// does not cover them); the DrawSize 500 x 500 is the class default; the component tint is taken as a multiply of
// the widget's picture (the Backing's colour here; the build's Widget3DPassThrough material is not read).
#[derive(Debug, Default)]
pub(crate) struct FinnShops {
    slots: Vec<Slot>,
    laid: bool,
    seen: Vec<Seen>,
    first: Vec<First>,
    /// The bundle's typeface of PRICE_FACE (empty: the default typeface).
    face: String,
}

impl FinnShops {
    /// None: the bundle lacks the widgets.
    pub(crate) fn new(b: &Bundle) -> Option<FinnShops> {
        if !WIDGETS.iter().all(|n| b.widgets.contains_key(*n)) {
            return None;
        }
        let slots = WIDGETS
            .iter()
            .map(|n| {
                let t = instantiate(b, n, n);
                let (root, backing) = (t.root(), t.find("Backing"));
                Slot { t, root, backing }
            })
            .collect();
        let face = b
            .typefaces
            .iter()
            .find(|(_, path)| path.rsplit('/').next() == Some(PRICE_FACE))
            .map(|(name, _)| name.clone())
            .unwrap_or_default();
        Some(FinnShops { slots, laid: false, seen: Vec::new(), first: Vec::new(), face })
    }

    /// After each World step: the shown shops.
    pub(crate) fn observe(&mut self, w: &World, _now: f64, _real: f64, _inputs: &mut InputLabels, _order: &mut u64) {
        self.seen.clear();
        let mut live = Vec::new();
        for f in w.all_ids() {
            let Some(ActorRef::Actor(id)) = finn_of(w, f).and_then(|s| s.shop) else { continue };
            let Some(a) = w.actors.actors.get(id) else { continue };
            let WorldActorState::FinnShop(s) = &a.state else { continue };
            if a.dead {
                continue;
            }
            let first = match self.first.iter().find(|x| x.id == id) {
                Some(x) => First { moved: x.moved || x.selection != s.selection, ..*x },
                None => First { id, selection: s.selection, moved: false },
            };
            live.push(first);
            if !s.visible {
                continue;
            }
            self.seen.push(Seen {
                x: f64::from(s.x),
                y: f64::from(s.y),
                k: f64::from(a.size_scale.unwrap_or(1.0)),
                selection: s.selection,
                affordable: s.affordable,
                prices: s.prices.map(f64::from),
                moved: first.moved,
            });
        }
        self.first = live;
    }

    /// The world-space widgets, beneath the screen layer: the roots painted, by their place in `roots`.
    pub(crate) fn draw_world(
        &mut self,
        fonts: &mut Fonts,
        out: &mut ElementList,
        _dpi: f64,
        project: &dyn Fn([f64; 3]) -> Option<[f64; 2]>,
    ) -> Vec<usize> {
        let mut drawn = Vec::new();
        if self.seen.is_empty() || self.slots.is_empty() {
            return drawn;
        }
        if !self.laid {
            self.laid = true;
            for s in &mut self.slots {
                let root = s.root;
                layout_widget(&mut s.t, fonts, root, Geometry { pos: [0.0, 0.0], size: [DRAW_SIZE; 2] }, 1.0);
            }
        }
        for s in &self.seen {
            self.draw_price(fonts, out, s, project);
            for (i, rel) in REL_X.iter().enumerate() {
                let sel = s.selection == i as i32;
                let scale = if sel { 0.5 } else { 0.25 } * s.k;
                let h = (DRAW_SIZE / 2.0) * scale;
                // the actor at (0, -x, y) in UE; rel X along the actor's yaw -90: world -Y
                let cy = -s.x - rel * s.k;
                let cz = s.y;
                let (Some(c), Some(r), Some(b)) =
                    (project([0.0, cy, cz]), project([0.0, cy - h, cz]), project([0.0, cy, cz - h]))
                else {
                    continue;
                };
                let half = DRAW_SIZE / 2.0;
                let (ax, ay) = ((r[0] - c[0]) / half, (r[1] - c[1]) / half);
                let (bx, by) = ((b[0] - c[0]) / half, (b[1] - c[1]) / half);
                let w = &mut self.slots[i];
                let backing = w.backing;
                w.t.widget_mut(backing).color = if s.affordable[i] { CAN_BUY } else { CANT_BUY };
                let m = [ax, ay, bx, by, c[0] - half * ax - half * bx, c[1] - half * ay - half * by];
                paint_widget(&w.t, fonts, out, w.root, m, if sel { 1.0 } else { UNSELECTED_OPACITY });
                drawn.push(i);
            }
        }
        drawn
    }

    /// A shop's PriceShadow then Price, their top centres at the components' places.
    fn draw_price(
        &self,
        fonts: &mut Fonts,
        out: &mut ElementList,
        s: &Seen,
        project: &dyn Fn([f64; 3]) -> Option<[f64; 2]>,
    ) {
        let Some(slot) = usize::try_from(s.selection).ok().filter(|&i| (1..4).contains(&i)) else { return };
        let text = price_text(s.prices[slot] * 100.0, !s.moved);
        let info = FontInfo { typeface: self.face.clone(), size: PRICE_PT, ..FontInfo::default() };
        let m = fonts.measure(&info, &text, 1.0);
        if m.height <= 0.0 {
            return;
        }
        let run = fonts.shape(&info, &text, 1.0);
        // layout pixels to cm: the line LINE_CM high under the root's scale
        let cm = LINE_CM * s.k / m.height;
        let color = if s.affordable[slot] { CAN_AFFORD } else { CANT_AFFORD };
        for (rel, color) in [(SHADOW_REL, SHADOW), (PRICE_REL, color)] {
            // the actor at (0, -x, y) in UE, its yaw -90: relative (X, Y, Z) is world (Y, -X, Z); the text's u runs
            // along world -Y, its v down
            let (x, cy, z) = (rel[1] * s.k, -s.x - rel[0] * s.k, s.y + rel[2] * s.k);
            let left = cy + m.width / 2.0 * cm;
            let l = m.height;
            let (Some(o), Some(u), Some(v)) =
                (project([x, left, z]), project([x, left - l * cm, z]), project([x, left, z - l * cm]))
            else {
                continue;
            };
            let transform = [(u[0] - o[0]) / l, (u[1] - o[1]) / l, (v[0] - o[0]) / l, (v[1] - o[1]) / l, o[0], o[1]];
            let geometry = PaintGeometry { size: [m.width, m.height], transform };
            let el = TextEl { geometry, run: run.clone(), color, outline_color: [0.0; 4], material: None };
            let layer = i32::try_from(out.elements.len()).unwrap_or(i32::MAX);
            out.push(layer, None, DrawEffects::NONE, Element::Text(el));
        }
    }

    /// The screen layer's widgets: none.
    pub(crate) fn draw_screen(
        &mut self,
        _fonts: &mut Fonts,
        _out: &mut ElementList,
        _dpi: f64,
        _real: f64,
        _project: &dyn Fn([f64; 3]) -> Option<[f64; 2]>,
    ) -> Vec<usize> {
        Vec::new()
    }

    /// Each root the tape names, with its owner there.
    pub(crate) fn roots(&self) -> Vec<(&'static str, &Tree)> {
        self.slots.iter().map(|s| ("FinnShopWidgets", &s.t)).collect()
    }
}

/// A price x 100 as Conv_IntToText with digit grouping ("1,100", `grouped`) or Conv_IntToString ("1100").
fn price_text(v: f64, grouped: bool) -> String {
    let n = v.round() as i64;
    if grouped { common::grouped(n) } else { n.to_string() }
}

#[cfg(test)]
mod tests {
    use super::price_text;

    #[test]
    fn a_price_is_grouped_until_the_selection_changes() {
        assert_eq!(price_text(1100.0, true), "1,100");
        assert_eq!(price_text(1100.0, false), "1100");
        assert_eq!(price_text(500.0, true), "500");
        assert_eq!(price_text(1_234_567.0, true), "1,234,567");
    }
}
