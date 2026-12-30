//! A fighter portrait with a projecting nameplate. The level or lock state and all four perk slots
//! stay attached to that card while it moves beside the equipper.

use super::*;
use crate::menu::screens::results::cards::dots;
use crate::menu::widgets::perks::perk_info;
use crate::slate::resolve;

const LEAN: [f64; 2] = [-5., 0.];
const MINT: u32 = 0xadffed;

#[derive(Debug)]
pub(super) struct Card {
    pub sel: usize,
    pub root: WidgetId,
    clip: WidgetId,
    art: WidgetId,
    image: WidgetId,
    shadow: WidgetId,
    pending: WidgetId,
    pick: Option<Portrait>,
    you: Option<WidgetId>,
    ribbon: WidgetId,
    name: WidgetId,
    badge: Badge,
    details: WidgetId,
    fighter: WidgetId,
    variant: WidgetId,
    strip: WidgetId,
    slots: [Slot; 4],
    border: [WidgetId; 4],
}

impl Card {
    pub fn new(cx: &mut Cx<'_>, board: WidgetId, p: &Player, ffa: bool, player: bool) -> Self {
        let root = canvas(cx, board, "LineupCard");
        let tone = if ffa { col(0x3776ba) } else { p.color };
        backdrop(cx, root, tone);
        let clip = canvas(cx, root, "LineupCrop");
        wd(cx, clip).clip = true;
        let art = canvas(cx, clip, "LineupPose");
        fill(cx, art);
        let shadow = picture(cx, "Icon", None, [1.; 2], alpha(col(0x080e30), 0.34));
        place(cx, art, shadow, [0.; 4]);
        let pose = picture(cx, "Icon", None, [1.; 2], WHITE);
        place(cx, art, pose, [0.; 4]);
        let pending = line(cx, art, [0.; 4], "?", 100., col(0xb1cef3), HAlign::Center);
        let you = p.local.then(|| {
            let tag = canvas(cx, root, "LineupYou");
            let bg = image(cx, tag, None, col(GOLD));
            fill(cx, bg);
            wd(cx, bg).transform.shear = [-12., 0.];
            line(cx, tag, [2., 0., 44., 25.], words::seats::YOU, 18., col(INK), HAlign::Center);
            tag
        });

        let details = image(cx, root, None, alpha(col(0x0d193e), 0.82));
        wd(cx, details).transform.shear = LEAN;
        let fighter = line(cx, root, [0.; 4], "", 20., WHITE, HAlign::Left);
        let variant = line(cx, root, [0.; 4], "", 15., col(0xc1dfef), HAlign::Right);
        wd(cx, variant).typeface = Some("Norms-ExtraBold".into());
        let strip = image(cx, root, None, alpha(col(0x09152c), 0.92));
        wd(cx, strip).transform.shear = LEAN;
        let slots = std::array::from_fn(|i| Slot::new(cx, root, i));
        let border = std::array::from_fn(|_| image(cx, root, None, col(GOLD)));
        let ribbon = canvas(cx, root, "LineupName");
        for (dy, tint) in [(5., alpha(col(0x080d2c), 0.48)), (0., tone)] {
            let id = image(cx, ribbon, None, tint);
            fill(cx, id);
            let t = &mut wd(cx, id).transform;
            t.shear = [-13., 0.];
            t.translation[1] = dy * SCALE;
        }
        let name = line(cx, ribbon, [0.; 4], &p.name, 26., col(GOLD), HAlign::Left);
        wd(cx, name).outline_color = col(0x14172e);
        let badge = Badge::new(cx, ribbon, player, p);
        Self {
            sel: p.sel,
            root,
            clip,
            art,
            image: pose,
            shadow,
            pending,
            pick: None,
            you,
            ribbon,
            name,
            badge,
            details,
            fighter,
            variant,
            strip,
            slots,
            border,
        }
    }

    pub fn texture(&self) -> Option<&str> {
        self.pick.as_ref().map(|p| p.tex.as_str())
    }

