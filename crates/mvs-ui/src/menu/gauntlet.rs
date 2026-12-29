//! (the port's own) The Gauntlet's screens, drawn over the held World: the draft (three cards in their rarity's frame
//! with icon, name, level, the next level's effect, kind tags and the evolution hint, the Reroll / Banish / Skip
//! buttons with their counts, the banked picks), the shop (five slots with prices, Continue) and the end page (the
//! result, the score, the run's stats, the build, "New best", Play Again / Change Fighter / Back). Each is a blurred,
//! dimmed screen. The input is the window's menu input read directly (mouse, keys, a pad's buttons), turned into the
//! run's [`Choice`]s; the match loop sends them through `gauntlet::choose`.
//!
//! Keys of the draft: Left / Right choose a card (Up / Down move between the cards and the buttons), Enter or Space
//! takes the card or presses the button chosen, R rerolls, B banishes (it asks for the card to banish next; B again
//! cancels; Escape is the pause menu's), S skips. A pad: the d-pad chooses, A takes, X rerolls, LB banishes, Y skips,
//! B cancels a banish. The shop: Left / Right choose a slot, Enter buys it, C or Down then Enter continues; a pad's A
//! buys, Y continues. The words are `custom_text`'s.

use mvs_sim::modes::gauntlet::catalogue::{self, CardId, Rarity};
use mvs_sim::modes::gauntlet::relics;
use mvs_sim::modes::gauntlet::{CardView, Choice, DraftView, EndStats, ShopSlotView, ShopView, Stock};

use super::custom_text as words;
use super::input::{MenuInput, MenuPad};
use crate::bundle::Rgba;
use crate::element::{BlurEl, DrawEffects, Element, ElementList, PaintGeometry};
pub use crate::hud::gauntlet::rarity_color;
use crate::hud::gauntlet::{STRIP_MAX, card_icon, frame, rect, text, unit};
use crate::hud::replay_bar::BarStyle;
use crate::text::{FontInfo, Fonts};

/// A pad's buttons (the standard mapping's indexes, `bindings::PAD_BUTTONS`).
const PAD_A: u32 = 1 << 0;
const PAD_B: u32 = 1 << 1;
const PAD_X: u32 = 1 << 2;
const PAD_Y: u32 = 1 << 3;
const PAD_LB: u32 = 1 << 4;
const PAD_UP: u32 = 1 << 12;
const PAD_DOWN: u32 = 1 << 13;
const PAD_LEFT: u32 = 1 << 14;
const PAD_RIGHT: u32 = 1 << 15;

/// The sizes of the layout, in pixels of a 1280 x 720 screen.
const CARD: [f64; 2] = [300.0, 420.0];
const GAP: f64 = 30.0;
const CARDS_Y: f64 = 116.0;
const BUTTON: [f64; 2] = [200.0, 48.0];
const BUTTONS_Y: f64 = 566.0;
const BUTTON_GAP: f64 = 24.0;
/// The shop's slots, the room between them and their top.
const SLOT: [f64; 2] = [224.0, 330.0];
const SLOT_GAP: f64 = 18.0;
const SLOTS_Y: f64 = 150.0;
const SHOP_BUTTON_Y: f64 = 540.0;

const DIM: Rgba = [0.02, 0.03, 0.08, 0.62];
const PLATE: Rgba = [0.05, 0.06, 0.14, 0.92];
const PLATE_OFF: Rgba = [0.05, 0.06, 0.14, 0.5];
const WHITE: Rgba = [0.95, 0.95, 0.95, 1.0];
const GREY: Rgba = [0.7, 0.72, 0.8, 1.0];
const FADED: Rgba = [0.7, 0.72, 0.8, 0.45];
const FOCUS: Rgba = [1.0, 1.0, 1.0, 1.0];
const GOLD: Rgba = [1.0, 0.8, 0.25, 1.0];

/// The pad's presses since its last read (None: not read yet, so a button already held is no press).
fn pressed(pads: &mut Vec<Option<u32>>, pad: usize, player: usize, state: MenuPad) -> u32 {
    if pads.len() <= pad {
        pads.resize(pad + 1, None);
    }
    let held = pads[pad].replace(state.buttons);
    super::manager::menu_buttons(held.map_or(0, |h| state.buttons & !h), player)
}

fn inside(r: [f64; 4], x: f64, y: f64) -> bool {
    x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
}

/// The 1280 x 720 layout's origin on a canvas of `size`.
fn origin(size: [u32; 2]) -> (f64, f64) {
    let u = unit(size);
    ((f64::from(size[0]) - 1280.0 * u) / 2.0, (f64::from(size[1]) - 720.0 * u) / 2.0)
}

// ---------- the draft ----------

/// What a press can land on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A card's place (0 to 2).
    Card(u8),
    Reroll,
    Banish,
    Skip,
}

const ORDER: [Target; 6] =
    [Target::Card(0), Target::Card(1), Target::Card(2), Target::Reroll, Target::Banish, Target::Skip];

