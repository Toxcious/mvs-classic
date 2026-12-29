//! The Slate subset: a widget class instantiated as a tree, its
//! measure and arrange, its widget animations, and its paint into an element list.
//!
//! Layout follows Slate: Overlay and box slots align a child inside the slot area minus padding, clamping a non-Fill
//! child to the space it gets; box panels give Automatic slots their desired size and share what is left between
//! Fill slots by weight. UMG slot defaults: padding 0, box size Automatic, alignment Left / Top for UOverlaySlot,
//! Center / Center for UScaleBoxSlot and UButtonSlot, Fill / Fill otherwise (the bundle stores only values that
//! differ). Render transforms (FWidgetTransform) apply scale, shear, rotation, then translation about the pivot,
//! after layout and without affecting it. Collapsed takes no space; Hidden keeps its space and draws nothing.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde_json::Value;

use crate::bundle::{AnimData, Bundle, Channel, Rgba, Section, WData};
use crate::element::{
    BlurEl, BoxEl, DrawEffects, Element, ElementList, MaterialEl, MeshEl, MeshVertex, PaintGeometry, RetainedEl,
    TextEl, Zone,
};
pub use crate::text::Justify;
use crate::text::{FontInfo, Fonts, GlyphPart, ShapedRun};

mod animate;
mod instantiate;
mod layout;
mod paint;
mod view_tree;
pub use animate::*;
pub use instantiate::*;
pub use layout::*;
pub use paint::*;
pub use view_tree::*;

/// A widget of a tree: its index and the index's generation. `Tree::destroy` gives an index back with its generation
/// moved on, so an id kept past its widget's end never names the widget made under the index next (a lookup of it
/// panics; `Tree::alive` answers false).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct WidgetId {
    i: u32,
    g: u32,
}

impl WidgetId {
    /// No widget: an id no tree hands out.
    pub const NONE: WidgetId = WidgetId { i: u32::MAX, g: u32::MAX };

    /// The index (a tree's ids are dense indices, one freed taken again).
    pub fn index(self) -> usize {
        self.i as usize
    }
}

/// ESlateVisibility.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Vis {
    #[default]
    Visible,
    Collapsed,
    Hidden,
    HitTestInvisible,
    SelfHitTestInvisible,
}

impl Vis {
    /// The ESlateVisibility byte (a byte track's value).
    pub fn from_byte(v: u8) -> Vis {
        match v {
            1 => Vis::Collapsed,
            2 => Vis::Hidden,
            3 => Vis::HitTestInvisible,
            4 => Vis::SelfHitTestInvisible,
            _ => Vis::Visible,
        }
    }

    pub(crate) fn by_name(s: &str) -> Option<Vis> {
        Some(match s {
            "Visible" => Vis::Visible,
            "Collapsed" => Vis::Collapsed,
            "Hidden" => Vis::Hidden,
            "HitTestInvisible" => Vis::HitTestInvisible,
            "SelfHitTestInvisible" => Vis::SelfHitTestInvisible,
            _ => return None,
        })
    }
}

/// A slot's horizontal alignment (EHorizontalAlignment).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HAlign {
    Left,
    Center,
    Right,
    #[default]
    Fill,
}

/// A slot's vertical alignment (EVerticalAlignment).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VAlign {
    Top,
    Center,
    Bottom,
    #[default]
    Fill,
}

/// The alignment along one axis: 0 leading, 1 centre, 2 trailing, 3 fill.
fn h_axis(a: HAlign) -> u8 {
    match a {
        HAlign::Left => 0,
        HAlign::Center => 1,
        HAlign::Right => 2,
        HAlign::Fill => 3,
    }
}

fn v_axis(a: VAlign) -> u8 {
    match a {
        VAlign::Top => 0,
        VAlign::Center => 1,
        VAlign::Bottom => 2,
        VAlign::Fill => 3,
    }
}

/// A ScaleBox's EStretch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stretch {
    None,
    Fill,
    #[default]
    ScaleToFit,
    ScaleToFitX,
    ScaleToFitY,
    ScaleToFill,
    ScaleBySafeZone,
    UserSpecified,
}

impl Stretch {
    /// SScaleBox::DoesScaleRequireNormalizingPrepassOrLocalGeometry (exe 1417df7f0): EStretch 2-5.
    fn needs_area(self) -> bool {
        matches!(self, Stretch::ScaleToFit | Stretch::ScaleToFitX | Stretch::ScaleToFitY | Stretch::ScaleToFill)
    }
}

/// A ScaleBox's EStretchDirection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StretchDir {
    #[default]
    Both,
    DownOnly,
    UpOnly,
}

/// FMargin: left, top, right, bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Margin {
    pub l: f64,
    pub t: f64,
    pub r: f64,
    pub b: f64,
}

/// FWidgetTransform: the render transform, about the pivot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderTransform {
    pub translation: [f64; 2],
    pub scale: [f64; 2],
    pub shear: [f64; 2],
    /// Degrees.
    pub angle: f64,
    /// RenderTransformPivot, 0..1 of the widget's size.
    pub pivot: [f64; 2],
}

impl Default for RenderTransform {
    fn default() -> RenderTransform {
        RenderTransform { translation: [0.0; 2], scale: [1.0; 2], shear: [0.0; 2], angle: 0.0, pivot: [0.5; 2] }
    }
}

/// A dynamic material instance of a widget's brush (GetDynamicMaterial): its material and the parameters set on
/// it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mid {
    /// The UI material's object path.
    pub path: String,
    pub scalars: Vec<(String, f32)>,
    pub vectors: Vec<(String, [f32; 4])>,
    /// (parameter, texture object path).
    pub textures: Vec<(String, String)>,
    /// A roster portrait overrides Texture with decoded pixels, never a store path.
    #[cfg(feature = "custom-fighters")]
    pub lab_portrait: Option<Arc<crate::element::LabAtlas>>,
}

impl Mid {
    /// An instance of `path` with no parameter set.
    pub fn of(path: &str) -> Mid {
        Mid { path: path.to_string(), ..Mid::default() }
    }

    pub fn set_scalar(&mut self, name: &str, v: f32) {
        match self.scalars.iter_mut().find(|p| p.0 == name) {
            Some(p) => p.1 = v,
            None => self.scalars.push((name.to_string(), v)),
        }
    }

    pub fn set_vector(&mut self, name: &str, v: [f32; 4]) {
        match self.vectors.iter_mut().find(|p| p.0 == name) {
            Some(p) => p.1 = v,
            None => self.vectors.push((name.to_string(), v)),
        }
    }

    pub fn set_texture(&mut self, name: &str, path: &str) {
        match self.textures.iter_mut().find(|p| p.0 == name) {
            Some(p) => p.1 = path.to_string(),
            None => self.textures.push((name.to_string(), path.to_string())),
        }
    }
}

/// WBP_Quadrilateral's outline (IsOutline): the RetainerBox effect material's scalars (the corners, EdgeFalloff =
/// Sharpness), its ColorA / ColorB, the retained Image's render transform scale and the instance's tint.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Retained {
    pub quad: Vec<(String, f32)>,
    pub color: Rgba,
    pub scale: [f64; 2],
    pub tint: Rgba,
}