    pub fn set_pick(&mut self, cx: &mut Cx<'_>, pick: Option<Portrait>) {
        self.pick = pick;
        self.show_pick(cx);
    }

    /// Keep a full-size, undistorted pose under a slanted clip. The duel's portrait can rise past the rim.
    fn show_pick(&self, cx: &mut Cx<'_>) {
        let Margin { t: clip_top, r, b, .. } = wd(cx, self.clip).offsets;
        let (w, h) = (r / SCALE, b / SCALE);
        visible(cx, self.pending, self.pick.is_none());
        visible(cx, self.image, self.pick.is_some());
        visible(cx, self.shadow, self.pick.is_some());
        let Margin { l, t, r, b } = wd(cx, self.details).offsets;
        let [x, y, width, height] = [l, t, r, b].map(|v| v / SCALE);
        let stack = height >= 60.;
        let pad = (width * 0.04).min(20.);
        let width = width - 2. * pad;
        let fighter_size = if height >= 54. {
            26.
        } else if width < 240. {
            18.
        } else {
            21.
        };
        let Some(p) = &self.pick else {
            label(cx, self.pending, [0., 0., w, h], (h * 0.78).min(166.));
            wd(cx, self.fighter).text = labels::NO_PICK.into();
            label(cx, self.fighter, [x + pad, y, width, height], fighter_size);
            wd(cx, self.variant).text.clear();
            wd(cx, self.image).tex = None;
            wd(cx, self.shadow).tex = None;
            return;
        };
        let [l, t, r, b] = p.rect(w, h, clip_top < 0.);
        at(cx, self.image, [l, t, r, b]);
        at(cx, self.shadow, [l - 4., t + 6., r, b]);
        wd(cx, self.image).tex = Some(p.tex.clone());
        wd(cx, self.shadow).tex = Some(p.tex.clone());
        wd(cx, self.fighter).text.clone_from(&p.fighter);
        wd(cx, self.variant).text.clone_from(&p.variant);

        // A variant has its own line on a double's tall card and the right half of a short one.
        let first = if p.variant.is_empty() || stack { width } else { width * 0.51 };
        let stacked = stack && !p.variant.is_empty();
        let top = if stacked { 0.56 * height } else { height };
        label(cx, self.fighter, [x + pad, y, first, top], fighter_size);
        wd(cx, self.variant).h_align = if stack { HAlign::Left } else { HAlign::Right };
        let rect = if stack {
            [x + pad, y + top - 4., width, height - top]
        } else {
            [x + pad + first, y, width - first, height]
        };
        label(cx, self.variant, rect, (height * 0.42).clamp(12., 18.));
    }

    pub fn place(&self, cx: &mut Cx<'_>, rect: Rect, phase: Phase, duel: bool) {
        let show = phase.perks_visible();
        let f = plan::face(rect, show, duel);
        at(cx, self.root, rect);
        at(cx, self.clip, f.portrait);
        if !duel {
            wd(cx, self.clip).transform.shear = LEAN;
            wd(cx, self.art).transform.shear = [-LEAN[0], 0.];
        }
        if let Some(tag) = self.you {
            at(cx, tag, [12., 9., 48., 25.]);
        }
        at(cx, self.details, f.details);
        self.show_pick(cx);
        at(cx, self.ribbon, f.plate);
        let [_, _, w, h] = f.plate;
        let pad = (w * 0.05).clamp(10., 28.);
        let tag = self.badge.place(cx, phase, w, h, pad);
        let size = h * 0.58;
        wd(cx, self.name).outline = size * SCALE * 0.07;
        wd(cx, self.name).h_align = if tag == 0. && rect[3] > 370. { HAlign::Center } else { HAlign::Left };
        label(cx, self.name, [pad, 0., w - 2. * pad - tag, h], size);
        visible(cx, self.strip, show);
        if show {
            at(cx, self.strip, f.strip);
        }
        for (slot, bounds) in self.slots.iter().zip(f.slots) {
            slot.place(cx, show, bounds);
        }
        self.focus(cx, None);
    }