/// Where each part stands on a canvas of `size` device pixels: the cards, then Reroll, Banish and Skip (x, y, w, h).
pub fn layout(size: [u32; 2]) -> [[f64; 4]; 6] {
    let u = unit(size);
    let (ox, oy) = origin(size);
    let cards_w = 3.0 * CARD[0] + 2.0 * GAP;
    let buttons_w = 3.0 * BUTTON[0] + 2.0 * BUTTON_GAP;
    let mut out = [[0.0; 4]; 6];
    for (i, r) in out.iter_mut().enumerate() {
        *r = if i < 3 {
            let x = (1280.0 - cards_w) / 2.0 + i as f64 * (CARD[0] + GAP);
            [ox + x * u, oy + CARDS_Y * u, CARD[0] * u, CARD[1] * u]
        } else {
            let x = (1280.0 - buttons_w) / 2.0 + (i - 3) as f64 * (BUTTON[0] + BUTTON_GAP);
            [ox + x * u, oy + BUTTONS_Y * u, BUTTON[0] * u, BUTTON[1] * u]
        };
    }
    out
}

/// The part under the pixel (x, y), if any.
pub fn hit(size: [u32; 2], x: f64, y: f64) -> Option<Target> {
    layout(size).iter().zip(ORDER).find(|(r, _)| inside(**r, x, y)).map(|(_, t)| t)
}

/// The open draft's input state: what is chosen, whether a banish is being asked for, the pointer and the pad's
/// buttons held.
#[derive(Clone, Debug, Default)]
pub struct Draft {
    focus: usize,
    banishing: bool,
    pointer: Option<(f64, f64)>,
    /// Each pad's buttons at its last read.
    pads: Vec<Option<u32>>,
}

impl Draft {
    /// The part chosen.
    pub fn focus(&self) -> Target {
        ORDER[self.focus]
    }

    /// A banish is being asked for: the next card taken is banished.
    pub fn banishing(&self) -> bool {
        self.banishing
    }

    fn has_card(view: &DraftView, i: usize) -> bool {
        view.cards.get(i).is_some_and(Option::is_some)
    }

    /// The first part that can be chosen at or after `from` going `step`, or `from` when none can.
    fn next(&self, view: &DraftView, from: usize, step: isize) -> usize {
        let mut i = from;
        for _ in 0..ORDER.len() {
            let n = i.checked_add_signed(step).filter(|&n| n < ORDER.len());
            match n {
                Some(n) if n / 3 == from / 3 => {
                    i = n;
                    if n >= 3 || Self::has_card(view, n) {
                        return n;
                    }
                }
                _ => break,
            }
        }
        from
    }

    /// The press of a part: a card is taken (or banished while a banish is asked for), a button pressed. None: a part
    /// that does nothing now (an empty place, a button with none left).
    pub fn press(&mut self, view: &DraftView, t: Target) -> Option<Choice> {
        match t {
            Target::Card(i) if Self::has_card(view, usize::from(i)) => {
                let banish = std::mem::take(&mut self.banishing);
                Some(if banish { Choice::Banish(i) } else { Choice::Pick(i) })
            }
            Target::Card(_) => None,
            Target::Reroll if view.rerolls > 0 => {
                self.banishing = false;
                Some(Choice::Reroll)
            }
            Target::Banish if view.banishes > 0 => {
                self.banishing = !self.banishing;
                None
            }
            Target::Skip => {
                self.banishing = false;
                Some(Choice::Skip)
            }
            Target::Reroll | Target::Banish => None,
        }
    }

    /// One frame's input on a canvas of `size`: the choices it makes, in order.
    pub fn frame(&mut self, input: &[MenuInput], view: &DraftView, size: [u32; 2]) -> Vec<Choice> {
        let mut out = Vec::new();
        // (the focus rests on a card that is there)
        if self.focus < 3
            && !Self::has_card(view, self.focus)
            && let Some(i) = (0..3).find(|&i| Self::has_card(view, i))
        {
            self.focus = i;
        }
        for i in input {
            let ask = match *i {
                MenuInput::Key { key, down: true, repeat, .. } if !repeat || matches!(key, "Left" | "Right") => {
                    self.key(key, view)
                }
                MenuInput::Pad { pad, player, state } => {
                    let pressed = pressed(&mut self.pads, pad, player, state);
                    self.pad(pressed, view)
                }
                MenuInput::MouseMove { x, y } => {
                    if self.pointer != Some((x, y))
                        && let Some(t) = hit(size, x, y)
                    {
                        self.focus = ORDER.iter().position(|&o| o == t).unwrap_or(self.focus);
                    }
                    self.pointer = Some((x, y));
                    None
                }
                MenuInput::MouseButton { button: 0, down: true } => {
                    self.pointer.and_then(|(x, y)| hit(size, x, y)).and_then(|t| {
                        self.focus = ORDER.iter().position(|&o| o == t).unwrap_or(self.focus);
                        self.press(view, t)
                    })
                }
                _ => None,
            };
            out.extend(ask);
        }
        out
    }