/// A widget: its class's type, its name, its place in the tree and what the HUD sets on it (the fields the match
/// widgets write). The layout's and the paint's own state is the tree's.
#[derive(Clone, Debug)]
pub struct Widget {
    /// The widget's type (TextBlock, Image, Overlay, a user widget's class, ...).
    pub kind: String,
    pub name: String,
    pub parent: Option<WidgetId>,
    pub children: Vec<WidgetId>,
    pub vis: Vis,
    /// RenderOpacity.
    pub opacity: f64,
    /// ColorAndOpacity (a TextBlock's text colour).
    pub color: Rgba,
    /// A TextBlock's text.
    pub text: String,
    /// The font's typeface (None: the font's own).
    pub typeface: Option<String>,
    pub font_size: f64,
    /// OutlineSettings.OutlineSize and its colour.
    pub outline: f64,
    pub outline_color: Rgba,
    pub shadow_color: Rgba,
    pub letter_spacing: f64,
    /// TextTransformPolicy ToUpper.
    pub upper: bool,
    /// Opt in for stationary labels drawn at the font atlas's native resolution.
    pub snap_glyphs: bool,
    /// The brush's texture (an object path), when it is one.
    pub tex: Option<String>,
    /// The brush's material's dynamic instance, when it is one.
    pub mid: Option<Mid>,
    /// The brush's tint.
    pub brush_color: Rgba,
    /// An Image's Brush.TintColor (FSlateBrush.TintColor), which SImage multiplies into ColorAndOpacity.
    pub brush_tint: Rgba,
    /// The brush's ImageSize.
    pub brush_w: f64,
    pub brush_h: f64,
    /// The slot's padding.
    pub pad: Margin,
    /// A canvas slot's anchors (min x, min y, max x, max y) and offsets.
    pub anchors: [f64; 4],
    pub offsets: Margin,
    /// A box slot's size rule: 0 Automatic, else the Fill weight.
    pub fill: f64,
    /// A WidgetSwitcher's active index.
    pub active: i32,
    /// A SizeBox's WidthOverride / HeightOverride (NaN: none).
    pub w_override: f64,
    pub h_override: f64,
    pub transform: RenderTransform,
    /// A TextBlock's ShadowOffset and OutlineSettings.bApplyOutlineToDropShadows.
    pub shadow_offset: [f64; 2],
    pub outline_shadows: bool,
    /// The slot's alignment.
    pub h_align: HAlign,
    pub v_align: VAlign,
    /// A canvas slot's Alignment.
    pub align: [f64; 2],
    /// The font's FontMaterial (an object path) and its GetDynamicFontMaterial instance.
    pub font_mat: Option<String>,
    pub font_mid: Option<Mid>,
    /// OutlineSettings.bSeparateFillAlpha.
    pub separate_fill: bool,
    /// (the port's own) Every ASCII digit in the widest digit's width, so a changing number keeps its place.
    pub even_digits: bool,
    /// LineHeightPercentage, Justification, WrapTextAt (Slate units, 0: none), AutoWrapText.
    pub line_height: f64,
    pub justify: Justify,
    pub wrap_at: f64,
    pub auto_wrap: bool,
    /// MinimumDesiredWidth of a text.
    pub min_text_w: f64,
    /// Clipping ClipToBounds.
    pub clip: bool,
    /// The port's own: the clip reaches this far past the left and right edge, so a hover outline of a child that
    /// sits at the edge is not cut (a ScrollBox whose content fills its width).
    pub clip_bleed: f64,
    /// A Border's brush: no resource (a solid BrushColor quad) and its Box margin (None: drawn as an image).
    pub solid: bool,
    pub box_margin: Option<Margin>,
    /// A SizeBox's MinDesiredWidth / Height and MaxDesiredWidth / Height (NaN: none).
    pub min_w: f64,
    pub min_h: f64,
    pub max_w: f64,
    pub max_h: f64,
    /// A ScaleBox's Stretch, StretchDirection and UserSpecifiedScale.
    pub stretch: Stretch,
    pub stretch_dir: StretchDir,
    pub user_scale: f64,
    /// A canvas slot's bAutoSize.
    pub auto_size: bool,
    /// WBP_Quadrilateral: SetParameters' scalar parameters (the corners in unit space, EdgeFalloff = Sharpness).
    pub quad: Option<Vec<(String, f32)>>,
    /// WBP_Quadrilateral with IsOutline.
    pub retained: Option<Retained>,
    /// (the port's own) Quads of the port's own drawn in place of the widget and its children (in the paint's
    /// pixels, white: no picture), tinted by its colour and opacity.
    pub mesh: Option<Arc<Vec<[MeshVertex; 4]>>>,
    /// The port's own paint order among the siblings: equal values in child order, a higher
    /// value over a lower one; 0 for every widget the build makes.
    pub paint_order: i32,
    /// The port's own: a SizeBox kept at this aspect (width / height) grows on its short side
    /// to it; 0 for every widget the build makes.
    pub keep_aspect: f64,
    /// A Throbber's / CircularThrobber's NumberOfPieces; a Throbber's animated axes; a CircularThrobber's Radius and
    /// Period (the piece is `tex` at `brush_w` x `brush_h`).
    pub pieces: u32,
    pub throb_h: bool,
    pub throb_v: bool,
    pub throb_opacity: bool,
    pub radius: f64,
    pub period: f64,
    /// An EditableTextBox: hovered or holding the keyboard focus (the hovered background).
    pub edit_hot: bool,
    /// Its text child: the caret (a character index, -1: none) and the time it last moved.
    pub caret: i32,
    pub caret_time: f64,
    /// A UniformGridPanel's SlotPadding and minimum slot size; its slots' Row and Column.
    pub slot_pad: Margin,
    pub min_slot: [f64; 2],
    pub row: i32,
    pub col: i32,
    /// A GridPanel's ColumnFill / RowFill, its slots' ColumnSpan / RowSpan and Layer.
    pub col_fill: Vec<f64>,
    pub row_fill: Vec<f64>,
    pub col_span: i32,
    pub row_span: i32,
    pub layer: i32,
    /// A WrapBox's InnerSlotPadding and the width a line wraps at (-1: the allotted width).
    pub wrap_pad: [f64; 2],
    pub wrap_size: f64,
    /// A ScrollBox: the scroll offset and its largest value from the last arrange (along y, or x when `horiz`),
    /// Orient_Horizontal, the height of the bar's row under the panel (menu/scroll.rs writes it) and the bar's style.
    pub scroll: f64,
    pub scroll_max: f64,
    pub horiz: bool,
    pub bar_h: f64,
    pub bar_style: Option<Box<crate::menu::scroll::BarStyle>>,
    /// A ScrollBox's scroll state (menu/scroll.rs).
    pub scroll_state: crate::menu::scroll::ScrollState,
    /// A RichTextBlock's TextStyleSet table name.
    pub style_set: Option<String>,
    /// A RichTextBlock's DecoratorClasses by their short names.
    pub decorators: Vec<String>,
    /// A BackgroundBlur: the tree's BlurStrength and bApplyAlphaToBlur, and the value SetBlurStrength or an
    /// animation gave it (over the tree's).
    pub blur: f64,
    pub blur_apply_alpha: bool,
    pub blur_set: Option<f64>,
}

impl Default for Widget {
    fn default() -> Widget {
        Widget {
            kind: String::new(),
            name: String::new(),
            parent: None,
            children: Vec::new(),
            vis: Vis::Visible,
            opacity: 1.0,
            color: [1.0; 4],
            text: String::new(),
            typeface: None,
            font_size: 24.0,
            outline: 0.0,
            outline_color: [0.0, 0.0, 0.0, 1.0],
            shadow_color: [0.0; 4],
            letter_spacing: 0.0,
            upper: false,
            snap_glyphs: false,
            tex: None,
            mid: None,
            brush_color: [1.0; 4],
            brush_tint: [1.0; 4],
            brush_w: 32.0,
            brush_h: 32.0,
            pad: Margin::default(),
            anchors: [0.0; 4],
            // UCanvasPanelSlot's default offsets.
            offsets: Margin { l: 0.0, t: 0.0, r: 100.0, b: 30.0 },
            fill: 0.0,
            active: 0,
            w_override: f64::NAN,
            h_override: f64::NAN,
            transform: RenderTransform::default(),
            shadow_offset: [1.0, 1.0],
            outline_shadows: false,
            h_align: HAlign::Fill,
            v_align: VAlign::Fill,
            align: [0.0; 2],
            font_mat: None,
            font_mid: None,
            separate_fill: false,
            even_digits: false,
            line_height: 1.0,
            justify: Justify::Left,
            wrap_at: 0.0,
            auto_wrap: false,
            min_text_w: 0.0,
            clip: false,
            clip_bleed: 0.0,
            solid: false,
            box_margin: None,
            min_w: f64::NAN,
            min_h: f64::NAN,
            max_w: f64::NAN,
            max_h: f64::NAN,
            stretch: Stretch::ScaleToFit,
            stretch_dir: StretchDir::Both,
            user_scale: 1.0,
            auto_size: false,
            quad: None,
            retained: None,
            mesh: None,
            paint_order: 0,
            keep_aspect: 0.0,
            pieces: 3,
            throb_h: true,
            throb_v: true,
            throb_opacity: true,
            radius: 16.0,
            period: 0.75,
            edit_hot: false,
            caret: -1,
            caret_time: 0.0,
            slot_pad: Margin::default(),
            min_slot: [0.0; 2],
            row: 0,
            col: 0,
            col_fill: Vec::new(),
            row_fill: Vec::new(),
            col_span: 1,
            row_span: 1,
            layer: 0,
            wrap_pad: [0.0; 2],
            wrap_size: -1.0,
            scroll: 0.0,
            scroll_max: 0.0,
            horiz: false,
            bar_h: 0.0,
            bar_style: None,
            scroll_state: Default::default(),
            style_set: None,
            decorators: Vec::new(),
            blur: 0.0,
            blur_apply_alpha: true,
            blur_set: None,
        }
    }
}