    pub fn ready(&self, cx: &mut Cx<'_>, phase: Phase, ready: bool) {
        self.badge.ready(cx, phase, ready);
    }

    pub fn perks(&self, cx: &mut Cx<'_>, ids: &[Option<String>]) {
        for (i, slot) in self.slots.iter().enumerate() {
            slot.set(cx, ids.get(i).and_then(Option::as_deref));
        }
    }

    pub fn slots(&self) -> impl Iterator<Item = (usize, usize, WidgetId)> + '_ {
        self.slots.iter().enumerate().map(|(i, slot)| (self.sel, i, slot.image))
    }

    pub fn focus(&self, cx: &mut Cx<'_>, index: Option<usize>) {
        let Some(target) = index.and_then(|i| self.slots.get(i)) else {
            for id in self.border {
                visible(cx, id, false);
            }
            return;
        };
        let Margin { l, t, r, b } = wd(cx, target.image).offsets;
        let [x, y, w, h] = [l, t, r, b].map(|v| v / SCALE);
        let bounds = [[x - 2., y - 2., w + 4., 2.], [x - 2., y + h, w + 4., 2.], [x - 2., y, 2., h], [x + w, y, 2., h]];
        for (edge, rect) in self.border.into_iter().zip(bounds) {
            at(cx, edge, rect);
            visible(cx, edge, true);
        }
    }
}

fn backdrop(cx: &mut Cx<'_>, root: WidgetId, tone: Rgba) {
    let frame = canvas(cx, root, "LineupFrame");
    fill(cx, frame);
    wd(cx, frame).transform.shear = LEAN;
    let shadow = image(cx, frame, None, alpha(col(0x070c28), 0.48));
    fill(cx, shadow);
    wd(cx, shadow).transform.translation[1] = 8. * SCALE;
    let tint = |n: f64| [tone[0] * n, tone[1] * n, tone[2] * n, 1.];
    let rim = image(cx, frame, None, tint(1.75));
    fill(cx, rim);
    let inner = canvas(cx, frame, "LineupPanel");
    fill(cx, inner);
    let edge = 3. * SCALE;
    wd(cx, inner).offsets = Margin { l: edge, t: edge, r: edge, b: edge };
    let base = image(cx, inner, None, tint(0.25));
    fill(cx, base);
    dots(cx, inner, [0., 0., 512., 512.], tint(0.46), tint(0.15));
    if let Some(&dots) = cx.view.tree().widget(inner).children.last() {
        fill(cx, dots);
    }
}

#[derive(Debug)]
struct Badge {
    root: WidgetId,
    bg: WidgetId,
    label: WidgetId,
    icon: WidgetId,
    level: String,
}

impl Badge {
    fn new(cx: &mut Cx<'_>, ribbon: WidgetId, player: bool, p: &Player) -> Self {
        let root = canvas(cx, ribbon, "LineupStatus");
        let bg = image(cx, root, None, col(INK));
        fill(cx, bg);
        wd(cx, bg).transform.shear = [-11., 0.];
        let icon = image(cx, root, None, WHITE);
        let label = line(cx, root, [0.; 4], "", 16., WHITE, HAlign::Center);
        wd(cx, label).shadow_offset = [0.; 2];
        let level = if !player {
            String::new()
        } else if p.bot {
            words::BOT_TAG.into()
        } else {
            // UI_Perks_Loadout labelCharacterLevel.
            p.level
                .map(|n| cx.view.game_text("72786BB14825F4DBD449A29E888EBA98").replace("{number}", &n.to_string()))
                .unwrap_or_default()
        };
        Self { root, bg, label, icon, level }
    }