    fn key(&mut self, key: &str, view: &DraftView) -> Option<Choice> {
        match key {
            "Left" => self.focus = self.next(view, self.focus, -1),
            "Right" => self.focus = self.next(view, self.focus, 1),
            "Down" => self.focus = self.down(view),
            "Up" => self.focus = self.up(view),
            "Enter" | "SpaceBar" => return self.press(view, self.focus()),
            "R" => return self.press(view, Target::Reroll),
            "B" => return self.press(view, Target::Banish),
            "S" => return self.press(view, Target::Skip),
            _ => {}
        }
        None
    }

    fn pad(&mut self, pressed: u32, view: &DraftView) -> Option<Choice> {
        if pressed & PAD_LEFT != 0 {
            self.focus = self.next(view, self.focus, -1);
        }
        if pressed & PAD_RIGHT != 0 {
            self.focus = self.next(view, self.focus, 1);
        }
        if pressed & PAD_DOWN != 0 {
            self.focus = self.down(view);
        }
        if pressed & PAD_UP != 0 {
            self.focus = self.up(view);
        }
        if pressed & PAD_B != 0 {
            self.banishing = false;
        }
        for (bit, t) in
            [(PAD_A, None), (PAD_X, Some(Target::Reroll)), (PAD_LB, Some(Target::Banish)), (PAD_Y, Some(Target::Skip))]
        {
            if pressed & bit != 0 {
                return self.press(view, t.unwrap_or(self.focus()));
            }
        }
        None
    }

    /// From a card to the button below it, and the card from a button above.
    fn down(&self, _view: &DraftView) -> usize {
        match self.focus {
            i if i < 3 => 3 + i,
            i => i,
        }
    }

    fn up(&self, view: &DraftView) -> usize {
        match self.focus {
            i if i >= 3 => {
                let i = i - 3;
                if Self::has_card(view, i) { i } else { (0..3).find(|&c| Self::has_card(view, c)).unwrap_or(0) }
            }
            i => i,
        }
    }

    /// Draws the overlay on `layer` and the next ones over a canvas of `size` device pixels: the blur and the dim
    /// plate, the title, the cards and buttons. `picks`: the picks banked.
    #[allow(clippy::too_many_arguments, reason = "the canvas, the view and the drawing parts")]
    pub fn draw(
        &self,
        size: [u32; 2],
        layer: i32,
        view: &DraftView,
        picks: u32,
        style: &BarStyle,
        fonts: &mut Fonts,
        list: &mut ElementList,
    ) {
        let u = unit(size);
        backdrop(size, layer, list);
        let mid = f64::from(size[0]) / 2.0;
        let (oy, l) = (origin(size).1, layer + 1);
        let (title, tint) = if self.banishing {
            (words::GAUNTLET_BANISH_ASK.to_owned(), rarity_color(Rarity::Cursed))
        } else if let Some(floor) = view.floor {
            (words::gauntlet_floor(floor), rarity_color(floor))
        } else {
            (words::GAUNTLET_TITLE.to_owned(), WHITE)
        };
        text(list, fonts, l, style, [mid, oy + 56.0 * u], 0.5, 38.0 * u, &title, tint);
        text(list, fonts, l, style, [mid, oy + 92.0 * u], 0.5, 18.0 * u, &words::gauntlet_picks(picks), GREY);
        let rects = layout(size);
        for (i, card) in view.cards.iter().enumerate() {
            let focus = self.focus == i;
            match card {
                Some(c) => draw_card(rects[i], u, l, c, focus, self.banishing, style, fonts, list),
                None => rect(list, l, rects[i], PLATE_OFF),
            }
        }
        let labels = [
            (words::gauntlet_button(words::GAUNTLET_REROLL, view.rerolls), view.rerolls > 0, rects[3]),
            (words::gauntlet_button(words::GAUNTLET_BANISH, view.banishes), view.banishes > 0, rects[4]),
            (words::gauntlet_skip(view.skip_gold), true, rects[5]),
        ];
        for (k, (label, on, r)) in labels.iter().enumerate() {
            let focus = self.focus == 3 + k;
            let lit = k == 1 && self.banishing;
            rect(list, l, *r, if *on { PLATE } else { PLATE_OFF });
            let edge = if lit {
                rarity_color(Rarity::Cursed)
            } else if focus {
                FOCUS
            } else {
                [1.0, 1.0, 1.0, 0.25]
            };
            frame(list, l + 1, *r, (if focus { 3.0 } else { 1.5 }) * u, edge);
            let color = if *on { WHITE } else { FADED };
            text(list, fonts, l + 1, style, [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0], 0.5, 20.0 * u, label, color);
        }
        text(list, fonts, l, style, [mid, oy + 650.0 * u], 0.5, 16.0 * u, words::GAUNTLET_HINT, FADED);
    }
}