impl Widget {
    /// Neither Collapsed nor Hidden.
    pub fn shown(&self) -> bool {
        !matches!(self.vis, Vis::Collapsed | Vis::Hidden)
    }

    /// The text as drawn (TextTransformPolicy).
    pub fn shown_text(&self) -> String {
        if self.upper { self.text.to_uppercase() } else { self.text.clone() }
    }
}

/// The widget types the layout and the paint tell apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Ty {
    User,
    Quad,
    #[default]
    Panel,
    VerticalBox,
    HorizontalBox,
    SizeBox,
    ScaleBox,
    CanvasPanel,
    WidgetSwitcher,
    Border,
    Image,
    TextBlock,
    Spacer,
    ScrollBox,
    GridPanel,
    UniformGridPanel,
    WrapBox,
    Throbber,
    CircularThrobber,
    EditableTextBox,
    BackgroundBlur,
    RichTextBlock,
}

/// A widget's structure and layout state (the fields the HUD does not write).
#[derive(Clone, Debug)]
struct Node {
    /// Its place in the order the tree's widgets were made (`Tree::born`).
    born: u64,
    ty: Ty,
    /// The class of a user widget instance (lookups by name stop there).
    user: Option<Arc<str>>,
    /// Content placed in a user widget's named slot: it belongs to the tree that holds the instance.
    foreign: bool,
    /// A user widget instance: the roots of its named slots' content.
    named: Vec<WidgetId>,
    /// A user widget instance's properties over its class's defaults, shared with its recipe until an owner writes
    /// one (None: a plain widget).
    props: Option<Arc<Value>>,
    // the desired size, then the arranged rect relative to the parent's rect
    dw: f64,
    dh: f64,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    /// The layout transform scale from a ScaleBox parent.
    ls: f64,
    /// A ScaleBox: the content scale of the last prepass (None: not computed), the child's desired size at the
    /// incoming scale, the area of the last arrange (-1: none yet).
    content_scale: Option<f64>,
    norm: [f64; 2],
    last: [f64; 2],
    /// The layout scale a text is measured at.
    text_scale: f64,
    /// The widget names a cursor of its own (its Cursor property is set).
    cursor: bool,
    /// A GridPanel: the desired cell sizes of the last measure (one more entry of 0: the total) and the cells'
    /// offsets of the last arrange.
    grid_cols: Vec<f64>,
    grid_rows: Vec<f64>,
    grid_x: Vec<f64>,
    grid_y: Vec<f64>,
    /// What the last measure saw of the widget's layout inputs (None: never measured since it was made).
    key: Option<Box<LayoutKey>>,
    /// The last measure of this widget no longer holds: an input of it or of a widget below it changed since, or an
    /// arrange changed what it reads. Set up to the top by `Tree::invalidate`.
    dirty: bool,
    /// Handed out by `widget_mut` since the last layout looked (it is in `Tree::touched`).
    touched: bool,
    /// The layout scale of its last measure (the bits).
    measured_at: Option<u64>,
    /// As the root of a layout: the area it was last arranged in (the bits; None: an arrange of another root has
    /// placed it since).
    arranged: Option<[u64; 4]>,
}

impl Default for Node {
    fn default() -> Node {
        Node {
            born: 0,
            ty: Ty::Panel,
            user: None,
            foreign: false,
            named: Vec::new(),
            props: None,
            dw: 0.0,
            dh: 0.0,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            ls: 1.0,
            content_scale: None,
            norm: [0.0; 2],
            last: [-1.0; 2],
            text_scale: 1.0,
            cursor: false,
            grid_cols: Vec::new(),
            grid_rows: Vec::new(),
            grid_x: Vec::new(),
            grid_y: Vec::new(),
            key: None,
            dirty: true,
            touched: false,
            measured_at: None,
            arranged: None,
        }
    }
}

/// The widget fields measure and arrange read, as bits (`LayoutKey::nums`).
const KEY_NUMS: usize = 61;

/// A widget's layout inputs as the last measure saw them: a written widget whose inputs differ from these lays its
/// root out again. Render transforms, opacity, colours, brushes and visibility other than Collapsed are not in it.
#[derive(Clone, Debug)]
struct LayoutKey {
    nums: [u64; KEY_NUMS],
    /// A ScrollBox's offset (arrange keeps it inside the content: the clamped one goes in).
    scroll: u64,
    text: String,
    typeface: Option<String>,
    children: Vec<WidgetId>,
    col_fill: Vec<f64>,
    row_fill: Vec<f64>,
}

impl LayoutKey {
    fn of(w: &Widget) -> LayoutKey {
        LayoutKey {
            nums: LayoutKey::nums(w),
            scroll: w.scroll.to_bits(),
            text: w.text.clone(),
            typeface: w.typeface.clone(),
            children: w.children.clone(),
            col_fill: w.col_fill.clone(),
            row_fill: w.row_fill.clone(),
        }
    }

    fn nums(w: &Widget) -> [u64; KEY_NUMS] {
        let b = |v: bool| u64::from(v);
        let i = |v: i32| u64::from(v.cast_unsigned());
        [
            b(w.vis == Vis::Collapsed),
            w.font_size.to_bits(),
            w.letter_spacing.to_bits(),
            w.outline.to_bits(),
            w.shadow_offset[0].to_bits(),
            w.shadow_offset[1].to_bits(),
            b(w.auto_wrap),
            w.wrap_at.to_bits(),
            b(w.separate_fill) | b(w.even_digits) << 1,
            b(w.upper),
            w.min_text_w.to_bits(),
            w.line_height.to_bits(),
            w.brush_w.to_bits(),
            w.brush_h.to_bits(),
            w.radius.to_bits(),
            u64::from(w.pieces),
            w.pad.l.to_bits(),
            w.pad.t.to_bits(),
            w.pad.r.to_bits(),
            w.pad.b.to_bits(),
            w.anchors[0].to_bits(),
            w.anchors[1].to_bits(),
            w.anchors[2].to_bits(),
            w.anchors[3].to_bits(),
            w.offsets.l.to_bits(),
            w.offsets.t.to_bits(),
            w.offsets.r.to_bits(),
            w.offsets.b.to_bits(),
            w.fill.to_bits(),
            i(w.active),
            w.w_override.to_bits(),
            w.h_override.to_bits(),
            w.min_w.to_bits(),
            w.min_h.to_bits(),
            w.max_w.to_bits(),
            w.max_h.to_bits(),
            w.keep_aspect.to_bits(),
            u64::from(h_axis(w.h_align)),
            u64::from(v_axis(w.v_align)),
            w.align[0].to_bits(),
            w.align[1].to_bits(),
            b(w.auto_size),
            w.stretch as u64,
            w.stretch_dir as u64,
            w.user_scale.to_bits(),
            w.bar_h.to_bits(),
            b(w.horiz),
            w.slot_pad.l.to_bits(),
            w.slot_pad.t.to_bits(),
            w.slot_pad.r.to_bits(),
            w.slot_pad.b.to_bits(),
            w.min_slot[0].to_bits(),
            w.min_slot[1].to_bits(),
            i(w.row),
            i(w.col),
            i(w.col_span),
            i(w.row_span),
            i(w.layer),
            w.wrap_pad[0].to_bits(),
            w.wrap_pad[1].to_bits(),
            w.wrap_size.to_bits(),
        ]
    }