    fn place(&self, cx: &mut Cx<'_>, phase: Phase, w: f64, h: f64, pad: f64) -> f64 {
        let choosing = phase.choosing();
        if !choosing && self.level.is_empty() {
            visible(cx, self.root, false);
            return 0.;
        }
        visible(cx, self.root, true);
        visible(cx, self.icon, choosing);
        let size = if choosing { (h * 0.36).min(21.) } else { 16. };
        let width = if choosing { 7.3 * size } else { 64. };
        let height = if choosing { 1.8 * size } else { 23. };
        at(cx, self.root, [w - pad - width, (h - height) / 2., width, height]);
        if choosing {
            at(cx, self.icon, [size * 0.45, (height - size) / 2., size, size]);
            label(cx, self.label, [1.65 * size, 0., width - 2. * size, height], size);
            wd(cx, self.bg).color = col(INK);
            self.ready(cx, phase, false);
        } else {
            label(cx, self.label, [2., 0., width - 4., height], size);
            wd(cx, self.bg).color = col(GOLD);
            wd(cx, self.label).text.clone_from(&self.level);
            wd(cx, self.label).color = col(INK);
        }
        width + 6.
    }

    fn ready(&self, cx: &mut Cx<'_>, phase: Phase, ready: bool) {
        if !phase.choosing() {
            return;
        }
        let (s, icon, color) = if ready {
            let s = if phase == Phase::Fighters { labels::LOCKED } else { words::SLOT_READY };
            (s, "ui_icons_circlecheck", col(MINT))
        } else {
            (labels::CHOOSING, "ui_icons_spinner", col(GOLD))
        };
        wd(cx, self.icon).tex = Some(icon.into());
        wd(cx, self.icon).color = color;
        wd(cx, self.label).text = s.into();
        wd(cx, self.label).color = color;
    }
}

#[derive(Debug)]
struct Slot {
    empty: WidgetId,
    image: WidgetId,
    initials: WidgetId,
}

impl Slot {
    fn new(cx: &mut Cx<'_>, root: WidgetId, index: usize) -> Self {
        let empty = canvas(cx, root, "LineupDiamond");
        for (size, color) in [(1., if index == 0 { 0x7c7562 } else { 0x536988 }), (0.87, 0x263957)] {
            let bg = image(cx, empty, Some("UI_perkItemBG"), col(color));
            fill(cx, bg);
            wd(cx, bg).transform.scale = [size; 2];
        }
        let image = image(cx, root, None, WHITE);
        let initials = line(cx, root, [0.; 4], "", 16., col(INK), HAlign::Center);
        wd(cx, initials).shadow_offset = [0.; 2];
        Self { empty, image, initials }
    }

    fn place(&self, cx: &mut Cx<'_>, show: bool, [x, y, w, h]: Rect) {
        at(cx, self.empty, [x + w * 0.13, y + h * 0.13, 0.74 * w, 0.74 * h]);
        at(cx, self.image, [x, y, w, h]);
        label(cx, self.initials, [x + w * 0.2, y + h * 0.2, 0.6 * w, 0.6 * h], w * 0.42);
        let known = wd(cx, self.image).tex.is_some();
        visible(cx, self.empty, show && !known);
        visible(cx, self.image, show && known);
        visible(cx, self.initials, show);
    }

    fn set(&self, cx: &mut Cx<'_>, id: Option<&str>) {
        // A custom fighter can supply a signature without art. Like UI_Perks_Item, show its
        // initials on the signature diamond so it remains distinguishable from an unused slot.
        let mut initials = String::new();
        let tex = id.and_then(|k| perk_info(cx.view, k)).map(|p| {
            let name = p.icon.as_deref().unwrap_or_else(|| {
                initials = p.name.split_whitespace().filter_map(|s| s.chars().next()).collect();
                "UI_perkItemBG"
            });
            resolve(&cx.view.bundle, name)
        });
        wd(cx, self.image).color = if initials.is_empty() { WHITE } else { col(GOLD) };
        wd(cx, self.initials).text = initials;
        if let Some(name) = &tex {
            cx.view.load_texture(name);
        }
        visible(cx, self.empty, tex.is_none());
        visible(cx, self.image, tex.is_some());
        wd(cx, self.image).tex = tex;
    }
}