/// The blur over what was drawn and the dimming plate over it.
fn backdrop(size: [u32; 2], layer: i32, list: &mut ElementList) {
    let geometry = PaintGeometry { size: size.map(f64::from), transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
    list.push(layer, None, DrawEffects::NONE, Element::Blur(BlurEl { geometry, strength: 6.0 }));
    rect(list, layer, [0.0, 0.0, f64::from(size[0]), f64::from(size[1])], DIM);
}

/// Breaks `s` into lines no wider than `width` pixels at the font `info`.
fn wrap(fonts: &mut Fonts, info: &FontInfo, s: &str, width: f64) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in s.split_whitespace() {
        let joined = lines.last().map_or_else(|| word.to_owned(), |l| format!("{l} {word}"));
        if lines.last().is_some() && fonts.measure(info, &joined, 1.0).width > width {
            lines.push(word.to_owned());
        } else if let Some(l) = lines.last_mut() {
            *l = joined;
        } else {
            lines.push(joined);
        }
    }
    lines
}

/// A font of the style's typeface at `size`.
fn font(style: &BarStyle, size: f64) -> FontInfo {
    FontInfo { typeface: style.typeface.clone(), size, outline: style.outline, ..FontInfo::default() }
}

/// The card's top line: its rarity, or what kind of card it is.
fn kind_line(c: &CardView) -> &'static str {
    if c.cursed {
        words::GAUNTLET_CURSED
    } else if c.evolution {
        words::GAUNTLET_EVOLUTION
    } else {
        words::gauntlet_rarity(c.rarity)
    }
}

/// The card's hint line: the evolution it is a part of ("Evolves with ..."), or the two cards an evolution fuses.
fn hint_line(c: &CardView) -> String {
    let name = |id: CardId| words::gauntlet_card_name(catalogue::key(id)).to_owned();
    if let Some((a, b)) = c.parts {
        return words::gauntlet_fuses(&name(a), &name(b));
    }
    c.evolves_with
        .iter()
        .flatten()
        .map(|e| words::gauntlet_evolves(&name(e.with), &name(e.evolution)))
        .collect::<Vec<_>>()
        .join("  ")
}

#[allow(clippy::too_many_arguments)]
fn draw_card(
    r: [f64; 4],
    u: f64,
    layer: i32,
    c: &CardView,
    focus: bool,
    banishing: bool,
    style: &BarStyle,
    fonts: &mut Fonts,
    list: &mut ElementList,
) {
    let key = catalogue::key(c.id);
    let color = rarity_color(c.rarity);
    rect(list, layer, r, PLATE);
    rect(list, layer, [r[0], r[1], r[2], 8.0 * u], color);
    let edge = if focus && banishing {
        rarity_color(Rarity::Cursed)
    } else if focus {
        FOCUS
    } else {
        color
    };
    frame(list, layer + 1, r, (if focus { 4.0 } else { 2.0 }) * u, edge);
    let cx = r[0] + r[2] / 2.0;
    text(list, fonts, layer + 1, style, [cx, r[1] + 28.0 * u], 0.5, 15.0 * u, kind_line(c), color);
    // the icon
    let icon = 64.0 * u;
    card_icon(list, fonts, layer + 1, style, [cx - icon / 2.0, r[1] + 44.0 * u, icon, icon], c.id, 0, color, u);
    // the name, one line or two
    let name = words::gauntlet_card_name(key);
    let info = font(style, 27.0 * u);
    let mut y = r[1] + 136.0 * u;
    for line in wrap(fonts, &info, name, r[2] - 36.0 * u).iter().take(2) {
        text(list, fonts, layer + 1, style, [cx, y], 0.5, 27.0 * u, line, WHITE);
        y += 31.0 * u;
    }
    // the level the pick gives, then the effect at that level
    let max = if c.max_level > 0 { c.max_level } else { catalogue::card_of(c.id).map_or(1, |row| row.max_level) };
    let level = words::gauntlet_level(c.level, max);
    let ly = r[1] + 208.0 * u;
    text(list, fonts, layer + 1, style, [cx, ly], 0.5, 17.0 * u, &level, color);
    let effect = words::gauntlet_level_effect(words::gauntlet_card_effect(key), c.level);
    let info = font(style, 18.0 * u);
    let mut y = r[1] + 238.0 * u;
    for line in wrap(fonts, &info, &effect, r[2] - 40.0 * u).iter().take(4) {
        text(list, fonts, layer + 1, style, [cx, y], 0.5, 18.0 * u, line, GREY);
        y += 23.0 * u;
    }
    // the kind tags and the evolution hint
    let tags = words::gauntlet_tags(c.tags);
    text(list, fonts, layer + 1, style, [cx, r[1] + 352.0 * u], 0.5, 15.0 * u, &tags, color);
    let hint = hint_line(c);
    let info = font(style, 14.0 * u);
    let mut y = r[1] + 378.0 * u;
    for line in wrap(fonts, &info, &hint, r[2] - 30.0 * u).iter().take(2) {
        text(list, fonts, layer + 1, style, [cx, y], 0.5, 14.0 * u, line, rarity_color(Rarity::Evolution));
        y += 17.0 * u;
    }
}