    fn matches(&self, w: &Widget) -> bool {
        let same =
            |a: &[f64], b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits());
        self.nums == LayoutKey::nums(w)
            && self.scroll == w.scroll.to_bits()
            && self.text == w.text
            && self.typeface == w.typeface
            && self.children == w.children
            && same(&self.col_fill, &w.col_fill)
            && same(&self.row_fill, &w.row_fill)
    }

    /// The key taken again from `w`, keeping its buffers.
    fn set(&mut self, w: &Widget) {
        self.nums = LayoutKey::nums(w);
        self.scroll = w.scroll.to_bits();
        self.text.clone_from(&w.text);
        self.typeface.clone_from(&w.typeface);
        self.children.clone_from(&w.children);
        self.col_fill.clone_from(&w.col_fill);
        self.row_fill.clone_from(&w.row_fill);
    }
}

/// No widget (a link's parent or active child).
const NO_LINK: u32 = u32::MAX;
/// A link's active child when its widget is not a WidgetSwitcher: every child counts.
const ANY_CHILD: u32 = u32::MAX - 1;

/// What `visible_in_hierarchy` reads of a widget, kept small beside the widgets: its parent, shown, and the child a
/// WidgetSwitcher shows.
#[derive(Clone, Copy, Debug)]
struct Link {
    parent: u32,
    shown: bool,
    active: u32,
}

/// The widgets' links, brought up to date from the widgets written since the last walk (`stale`).
#[derive(Clone, Debug, Default)]
struct Links {
    up: Vec<Link>,
    stale: Vec<WidgetId>,
    is_stale: Vec<bool>,
}

impl Links {
    fn mark(&mut self, w: WidgetId) {
        let i = w.index();
        if self.is_stale.len() <= i {
            self.is_stale.resize(i + 1, false);
        }
        if !self.is_stale[i] {
            self.is_stale[i] = true;
            self.stale.push(w);
        }
    }

    fn update(&mut self, widgets: &[Widget], nodes: &[Node]) {
        if self.up.len() < widgets.len() {
            self.up.resize(widgets.len(), Link { parent: NO_LINK, shown: false, active: ANY_CHILD });
        }
        for w in self.stale.drain(..) {
            let i = w.index();
            self.is_stale[i] = false;
            let x = &widgets[i];
            let active = if nodes[i].ty == Ty::WidgetSwitcher {
                usize::try_from(x.active).ok().and_then(|a| x.children.get(a)).map_or(NO_LINK, |c| c.i)
            } else {
                ANY_CHILD
            };
            self.up[i] = Link { parent: x.parent.map_or(NO_LINK, |p| p.i), shown: x.shown(), active };
        }
    }
}

/// What a tree needs of its bundle after the instantiate.
#[derive(Debug, Default)]
struct Refs {
    /// The materials' object paths (a brush that names one is a material brush).
    materials: HashSet<String>,
    /// The Slate style's brush textures (the scroll bar's, the text box's, the throbber's piece): bundle name -> entry.
    styles: Vec<(&'static str, String)>,
    /// MI_Quad_Masked's object path: an outline quad's RetainerBox effect material.
    quad_masked: String,
    /// The bundle's material and texture names -> the object path or entry each resolves to (`resolve`).
    paths: HashMap<String, String>,
}

/// The bundle's names of the engine Slate style's textures.
pub const SLATE_TEXTURES: [&str; 5] = [
    "Slate_Scrollbar_Thumb",
    "Slate_Scrollbar_Background_Vertical",
    "Slate_TextBox",
    "Slate_TextBox_Hovered",
    "Slate_Throbber_Piece",
];

impl Refs {
    fn of(b: &Bundle) -> Refs {
        let styles =
            SLATE_TEXTURES.into_iter().filter_map(|n| b.textures.get(n).map(|t| (n, t.entry().to_string()))).collect();
        let quad_masked = resolve(b, "MI_Quad_Masked");
        let paths = b
            .materials
            .iter()
            .map(|(n, p)| (n.clone(), p.clone()))
            .chain(b.textures.iter().map(|(n, t)| (n.clone(), t.entry().to_string())))
            .collect();
        Refs { materials: b.materials.values().cloned().collect(), styles, quad_masked, paths }
    }

    /// A brush's resource as the batches draw it: a bundle name a controller set at run time (UI_SectionBarVertButton's
    /// icon, UI_IconButton's) resolved as the bundle's brushes are
    /// at the instantiate; an object path or entry as it is.
    fn path<'a>(&'a self, tex: &'a str) -> &'a str {
        self.paths.get(tex).map_or(tex, String::as_str)
    }

    /// The entry of a Slate style texture by its bundle name.
    fn slate(&self, name: &str) -> Option<&str> {
        self.styles.iter().find(|(n, _)| *n == name).map(|(_, e)| e.as_str())
    }
}

/// The last paint of a widget: its accumulated render transform (device pixels; x' = x a + y c + e) and its
/// arranged size (Slate units).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Painted {
    pub transform: [f64; 6],
    pub size: [f64; 2],
}

/// A widget class's tree, its widgets by index; the root is the first made.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    widgets: Vec<Widget>,
    nodes: Vec<Node>,
    painted: RefCell<Vec<Option<Painted>>>,
    refs: Arc<Refs>,
    /// The view's DPI scale of the last layout.
    scale: f64,
    /// The program's clock at the paint, s (the throbbers' phase: PaintEnv.time).
    time: f64,
    /// The ids `destroy` gave back (their generations moved on), taken again by the next widgets made.
    free: Vec<WidgetId>,
    /// Each index's generation: even while a widget holds it, odd while it is free (no id is handed out under an
    /// odd one); an id of another generation is stale.
    gens: Vec<u32>,
    /// The widgets made so far (each widget's `Node::born`).
    births: u64,
    /// A WrapBox's slots while it arranges (kept: no allocation per layout).
    wrap_slots: Vec<WrapSlot>,
    /// Counts the changes of the tree's shape: a widget added to a parent or taken out of one (Tree.version).
    shape: u64,
    /// The widgets `widget_mut` handed out since the last layout compared them with their layout keys.
    touched: Vec<WidgetId>,
    /// The measures and arranges run (a layout that held is not run).
    layouts: u64,
    /// The parent links of the visibility walk.
    links: RefCell<Links>,
    /// The widget classes' recipes, each made on the class's first CreateWidget (the tree's bundle is fixed).
    recipes: Recipes,
}

/// One widget of a recipe: its widget and node made from the bundle's data once, copied into a tree by each
/// CreateWidget that makes it (`Tree::stamp`, which takes the steps building it from the data would).
#[derive(Debug)]
enum Item {
    /// A widget of an engine type, then its children's (an EditableTextBox's text child first).
    Plain { w: Widget, n: Node, kids: Vec<Item> },
    /// A user widget instance: its own widget, its class's tree (None: WBP_Quadrilateral, or a class the bundle
    /// lacks), the instance's UUserWidget Padding and its named slots' content.
    User { w: Widget, n: Node, class: Option<Arc<Item>>, pad: Option<Margin>, named: Vec<(String, Item)> },
}

/// The recipes of the widget classes by class name: `classes` the class's own tree (under an instance's widget),
/// `bare` an instance with no instance properties (CreateWidget's).
#[derive(Clone, Debug, Default)]
struct Recipes {
    classes: HashMap<String, Arc<Item>>,
    bare: HashMap<String, Arc<Item>>,
}