// ---------- the end page ----------

/// What the end page shows of a finished run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EndView {
    pub won: bool,
    /// The wave the run reached, and the run's waves.
    pub wave: u32,
    pub waves: u32,
    pub score: u32,
    pub seconds: f64,
    pub stats: EndStats,
    /// The cards taken, in pick order, with their level.
    pub build: Vec<(CardId, u8)>,
    /// The run beat the fighter's best score (and was saved), and the best after it.
    pub new_best: bool,
    pub best_score: u32,
}

/// What the end page's buttons ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndAsk {
    /// Back to the main menu.
    Back,
    /// Another run of the same fighter, a new seed.
    Again,
    /// Back to the Gauntlet's fighter pick.
    Change,
}

/// The end page's buttons (x, y, w, h): Play Again, Change Fighter, Back.
pub fn end_layout(size: [u32; 2]) -> [[f64; 4]; 3] {
    let u = unit(size);
    let (ox, oy) = origin(size);
    let total = 3.0 * BUTTON[0] + 2.0 * BUTTON_GAP;
    [0, 1, 2].map(|i| {
        let x = (1280.0 - total) / 2.0 + f64::from(i) * (BUTTON[0] + BUTTON_GAP);
        [ox + x * u, oy + 590.0 * u, BUTTON[0] * u, BUTTON[1] * u]
    })
}

const END_ORDER: [EndAsk; 3] = [EndAsk::Again, EndAsk::Change, EndAsk::Back];

/// The end page's input state.
#[derive(Clone, Debug, Default)]
pub struct End {
    /// 0 Play Again, 1 Change Fighter, 2 Back.
    focus: usize,
    pointer: Option<(f64, f64)>,
    pads: Vec<Option<u32>>,
}

impl End {
    pub fn focus(&self) -> EndAsk {
        END_ORDER[self.focus.min(2)]
    }

    /// One frame's input: what it asks for.
    pub fn frame(&mut self, input: &[MenuInput], size: [u32; 2]) -> Option<EndAsk> {
        let at = |x: f64, y: f64| end_layout(size).iter().position(|r| inside(*r, x, y));
        let mut ask = None;
        for i in input {
            match *i {
                MenuInput::Key { key, down: true, repeat: false, .. } => match key {
                    "Left" | "Up" => self.focus = self.focus.saturating_sub(1),
                    "Right" | "Down" => self.focus = (self.focus + 1).min(2),
                    "Enter" | "SpaceBar" => ask = ask.or(Some(self.focus())),
                    _ => {}
                },
                MenuInput::Pad { pad, player, state } => {
                    let pressed = pressed(&mut self.pads, pad, player, state);
                    if pressed & PAD_LEFT != 0 {
                        self.focus = self.focus.saturating_sub(1);
                    }
                    if pressed & PAD_RIGHT != 0 {
                        self.focus = (self.focus + 1).min(2);
                    }
                    if pressed & PAD_A != 0 {
                        ask = ask.or(Some(self.focus()));
                    }
                    if pressed & PAD_B != 0 {
                        ask = ask.or(Some(EndAsk::Back));
                    }
                }
                MenuInput::MouseMove { x, y } => {
                    if self.pointer != Some((x, y))
                        && let Some(k) = at(x, y)
                    {
                        self.focus = k;
                    }
                    self.pointer = Some((x, y));
                }
                MenuInput::MouseButton { button: 0, down: true } => {
                    if let Some(k) = self.pointer.and_then(|(x, y)| at(x, y)) {
                        self.focus = k;
                        ask = ask.or(Some(self.focus()));
                    }
                }
                _ => {}
            }
        }
        ask
    }

    /// Draws the end page: the blurred World, the result, the score, the stats, the build and the buttons.
    pub fn draw(
        &self,
        size: [u32; 2],
        layer: i32,
        v: &EndView,
        style: &BarStyle,
        fonts: &mut Fonts,
        list: &mut ElementList,
    ) {
        let u = unit(size);
        backdrop(size, layer, list);
        let (ox, oy) = origin(size);
        let mid = f64::from(size[0]) / 2.0;
        let l = layer + 1;
        let (head, tint) = if v.won {
            (words::GAUNTLET_VICTORY.to_owned(), rarity_color(Rarity::Legendary))
        } else {
            (words::gauntlet_fell(v.wave), rarity_color(Rarity::Cursed))
        };
        text(list, fonts, l, style, [mid, oy + 80.0 * u], 0.5, 56.0 * u, &head, tint);
        if v.won {
            text(list, fonts, l, style, [mid, oy + 124.0 * u], 0.5, 18.0 * u, &words::gauntlet_won(v.waves), GREY);
        }
        text(list, fonts, l, style, [mid, oy + 176.0 * u], 0.5, 34.0 * u, &words::gauntlet_score(v.score), WHITE);
        if v.new_best {
            text(list, fonts, l, style, [mid, oy + 214.0 * u], 0.5, 22.0 * u, words::GAUNTLET_NEW_BEST, GOLD);
        }
        // the stats, a column of label and value
        let best = if v.new_best { 0 } else { v.best_score };
        let rows = words::gauntlet_end_rows(&words::gauntlet_clock(v.seconds), &v.stats, best);
        let (left, right) = (ox + 440.0 * u, ox + 840.0 * u);
        for (i, (label, value)) in rows.iter().enumerate() {
            let y = oy + (252.0 + i as f64 * 27.0) * u;
            text(list, fonts, l, style, [left, y], 0.0, 19.0 * u, label, GREY);
            text(list, fonts, l, style, [right, y], 1.0, 19.0 * u, value, WHITE);
        }
        // the build
        let (bx, by) = (mid, oy + 500.0 * u);
        let label = if v.build.is_empty() { words::GAUNTLET_NO_BUILD } else { words::GAUNTLET_YOUR_BUILD };
        text(list, fonts, l, style, [bx, by - 14.0 * u], 0.5, 16.0 * u, label, GREY);
        let icon = 38.0 * u;
        let n = v.build.len().min(STRIP_MAX);
        let x0 = mid - (n as f64 * (icon + 6.0 * u) - 6.0 * u) / 2.0;
        for (i, &(id, level)) in v.build.iter().take(STRIP_MAX).enumerate() {
            let edge = catalogue::card_of(id).map_or(WHITE, |c| rarity_color(c.rarity));
            let r = [x0 + i as f64 * (icon + 6.0 * u), by + 4.0 * u, icon, icon];
            card_icon(list, fonts, l, style, r, id, level, edge, u);
        }
        for (k, (label, r)) in [words::GAUNTLET_AGAIN, words::GAUNTLET_CHANGE, words::GAUNTLET_BACK]
            .iter()
            .zip(end_layout(size))
            .enumerate()
        {
            rect(list, l, r, PLATE);
            let edge = if self.focus == k { FOCUS } else { [1.0, 1.0, 1.0, 0.25] };
            frame(list, l + 1, r, (if self.focus == k { 3.0 } else { 1.5 }) * u, edge);
            text(list, fonts, l + 1, style, [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0], 0.5, 20.0 * u, label, WHITE);
        }
    }
}

// ---------- the shop ----------

/// What a press in the shop can land on: a slot (0 to 4) or Continue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShopTarget {
    Slot(u8),
    Continue,
}

/// The shop's five slots (x, y, w, h) and the Continue button, on a canvas of `size` device pixels.
pub fn shop_layout(size: [u32; 2]) -> ([[f64; 4]; 5], [f64; 4]) {
    let u = unit(size);
    let (ox, oy) = origin(size);
    let total = 5.0 * SLOT[0] + 4.0 * SLOT_GAP;
    let slots = [0, 1, 2, 3, 4].map(|i| {
        let x = (1280.0 - total) / 2.0 + f64::from(i) * (SLOT[0] + SLOT_GAP);
        [ox + x * u, oy + SLOTS_Y * u, SLOT[0] * u, SLOT[1] * u]
    });
    let button = [ox + (1280.0 - BUTTON[0]) / 2.0 * u, oy + SHOP_BUTTON_Y * u, BUTTON[0] * u, BUTTON[1] * u];
    (slots, button)
}

/// The shop's input state: the slot chosen (5: Continue), the pointer and the pad's buttons held.
#[derive(Clone, Debug, Default)]
pub struct Shop {
    focus: usize,
    pointer: Option<(f64, f64)>,
    pads: Vec<Option<u32>>,
}

impl Shop {
    /// The part chosen.
    pub fn focus(&self) -> ShopTarget {
        if self.focus >= 5 { ShopTarget::Continue } else { ShopTarget::Slot(self.focus as u8) }
    }

    fn at(size: [u32; 2], x: f64, y: f64) -> Option<usize> {
        let (slots, b) = shop_layout(size);
        slots.iter().position(|r| inside(*r, x, y)).or_else(|| inside(b, x, y).then_some(5))
    }

    /// The press of a part: a slot bought (None: bought already, or past the gold), or Continue.
    fn press(view: Option<&ShopView>, t: ShopTarget) -> Option<Choice> {
        match t {
            ShopTarget::Continue => Some(Choice::Continue),
            ShopTarget::Slot(i) => {
                let s = view?.slots.get(usize::from(i))?;
                (s.affordable && !s.bought).then_some(Choice::Buy(i))
            }
        }
    }