static NULL: Value = Value::Null;

impl Tree {
    pub fn root(&self) -> WidgetId {
        WidgetId { i: 0, g: self.gens.first().copied().unwrap_or(0) }
    }

    /// The index of `w`; panics on an id whose widget was destroyed (a holder that outlived it: a bug of the port).
    fn at(&self, w: WidgetId) -> usize {
        let i = w.index();
        match self.gens.get(i) {
            Some(&g) if g == w.g => i,
            _ => panic!("ui: widget id {w:?} is stale or of no widget of this tree (its widget was destroyed)"),
        }
    }

    /// `w` names a widget of the tree (not one destroyed).
    pub fn alive(&self, w: WidgetId) -> bool {
        self.gens.get(w.index()).is_some_and(|&g| g == w.g)
    }

    /// The widgets of the tree in index order (the destroyed ones left out).
    pub fn ids(&self) -> impl Iterator<Item = WidgetId> + '_ {
        self.gens
            .iter()
            .enumerate()
            .filter(|&(_, &g)| g % 2 == 0)
            .map(|(i, &g)| WidgetId { i: u32::try_from(i).expect("widgets past u32"), g })
    }

    /// The widgets in use (made and not destroyed).
    pub fn in_use(&self) -> usize {
        self.widgets.len() - self.free.len()
    }

    /// The widgets made so far, the destroyed ones counted.
    pub fn births(&self) -> u64 {
        self.births
    }

    /// The order `w` was made in among the tree's widgets (an index taken again is no order).
    pub fn born(&self, w: WidgetId) -> u64 {
        self.node(w).born
    }

    /// The first widget named `name` in the tree, depth first; panics when it has none (Widget.find).
    pub fn find(&self, name: &str) -> WidgetId {
        self.find_in(self.root(), name)
    }

    /// The first widget named `name` under `under` in its own tree (not inside nested user widgets), depth first;
    /// panics when it has none.
    pub fn find_in(&self, under: WidgetId, name: &str) -> WidgetId {
        self.lookup(under, under, name)
            .unwrap_or_else(|| panic!("hud: no widget {name} in {}", self.widget(under).name))
    }

    /// Widget.find's walk (findIn).
    fn lookup(&self, root: WidgetId, w: WidgetId, name: &str) -> Option<WidgetId> {
        if self.widget(w).name == name {
            return Some(w);
        }
        let n = &self.nodes[self.at(w)];
        let own = n.user.is_none() || w == root;
        let list = if own { &self.widget(w).children } else { &n.named };
        for &c in list {
            if own && self.nodes[c.index()].foreign {
                continue;
            }
            if let Some(r) = self.lookup(root, c, name) {
                return Some(r);
            }
        }
        None
    }

    pub fn widget(&self, w: WidgetId) -> &Widget {
        &self.widgets[self.at(w)]
    }

    /// `w` to write: the next layout compares it with what its last measure saw, the next visibility walk reads
    /// it again.
    pub fn widget_mut(&mut self, w: WidgetId) -> &mut Widget {
        self.touch(w);
        &mut self.widgets[w.index()]
    }

    fn touch(&mut self, w: WidgetId) {
        let i = self.at(w);
        let n = &mut self.nodes[i];
        if !n.touched {
            n.touched = true;
            self.touched.push(w);
        }
        self.links.get_mut().mark(w);
    }

    /// The widgets written since the last layout compared with their layout keys: one whose inputs changed
    /// invalidates the layout of every widget above it. A widget never measured has no layout to invalidate (it was
    /// just made, or is under a Collapsed one: the write that attaches or shows it changes a measured widget's key).
    fn settle(&mut self) {
        let mut touched = std::mem::take(&mut self.touched);
        for w in touched.drain(..) {
            let i = w.index();
            let n = &mut self.nodes[i];
            n.touched = false;
            let x = &self.widgets[i];
            if let Some(k) = &mut n.key
                && !k.matches(x)
            {
                k.set(x);
                self.invalidate(w);
            }
        }
        self.touched = touched;
    }

    /// A measure's visit of `w` at the layout `scale`: its layout key taken, its measure valid, its arrange as a
    /// root to run again.
    fn seen(&mut self, w: WidgetId, scale: f64) {
        let i = w.index();
        let (n, x) = (&mut self.nodes[i], &self.widgets[i]);
        match &mut n.key {
            Some(k) => k.set(x),
            None => n.key = Some(Box::new(LayoutKey::of(x))),
        }
        n.dirty = false;
        n.measured_at = Some(scale.to_bits());
        n.arranged = None;
    }

    /// A layout of root `w` run, arranged in `rect` (None: measured only). Every widget above it is invalid: an
    /// enclosing root's last layout did not leave its subtree so.
    fn laid_out(&mut self, w: WidgetId, rect: Option<[u64; 4]>) {
        self.layouts += 1;
        self.nodes[w.index()].arranged = rect;
        if let Some(p) = self.widgets[w.index()].parent {
            self.invalidate(p);
        }
    }

    /// The layout of `w` and every widget above it no longer holds.
    fn invalidate(&mut self, w: WidgetId) {
        let mut c = Some(w);
        while let Some(x) = c {
            self.nodes[x.index()].dirty = true;
            c = self.widgets[x.index()].parent;
        }
    }

    /// GetDynamicMaterial: the brush's material's dynamic instance, made on first use. A WBP_Quadrilateral's gets
    /// SetParameters' corner scalars.
    pub fn dynamic_material(&mut self, w: WidgetId) -> &mut Mid {
        let refs = self.refs.clone();
        let x = self.widget_mut(w);
        if x.mid.is_none() {
            let path =
                x.tex.as_deref().map(|t| refs.path(t)).filter(|t| refs.materials.contains(*t)).map(str::to_string);
            let path = path.unwrap_or_else(|| panic!("hud: {} has no material brush", x.name));
            let mut m = Mid::of(&path);
            for (k, v) in x.quad.iter().flatten() {
                m.set_scalar(k, *v);
            }
            x.mid = Some(m);
        }
        x.mid.as_mut().expect("made above")
    }

    /// UTextBlock GetDynamicFontMaterial: the font's material as a dynamic instance, made on first use.
    pub fn dynamic_font_material(&mut self, w: WidgetId) -> &mut Mid {
        let x = self.widget_mut(w);
        if x.font_mid.is_none() {
            let path = x.font_mat.clone().unwrap_or_else(|| panic!("hud: {} has no font material", x.name));
            x.font_mid = Some(Mid::of(&path));
        }
        x.font_mid.as_mut().expect("made above")
    }

    /// A user widget instance's properties as the bundle holds them (its class's defaults under the instance's).
    pub fn props(&self, w: WidgetId) -> &Value {
        if !self.alive(w) {
            return &NULL;
        }
        self.nodes.get(w.index()).map_or(&NULL, |n| n.props.as_deref().unwrap_or(&NULL))
    }

    /// Takes `w` out of its parent's children (Widget.remove); its id stays good.
    pub fn remove(&mut self, w: WidgetId) {
        let Some(p) = self.widget(w).parent else { return };
        self.shape += 1;
        // (a widget destroyed and a new one made under the same id in the same slot leaves the parent's children as
        // they were: the parent's key would match, so it is marked here)
        self.invalidate(p);
        self.widget_mut(p).children.retain(|&c| c != w);
        self.widget_mut(w).parent = None;
    }

    /// `w` and every widget under it taken out of the tree for good: their ids are given back for the next widgets
    /// made, so nothing may hold them (a widget the tree made for its own content, as a RichTextBlock's lines).
    pub fn destroy(&mut self, w: WidgetId) {
        self.remove(w);
        let mut stack = vec![w];
        while let Some(x) = stack.pop() {
            let i = self.at(x);
            let widget = &mut self.widgets[i];
            stack.append(&mut widget.children);
            widget.parent = None;
            widget.vis = Vis::Collapsed;
            widget.text = String::new();
            self.nodes[i] = Node::default();
            self.painted.borrow_mut()[i] = None;
            self.links.get_mut().mark(x);
            // (the index is free under an odd generation and its next widget gets the even one after it: `x` and
            // every copy of it go stale)
            self.gens[i] = self.gens[i].wrapping_add(1);
            self.free.push(WidgetId { i: x.i, g: self.gens[i].wrapping_add(1) });
        }
    }

    /// Appends `child` to `parent`'s children (Widget.add).
    pub fn add(&mut self, parent: WidgetId, child: WidgetId) {
        self.remove(child);
        self.widget_mut(child).parent = Some(parent);
        let at = self.slot_index(parent, child, None);
        self.widget_mut(parent).children.insert(at, child);
        self.shape += 1;
    }

    /// The count of the tree's shape changes (Tree.version): a widget added to a parent or taken out of one.
    pub fn shape(&self) -> u64 {
        self.shape
    }

    /// CreateWidget of `class` named `name`, added as the last child of `parent`.
    pub fn instantiate_in(&mut self, b: &Bundle, parent: WidgetId, class: &str, name: &str) -> WidgetId {
        self.create_user(b, Some(parent), class, name)
    }

    /// The program's clock for the paint, s (the throbbers' phase).
    pub fn set_time(&mut self, time: f64) {
        self.time = time;
    }

    /// The desired size of the last layout.
    pub fn desired_size(&self, w: WidgetId) -> [f64; 2] {
        let n = self.node(w);
        [n.dw, n.dh]
    }

    /// The arranged rect of the last layout relative to the parent's: x, y, width, height (Slate units).
    pub fn arranged(&self, w: WidgetId) -> [f64; 4] {
        let n = self.node(w);
        [n.x, n.y, n.w, n.h]
    }

    /// The last paint's transform and size of `w` (None: not painted yet).
    pub fn painted(&self, w: WidgetId) -> Option<Painted> {
        self.painted.borrow().get(self.at(w)).copied().flatten()
    }

    fn node(&self, w: WidgetId) -> &Node {
        &self.nodes[self.at(w)]
    }

    fn node_mut(&mut self, w: WidgetId) -> &mut Node {
        let i = self.at(w);
        &mut self.nodes[i]
    }

    fn push(&mut self, parent: Option<WidgetId>, mut w: Widget, n: Node) -> WidgetId {
        w.parent = parent;
        let id = self.place(w, n);
        self.links.get_mut().mark(id);
        if let Some(p) = parent {
            let at = self.slot_index(p, id, None);
            self.widget_mut(p).children.insert(at, id);
            self.shape += 1;
        }
        id
    }

    /// `w` and `n` stored under a free id (the last one `destroy` gave back) or a new one.
    fn place(&mut self, w: Widget, mut n: Node) -> WidgetId {
        n.born = self.births;
        self.births += 1;
        if let Some(id) = self.free.pop() {
            self.widgets[id.index()] = w;
            self.nodes[id.index()] = n;
            self.gens[id.index()] = id.g;
            id
        } else {
            let id = WidgetId { i: u32::try_from(self.widgets.len()).expect("widgets past u32"), g: 0 };
            self.widgets.push(w);
            self.nodes.push(n);
            self.gens.push(0);
            self.painted.borrow_mut().push(None);
            id
        }
    }

    /// CreateWidget of user widget class `class` named `name` with no instance properties, in `parent` (as its last
    /// child) or in none: the class's recipe stamped (`stamp`).
    fn create_user(&mut self, b: &Bundle, parent: Option<WidgetId>, class: &str, name: &str) -> WidgetId {
        if self.refs.materials.is_empty() {
            self.refs = Arc::new(Refs::of(b));
        }
        let it = match self.recipes.bare.get(class) {
            Some(it) => it.clone(),
            None => {
                let empty = Value::Object(Default::default());
                let it = Arc::new(user_item(&mut self.recipes, b, class, class, &empty, &empty, "", None));
                self.recipes.bare.insert(class.to_string(), it.clone());
                it
            }
        };
        let w = self.stamp(&it, parent);
        if name != class {
            name.clone_into(&mut self.widget_mut(w).name);
        }
        w
    }

    /// Recipe item `it` made into the tree in `parent` (as its last child) or in none, as building its data would:
    /// each widget pushed in the same order (the same ids, children orders and shape count), a user widget's
    /// Padding and named slots set after its class's tree.
    fn stamp(&mut self, it: &Item, parent: Option<WidgetId>) -> WidgetId {
        match it {
            Item::Plain { w, n, kids } => {
                let id = self.push(parent, w.clone(), n.clone());
                for k in kids {
                    self.stamp(k, Some(id));
                }
                id
            }
            Item::User { w, n, class, pad, named } => {
                let id = self.push(parent, w.clone(), n.clone());
                if let Some(c) = class {
                    self.stamp(c, Some(id));
                }
                if let Some(m) = pad {
                    set_user_padding(self, id, *m);
                }
                // UUserWidget::Initialize: each NamedSlotBinding's content becomes the content of the NamedSlot of
                // that name.
                for (slot, c) in named {
                    let at = self.find_in(id, slot);
                    let c = self.stamp(c, Some(at));
                    self.node_mut(c).foreign = true;
                    self.node_mut(id).named.push(c);
                }
                id
            }
        }
    }

    /// Where `child` goes among `parent`'s children: `at` (the end when None or past it), but in a GridPanel after
    /// the last slot of its Layer or lower (SGridPanel::InsertSlot: paint and hit order go by Layer).
    fn slot_index(&self, parent: WidgetId, child: WidgetId, at: Option<usize>) -> usize {
        let kids = || self.widget(parent).children.iter().filter(move |c| **c != child);
        let n = kids().count();
        if self.node(parent).ty == Ty::GridPanel {
            // (after the last of the children not above its Layer: those above it, at the end, stay after it)
            let layer = self.widget(child).layer;
            let above = kids().rev().take_while(|c| self.widget(**c).layer > layer).count();
            return n - above;
        }
        at.map_or(n, |i| i.min(n))
    }

    /// The children that take part in layout: not Collapsed; a WidgetSwitcher's active child only.
    fn kids(&self, w: WidgetId) -> Vec<WidgetId> {
        let x = self.widget(w);
        if self.node(w).ty == Ty::WidgetSwitcher {
            return usize::try_from(x.active)
                .ok()
                .and_then(|i| x.children.get(i))
                .filter(|c| self.widget(**c).vis != Vis::Collapsed)
                .copied()
                .into_iter()
                .collect();
        }
        x.children.iter().copied().filter(|c| self.widget(*c).vis != Vis::Collapsed).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::TextureInfo;

    #[test]
    fn a_bundle_name_set_at_run_time_paints_its_entry() {
        let mut b = Bundle::default();
        let tex = "/Game/UI/ui_icons_cart.ui_icons_cart";
        b.textures.insert("ui_icons_cart".into(), TextureInfo { path: Some(tex.into()), ..TextureInfo::default() });
        b.materials.insert("MI_Profile".into(), "/Game/UI/MI_Profile.MI_Profile".into());
        let r = Refs::of(&b);
        assert_eq!(r.path("ui_icons_cart"), tex);
        assert_eq!(r.path("MI_Profile"), "/Game/UI/MI_Profile.MI_Profile");
        assert!(r.materials.contains(r.path("MI_Profile")));
        // an object path, or a name the bundle does not hold, stays as it is
        assert_eq!(r.path(tex), tex);
        assert_eq!(r.path("icon_128_15"), "icon_128_15");
    }

    /// The dev store's menu bundle and fonts; None without a store (the test says so and passes).
    fn env() -> Option<(Bundle, Fonts)> {
        let store = match mvs_store::Store::open(mvs_store::dev_store_dir()) {
            Ok(s) if s.version("font").is_some() && s.version("ui").is_some() => s,
            _ => {
                eprintln!("no dev store with the font and ui kinds: skipped");
                return None;
            }
        };
        let b = Bundle::load(&store, "menu").ok()?;
        let fonts = Fonts::new(&store, &b).ok()?;
        Some((b, fonts))
    }

    /// One tree twice: `a` laid out by the normal or projected path, `b` measured and arranged
    /// in full each frame as before the layout kept what held. Every change is made to both.
    struct Twin {
        a: Tree,
        b: Tree,
        root: WidgetId,
        area: Geometry,
        scale: f64,
    }

    impl Twin {
        fn change(&mut self, f: impl Fn(&mut Tree)) {
            f(&mut self.a);
            f(&mut self.b);
        }

        /// A frame of both; their layouts the same. Returns whether `a` ran a measure or arrange.
        fn frame(&mut self, fonts: &mut Fonts, what: &str) -> bool {
            let runs = self.a.layouts;
            layout_widget(&mut self.a, fonts, self.root, self.area, self.scale);
            self.compare_layout(fonts, what);
            self.a.layouts != runs
        }

        fn projected(&mut self, fonts: &mut Fonts, pos: [f64; 2], what: &str) {
            self.area.pos = pos;
            layout_projected(&mut self.a, fonts, self.area, self.scale);
            self.compare_layout(fonts, what);
            let mut a = ElementList::default();
            let mut b = ElementList::default();
            paint(&self.a, fonts, &mut a, 1.0);
            paint(&self.b, fonts, &mut b, 1.0);
            assert_eq!(a, b, "{what}: elements");
            assert_eq!(self.a.painted, self.b.painted, "{what}: transforms");
        }

        fn compare_layout(&mut self, fonts: &mut Fonts, what: &str) {
            let g = self.area;
            self.b.scale = self.scale;
            measure(&mut self.b, fonts, self.root, self.scale);
            arrange(&mut self.b, self.root, g.pos[0], g.pos[1], g.size[0], g.size[1]);
            assert_eq!(self.a.len(), self.b.len(), "{what}");
            for i in 0..self.a.len() {
                let (x, y) = (&self.a.nodes[i], &self.b.nodes[i]);
                let of = |n: &Node| [n.dw, n.dh, n.x, n.y, n.w, n.h, n.ls, n.text_scale].map(f64::to_bits);
                let name = &self.a.widgets[i].name;
                assert_eq!(of(x), of(y), "{what}: {name}'s layout");
                assert_eq!(x.last.map(f64::to_bits), y.last.map(f64::to_bits), "{what}: {name}'s area");
                let (p, q) = (&self.a.widgets[i], &self.b.widgets[i]);
                assert_eq!(p.scroll.to_bits(), q.scroll.to_bits(), "{what}: {name}'s scroll");
                assert_eq!(p.scroll_max.to_bits(), q.scroll_max.to_bits(), "{what}: {name}'s scroll max");
            }
        }

        /// Frames until `a`'s layout holds (at most 4), each checked.
        fn settle(&mut self, fonts: &mut Fonts, what: &str) -> usize {
            let mut n = 0;
            while self.frame(fonts, what) {
                n += 1;
                assert!(n < 4, "{what}: the layout does not settle");
            }
            n
        }
    }

    /// The widget of type `kind` named `name` added to `parent`.
    fn plain(t: &mut Tree, b: &Bundle, parent: WidgetId, kind: &str, name: &str) -> WidgetId {
        let w = t.create_plain(b, kind, name);
        t.add(parent, w);
        w
    }

    /// The tree's widgets by name (made the same in both copies, so the ids are the same).
    fn id(t: &Tree, name: &str) -> WidgetId {
        let i = t.widgets.iter().position(|w| w.name == name).unwrap_or_else(|| panic!("no {name}"));
        WidgetId { i: u32::try_from(i).expect("ids fit"), g: t.gens[i] }
    }

    /// A canvas holding a vertical box of an auto-wrapping text, a scale box, a switcher of two boxes, a scroll box
    /// of five boxes and a wrap box of four.
    fn build(b: &Bundle) -> (Tree, WidgetId) {
        let mut t = Tree::empty(b);
        let root = t.create_plain(b, "CanvasPanel", "root");
        let col = plain(&mut t, b, root, "VerticalBox", "col");
        {
            let x = t.widget_mut(col);
            x.anchors = [0.0, 0.0, 1.0, 1.0];
            x.offsets = Margin::default();
        }
        let text = plain(&mut t, b, col, "TextBlock", "text");
        {
            let x = t.widget_mut(text);
            x.text = "A line of words long enough to wrap in the box it sits in".into();
            x.auto_wrap = true;
        }
        let scale = plain(&mut t, b, col, "ScaleBox", "scale");
        let inner = plain(&mut t, b, scale, "SizeBox", "inner");
        t.widget_mut(inner).w_override = 300.0;
        t.widget_mut(inner).h_override = 40.0;
        let sw = plain(&mut t, b, col, "WidgetSwitcher", "switch");
        for (i, h) in [30.0, 70.0].into_iter().enumerate() {
            let k = plain(&mut t, b, sw, "SizeBox", &format!("page{i}"));
            t.widget_mut(k).h_override = h;
        }
        let sb = plain(&mut t, b, col, "ScrollBox", "scroll");
        t.widget_mut(sb).fill = 1.0;
        for i in 0..5 {
            let k = plain(&mut t, b, sb, "SizeBox", &format!("row{i}"));
            t.widget_mut(k).h_override = 50.0;
        }
        let wrap = plain(&mut t, b, col, "WrapBox", "wrap");
        for i in 0..4 {
            let k = plain(&mut t, b, wrap, "SizeBox", &format!("cell{i}"));
            t.widget_mut(k).w_override = 90.0;
            t.widget_mut(k).h_override = 20.0;
        }
        (t, root)
    }

    /// The layout runs only when something it reads changed, and then gives what a full layout each frame gives:
    /// over render transforms, opacity and Hidden (no layout), text, Collapsed, a child added, removed or destroyed
    /// and its id taken again, a switcher's page, a scroll offset past the end, the area and scale, and a measure of
    /// an inner widget at another scale.
    #[test]
    fn a_layout_runs_only_when_an_input_changed() {
        let Some((bundle, mut fonts)) = env() else { return };
        let (t, root) = build(&bundle);
        let area = Geometry { pos: [0.0, 0.0], size: [320.0, 400.0] };
        let mut tw = Twin { a: t.clone(), b: t, root, area, scale: 1.5 };
        assert!(tw.frame(&mut fonts, "first"));
        tw.settle(&mut fonts, "first");
        assert!(!tw.frame(&mut fonts, "nothing changed"), "a layout ran with nothing changed");

        let (text, sw, sb, inner, col) = {
            let t = &tw.a;
            (id(t, "text"), id(t, "switch"), id(t, "scroll"), id(t, "inner"), id(t, "col"))
        };
        tw.change(|t| {
            let x = t.widget_mut(text);
            x.transform.translation = [10.0, 4.0];
            x.transform.angle = 30.0;
            x.opacity = 0.5;
            x.color = [1.0, 0.0, 0.0, 1.0];
            t.widget_mut(inner).vis = Vis::Hidden;
        });
        assert!(!tw.frame(&mut fonts, "paint only"), "a render transform, opacity or Hidden laid out again");

        type Change = Box<dyn Fn(&mut Tree)>;
        let cases: Vec<(&str, Change)> = vec![
            ("text", Box::new(move |t| t.widget_mut(text).text = "Short".into())),
            (
                "longer text",
                Box::new(move |t| {
                    t.widget_mut(text).text = "Many more words again, to wrap twice or more in a narrow box".into()
                }),
            ),
            ("collapsed", Box::new(move |t| t.widget_mut(inner).vis = Vis::Collapsed)),
            ("shown", Box::new(move |t| t.widget_mut(inner).vis = Vis::Visible)),
            ("switcher page", Box::new(move |t| t.widget_mut(sw).active = 1)),
            ("scroll past the end", Box::new(move |t| t.widget_mut(sb).scroll = 900.0)),
            ("scroll back", Box::new(move |t| t.widget_mut(sb).scroll = 20.0)),
            ("padding", Box::new(move |t| t.widget_mut(inner).pad = Margin { l: 5.0, t: 2.0, r: 5.0, b: 2.0 })),
            ("a child taken out", Box::new(move |t| t.remove(sw))),
            ("a child put back", Box::new(move |t| t.insert(col, sw, Some(1)))),
        ];
        for (what, f) in &cases {
            tw.change(f);
            assert!(tw.frame(&mut fonts, what), "{what}: no layout ran");
            tw.settle(&mut fonts, what);
        }

        // a child destroyed and its id taken by a widget made after
        tw.change(|t| t.destroy(id(t, "row4")));
        tw.settle(&mut fonts, "destroyed");
        tw.change(|t| {
            let k = plain(t, &bundle, sb, "SizeBox", "row5");
            t.widget_mut(k).h_override = 120.0;
        });
        assert!(tw.frame(&mut fonts, "made"), "a new child: no layout ran");
        tw.settle(&mut fonts, "made");

        // the area and the scale
        tw.area.size = [280.0, 420.0];
        assert!(tw.frame(&mut fonts, "area"));
        tw.settle(&mut fonts, "area");
        tw.scale = 2.0;
        assert!(tw.frame(&mut fonts, "scale"));
        tw.settle(&mut fonts, "scale");

        // an inner widget measured on its own at another scale: the root's layout no longer holds
        let _ = measure_widget(&mut tw.a, &mut fonts, col, 1.0);
        measure(&mut tw.b, &mut fonts, col, 1.0);
        assert!(tw.frame(&mut fonts, "inner measure"), "an inner measure left the root's layout");
        tw.settle(&mut fonts, "inner measure");
        assert!(!tw.frame(&mut fonts, "settled"));

        // only a wrapping text's width changes (the scale box, whose area its next measure reads too, collapsed): its
        // next measure wraps at the new width
        tw.change(|t| t.widget_mut(id(t, "scale")).vis = Vis::Collapsed);
        tw.settle(&mut fonts, "scale box collapsed");
        tw.area.size = [160.0, 420.0];
        assert!(tw.frame(&mut fonts, "narrow"));
        assert_eq!(tw.settle(&mut fonts, "narrow"), 1, "the text wraps again on the next frame");
    }

    #[test]
    fn a_projected_root_moves_like_a_full_arrange() {
        let Some((bundle, mut fonts)) = env() else { return };
        let (mut t, root) = build(&bundle);
        t.widget_mut(root).clip = true;
        let area = Geometry { pos: [0.0, 0.0], size: [320.0, 400.0] };
        let mut tw = Twin { a: t.clone(), b: t, root, area, scale: 1.5 };
        tw.settle(&mut fonts, "first");

        // Arranging the WrapBox would fill its scratch slots again.
        assert!(!tw.a.wrap_slots.is_empty());
        tw.a.wrap_slots.clear();
        tw.projected(&mut fonts, [-7.0 / 3.0, 50.5], "move");
        tw.change(|t| t.widget_mut(root).transform.angle = 12.0);
        tw.projected(&mut fonts, [13.25, 4.0], "move and rotate clip");
        assert!(tw.a.wrap_slots.is_empty(), "a move arranged the children");
        tw.change(|t| t.widget_mut(root).vis = Vis::Hidden);
        tw.projected(&mut fonts, [13.5, 6.0], "hidden");
        tw.change(|t| t.widget_mut(root).vis = Vis::Visible);
        tw.projected(&mut fonts, [31.0, -0.5], "shown");

        let col = id(&tw.a, "col");
        tw.change(|t| t.widget_mut(col).offsets.l = 24.0);
        tw.projected(&mut fonts, [32.0, 1.0], "new offset");
        tw.settle(&mut fonts, "new offset");
        tw.area.size[0] = 270.0;
        tw.projected(&mut fonts, [33.0, 2.0], "resize");
        tw.settle(&mut fonts, "resize");
        tw.scale = 1.25;
        tw.projected(&mut fonts, [34.0, 3.0], "new DPI");
        tw.settle(&mut fonts, "new DPI");
        let _ = measure_widget(&mut tw.a, &mut fonts, col, 1.0);
        measure(&mut tw.b, &mut fonts, col, 1.0);
        tw.projected(&mut fonts, [35.0, 4.0], "inner measure");

        tw.change(|t| {
            let outer = t.create_plain(&bundle, "CanvasPanel", "outer");
            t.add(outer, root);
        });
        tw.settle(&mut fonts, "reparented");
        tw.a.wrap_slots.clear();
        tw.projected(&mut fonts, [36.0, 5.0], "reparented move");
        assert!(!tw.a.wrap_slots.is_empty(), "a nested widget skipped arrangement");

        // A collapsed root still arranges a child whose layout key was never taken.
        let mut t = Tree::empty(&bundle);
        let root = t.create_plain(&bundle, "CanvasPanel", "root");
        let child = plain(&mut t, &bundle, root, "SizeBox", "child");
        t.widget_mut(root).vis = Vis::Collapsed;
        let mut tw = Twin { a: t.clone(), b: t, root, area, scale: 1.5 };
        tw.projected(&mut fonts, [0.0, 0.0], "collapsed");
        tw.change(|t| t.widget_mut(child).offsets.l = 12.0);
        tw.projected(&mut fonts, [1.0, 0.0], "collapsed with new offset");
    }

    /// The visibility walk over the kept links answers as the widgets do after
    /// writes, a switcher's page, a widget taken out and one destroyed.
    #[test]
    fn visible_in_hierarchy_follows_the_writes() {
        fn walk(t: &Tree, w: WidgetId) -> bool {
            let mut c = w;
            loop {
                if !t.widget(c).shown() {
                    return false;
                }
                let Some(p) = t.widget(c).parent else { return true };
                if t.is_switcher(p) {
                    let pw = t.widget(p);
                    if usize::try_from(pw.active).ok().and_then(|i| pw.children.get(i)) != Some(&c) {
                        return false;
                    }
                }
                c = p;
            }
        }
        let b = Bundle::default();
        let (mut t, _) = build(&b);
        let check = |t: &Tree, what: &str| {
            for w in t.ids() {
                assert_eq!(visible_in_hierarchy(t, w), walk(t, w), "{what}: {}", t.widget(w).name);
            }
        };
        check(&t, "made");
        let (sw, col, inner) = (id(&t, "switch"), id(&t, "col"), id(&t, "inner"));
        t.widget_mut(sw).active = 1;
        check(&t, "page");
        t.widget_mut(col).vis = Vis::Hidden;
        check(&t, "hidden");
        t.widget_mut(col).vis = Vis::SelfHitTestInvisible;
        t.remove(inner);
        check(&t, "taken out");
        t.destroy(sw);
        check(&t, "destroyed");
        let k = t.create_plain(&b, "SizeBox", "new");
        t.add(col, k);
        check(&t, "made again");
    }

    /// A destroyed widget's ids go stale: its index is taken again under the next generation, the old id names no
    /// widget, and the counts follow.
    #[test]
    fn destroyed_ids_go_stale_and_their_index_is_taken_again() {
        let b = Bundle::default();
        let (mut t, _) = build(&b);
        let (made, held) = (t.births(), t.in_use());
        let col = id(&t, "col");
        let row = id(&t, "row4");
        t.destroy(row);
        assert!(!t.alive(row));
        assert_eq!(t.in_use(), held - 1);
        assert!(t.ids().all(|w| w != row));
        let k = t.create_plain(&b, "SizeBox", "new");
        assert_eq!(k.index(), row.index());
        assert_ne!(k, row);
        assert!(t.alive(k) && !t.alive(row));
        t.add(col, k);
        assert_eq!((t.births(), t.in_use()), (made + 1, held));
        assert!(t.born(k) > t.born(col));
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| t.widget(row).name.clone())).is_err());
    }
}