    /// One frame's input: the choices it makes. `view`: the open shop (None: only Continue is there).
    pub fn frame(&mut self, input: &[MenuInput], view: Option<&ShopView>, size: [u32; 2]) -> Vec<Choice> {
        let mut out = Vec::new();
        if view.is_none() {
            self.focus = 5;
        }
        for i in input {
            let ask = match *i {
                MenuInput::Key { key, down: true, repeat, .. } if !repeat || matches!(key, "Left" | "Right") => {
                    match key {
                        "Left" if view.is_some() && self.focus > 0 => {
                            self.focus = if self.focus == 5 { 4 } else { self.focus - 1 };
                            None
                        }
                        "Right" if view.is_some() && self.focus < 4 => {
                            self.focus += 1;
                            None
                        }
                        "Down" => {
                            self.focus = 5;
                            None
                        }
                        "Up" if view.is_some() => {
                            self.focus = self.focus.min(4);
                            None
                        }
                        "Enter" | "SpaceBar" => Self::press(view, self.focus()),
                        "C" => Some(Choice::Continue),
                        _ => None,
                    }
                }
                MenuInput::Pad { pad, player, state } => {
                    let p = pressed(&mut self.pads, pad, player, state);
                    if p & PAD_LEFT != 0 && view.is_some() && self.focus > 0 {
                        self.focus = if self.focus == 5 { 4 } else { self.focus - 1 };
                    }
                    if p & PAD_RIGHT != 0 && view.is_some() && self.focus < 4 {
                        self.focus += 1;
                    }
                    if p & PAD_DOWN != 0 {
                        self.focus = 5;
                    }
                    if p & PAD_UP != 0 && view.is_some() {
                        self.focus = self.focus.min(4);
                    }
                    if p & PAD_A != 0 {
                        Self::press(view, self.focus())
                    } else if p & PAD_Y != 0 {
                        Some(Choice::Continue)
                    } else {
                        None
                    }
                }
                MenuInput::MouseMove { x, y } => {
                    if self.pointer != Some((x, y))
                        && let Some(k) = Self::at(size, x, y)
                        && (view.is_some() || k == 5)
                    {
                        self.focus = k;
                    }
                    self.pointer = Some((x, y));
                    None
                }
                MenuInput::MouseButton { button: 0, down: true } => {
                    self.pointer.and_then(|(x, y)| Self::at(size, x, y)).and_then(|k| {
                        if view.is_none() && k != 5 {
                            return None;
                        }
                        self.focus = k;
                        Self::press(view, self.focus())
                    })
                }
                _ => None,
            };
            out.extend(ask);
        }
        out
    }

    /// Draws the shop: the blurred World, the title and the gold, the five slots, Continue. `gold`: the run's.
    #[allow(clippy::too_many_arguments, reason = "the canvas, the view and the drawing parts")]
    pub fn draw(
        &self,
        size: [u32; 2],
        layer: i32,
        view: Option<&ShopView>,
        gold: u32,
        style: &BarStyle,
        fonts: &mut Fonts,
        list: &mut ElementList,
    ) {
        let u = unit(size);
        backdrop(size, layer, list);
        let mid = f64::from(size[0]) / 2.0;
        let (oy, l) = (origin(size).1, layer + 1);
        text(list, fonts, l, style, [mid, oy + 62.0 * u], 0.5, 44.0 * u, words::GAUNTLET_SHOP, WHITE);
        text(list, fonts, l, style, [mid, oy + 108.0 * u], 0.5, 22.0 * u, &words::gauntlet_gold(gold), GOLD);
        let (slots, button) = shop_layout(size);
        if let Some(v) = view {
            for (i, (s, r)) in v.slots.iter().zip(slots).enumerate() {
                draw_slot(r, u, l, s, self.focus == i, style, fonts, list);
            }
        }
        rect(list, l, button, PLATE);
        let focus = self.focus >= 5;
        frame(
            list,
            l + 1,
            button,
            (if focus { 3.0 } else { 1.5 }) * u,
            if focus { FOCUS } else { [1.0, 1.0, 1.0, 0.25] },
        );
        let c = [button[0] + button[2] / 2.0, button[1] + button[3] / 2.0];
        text(list, fonts, l + 1, style, c, 0.5, 20.0 * u, words::GAUNTLET_CONTINUE, WHITE);
        text(list, fonts, l, style, [mid, oy + 650.0 * u], 0.5, 16.0 * u, words::GAUNTLET_SHOP_HINT, FADED);
    }
}

/// A slot's name, effect line, frame colour and icon card (None: a stock with no card of its own).
fn slot_parts(s: &ShopSlotView) -> (String, String, Rarity, Option<CardId>) {
    match s.stock {
        Stock::Card(id) => {
            let key = catalogue::key(id);
            let level = s.card.map_or(1, |c| c.level);
            let effect = words::gauntlet_level_effect(words::gauntlet_card_effect(key), level);
            let rarity = s.card.map_or(Rarity::Common, |c| c.rarity);
            (words::gauntlet_card_name(key).to_owned(), effect, rarity, Some(id))
        }
        Stock::Relic(id) => {
            let key = relics::key(id);
            let rarity = catalogue::card_of(CardId(id.0)).map_or(Rarity::Rare, |c| c.rarity);
            (
                words::gauntlet_card_name(key).to_owned(),
                words::gauntlet_card_effect(key).to_owned(),
                rarity,
                Some(CardId(id.0)),
            )
        }
        other => {
            let key = other.key();
            (
                words::gauntlet_stock_name(key).to_owned(),
                words::gauntlet_stock_effect(key).to_owned(),
                Rarity::Common,
                None,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_slot(
    r: [f64; 4],
    u: f64,
    layer: i32,
    s: &ShopSlotView,
    focus: bool,
    style: &BarStyle,
    fonts: &mut Fonts,
    list: &mut ElementList,
) {
    let (name, effect, rarity, card) = slot_parts(s);
    let color = rarity_color(rarity);
    let off = s.bought || !s.affordable;
    rect(list, layer, r, if off { PLATE_OFF } else { PLATE });
    rect(list, layer, [r[0], r[1], r[2], 6.0 * u], color);
    frame(list, layer + 1, r, (if focus { 4.0 } else { 2.0 }) * u, if focus { FOCUS } else { color });
    let cx = r[0] + r[2] / 2.0;
    let icon = 56.0 * u;
    let box_ = [cx - icon / 2.0, r[1] + 24.0 * u, icon, icon];
    match card {
        Some(id) => card_icon(list, fonts, layer + 1, style, box_, id, 0, color, u),
        None => crate::hud::gauntlet::plain_icon(
            list,
            fonts,
            layer + 1,
            style,
            box_,
            &crate::hud::gauntlet::initials(&name),
            color,
            u,
        ),
    }
    let tint = if off { FADED } else { WHITE };
    let info = font(style, 22.0 * u);
    let mut y = r[1] + 108.0 * u;
    for line in wrap(fonts, &info, &name, r[2] - 24.0 * u).iter().take(2) {
        text(list, fonts, layer + 1, style, [cx, y], 0.5, 22.0 * u, line, tint);
        y += 26.0 * u;
    }
    let info = font(style, 16.0 * u);
    let mut y = r[1] + 170.0 * u;
    let grey = if off { FADED } else { GREY };
    for line in wrap(fonts, &info, &effect, r[2] - 28.0 * u).iter().take(5) {
        text(list, fonts, layer + 1, style, [cx, y], 0.5, 16.0 * u, line, grey);
        y += 21.0 * u;
    }
    let (label, c) = if s.bought {
        (words::GAUNTLET_SOLD.to_owned(), FADED)
    } else if s.affordable {
        (words::gauntlet_price(s.price), GOLD)
    } else {
        (words::gauntlet_price(s.price), [0.9, 0.35, 0.35, 0.8])
    };
    text(list, fonts, layer + 1, style, [cx, r[1] + r[3] - 28.0 * u], 0.5, 22.0 * u, &label, c);
}

// ---------- the pause menu's build ----------

/// The build as a list at the left of the paused screen: an icon, the card's name and its level, a row each.
pub fn draw_build_list(
    size: [u32; 2],
    layer: i32,
    build: &[(CardId, u8)],
    style: &BarStyle,
    fonts: &mut Fonts,
    list: &mut ElementList,
) {
    let u = unit(size);
    let (ox, oy) = origin(size);
    let (x, y) = (ox + 36.0 * u, oy + 96.0 * u);
    let rows = build.len().min(14);
    let panel = [x - 14.0 * u, y - 16.0 * u, 300.0 * u, (44.0 + rows as f64 * 40.0) * u];
    rect(list, layer, panel, PLATE);
    frame(list, layer + 1, panel, 1.5 * u, [1.0, 1.0, 1.0, 0.25]);
    let label = if build.is_empty() { words::GAUNTLET_NO_BUILD } else { words::GAUNTLET_YOUR_BUILD };
    text(list, fonts, layer + 1, style, [x, y + 6.0 * u], 0.0, 20.0 * u, label, WHITE);
    for (i, &(id, level)) in build.iter().take(14).enumerate() {
        let Some(row) = catalogue::card_of(id) else { continue };
        let ry = y + (30.0 + i as f64 * 40.0) * u;
        card_icon(list, fonts, layer + 1, style, [x, ry, 34.0 * u, 34.0 * u], id, 0, rarity_color(row.rarity), u);
        text(
            list,
            fonts,
            layer + 1,
            style,
            [x + 44.0 * u, ry + 17.0 * u],
            0.0,
            18.0 * u,
            words::gauntlet_card_name(row.key),
            WHITE,
        );
        if row.max_level > 1 {
            text(
                list,
                fonts,
                layer + 1,
                style,
                [x + 280.0 * u, ry + 17.0 * u],
                1.0,
                16.0 * u,
                &words::gauntlet_pip(level),
                GREY,
            );
        }
    }
}
