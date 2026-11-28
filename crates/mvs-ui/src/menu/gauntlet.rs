//! (the port's own) The Gauntlet's draft overlay and end screen, drawn over the held World: a blurred, dimmed
//! screen, three cards in their rarity's colour (name, level, effect), the Reroll / Banish / Skip buttons with their
//! counts, and the keys' hint. The input is the window's menu input read directly (mouse, keys, a pad's buttons),
//! turned into the run's [`Choice`]s; the match loop sends them through `gauntlet::choose`.
//!
//! Keys: Left / Right choose a card (Up / Down move between the cards and the buttons), Enter or Space takes the
//! card or presses the button chosen, R rerolls, B banishes (it asks for the card to banish next; B again
//! cancels; Escape is the pause menu's), S skips. A pad: the d-pad chooses, A takes, X rerolls, LB banishes, Y skips, B cancels a banish. The
//! words are `custom_text`'s; the plain look is a first one, the full draft cards (icons, tags, the evolution hint)
//! come later.

use mvs_sim::modes::gauntlet::catalogue::{self, Rarity};
use mvs_sim::modes::gauntlet::{CardView, Choice, DraftView};

use super::custom_text as words;
use super::input::MenuInput;
use crate::bundle::Rgba;
use crate::element::{BlurEl, DrawEffects, Element, ElementList, PaintGeometry};
use crate::hud::gauntlet::{frame, rect, text, unit};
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
const CARD: [f64; 2] = [300.0, 380.0];
const GAP: f64 = 30.0;
const CARDS_Y: f64 = 150.0;
const BUTTON: [f64; 2] = [200.0, 48.0];
const BUTTONS_Y: f64 = 560.0;
const BUTTON_GAP: f64 = 24.0;

const DIM: Rgba = [0.02, 0.03, 0.08, 0.62];
const PLATE: Rgba = [0.05, 0.06, 0.14, 0.92];
const PLATE_OFF: Rgba = [0.05, 0.06, 0.14, 0.5];
const WHITE: Rgba = [0.95, 0.95, 0.95, 1.0];
const GREY: Rgba = [0.7, 0.72, 0.8, 1.0];
const FADED: Rgba = [0.7, 0.72, 0.8, 0.45];
const FOCUS: Rgba = [1.0, 1.0, 1.0, 1.0];

/// A card's frame colour by rarity: white, blue, purple, gold; red for a cursed card, gold for an evolution.
pub fn rarity_color(r: Rarity) -> Rgba {
    match r {
        Rarity::Common => [0.92, 0.92, 0.92, 1.0],
        Rarity::Rare => [0.3, 0.55, 1.0, 1.0],
        Rarity::Epic => [0.66, 0.36, 0.95, 1.0],
        Rarity::Legendary | Rarity::Evolution => [1.0, 0.8, 0.25, 1.0],
        Rarity::Cursed => [0.92, 0.16, 0.16, 1.0],
    }
}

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
    let (w, h) = (f64::from(size[0]), f64::from(size[1]));
    // (the 1280 x 720 layout centred on the canvas)
    let (ox, oy) = ((w - 1280.0 * u) / 2.0, (h - 720.0 * u) / 2.0);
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
    layout(size)
        .iter()
        .zip(ORDER)
        .find(|(r, _)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3])
        .map(|(_, t)| t)
}

/// The open draft's input state: what is chosen, whether a banish is being asked for, the pointer and the pad's
/// buttons held.
#[derive(Clone, Debug, Default)]
pub struct Draft {
    focus: usize,
    banishing: bool,
    pointer: Option<(f64, f64)>,
    /// Each pad's buttons at its last read (None: not read yet, so a button already held is no press).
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
                MenuInput::Pad { pad, state, .. } => {
                    if self.pads.len() <= pad {
                        self.pads.resize(pad + 1, None);
                    }
                    let held = self.pads[pad].replace(state.buttons);
                    let pressed = held.map_or(0, |h| state.buttons & !h);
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
        let (oy, l) = ((f64::from(size[1]) - 720.0 * u) / 2.0, layer + 1);
        let title = if self.banishing { words::GAUNTLET_BANISH_ASK } else { words::GAUNTLET_TITLE };
        let tint = if self.banishing { rarity_color(Rarity::Cursed) } else { WHITE };
        text(list, fonts, l, style, [mid, oy + 78.0 * u], 0.5, 38.0 * u, title, tint);
        text(list, fonts, l, style, [mid, oy + 118.0 * u], 0.5, 18.0 * u, &words::gauntlet_picks(picks), GREY);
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
        let hint = words::GAUNTLET_HINT;
        text(list, fonts, l, style, [mid, oy + 650.0 * u], 0.5, 16.0 * u, hint, FADED);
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
    let tag = if c.cursed {
        words::GAUNTLET_CURSED
    } else if c.evolution {
        words::GAUNTLET_EVOLUTION
    } else {
        ""
    };
    text(list, fonts, layer + 1, style, [cx, r[1] + 34.0 * u], 0.5, 15.0 * u, tag, color);
    let name = words::gauntlet_card_name(key);
    let info =
        FontInfo { typeface: style.typeface.clone(), size: 28.0 * u, outline: style.outline, ..FontInfo::default() };
    let name_lines = wrap(fonts, &info, name, r[2] - 40.0 * u);
    let mut y = r[1] + 80.0 * u;
    for line in &name_lines {
        text(list, fonts, layer + 1, style, [cx, y], 0.5, 28.0 * u, line, WHITE);
        y += 34.0 * u;
    }
    let max = catalogue::card_of(c.id).map_or(1, |row| row.max_level);
    text(list, fonts, layer + 1, style, [cx, y + 6.0 * u], 0.5, 17.0 * u, &words::gauntlet_level(c.level, max), color);
    let info = FontInfo { size: 19.0 * u, ..info };
    let mut y = r[1] + 190.0 * u;
    for line in wrap(fonts, &info, words::gauntlet_card_effect(key), r[2] - 44.0 * u) {
        text(list, fonts, layer + 1, style, [cx, y], 0.5, 19.0 * u, &line, GREY);
        y += 26.0 * u;
    }
}

// ---------- the end screen ----------

/// What the end screen shows of a finished run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndView {
    pub won: bool,
    /// The wave the run reached.
    pub wave: u32,
    pub score: u32,
}

/// What the end screen's buttons ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndAsk {
    Back,
    Again,
}

/// The end screen's buttons (x, y, w, h): Back, Play Again.
pub fn end_layout(size: [u32; 2]) -> [[f64; 4]; 2] {
    let u = unit(size);
    let (w, h) = (f64::from(size[0]), f64::from(size[1]));
    let (ox, oy) = ((w - 1280.0 * u) / 2.0, (h - 720.0 * u) / 2.0);
    let total = 2.0 * BUTTON[0] + BUTTON_GAP;
    [0, 1].map(|i| {
        let x = (1280.0 - total) / 2.0 + f64::from(i) * (BUTTON[0] + BUTTON_GAP);
        [ox + x * u, oy + 430.0 * u, BUTTON[0] * u, BUTTON[1] * u]
    })
}

/// The end screen's input state.
#[derive(Clone, Debug, Default)]
pub struct End {
    /// 0 Back, 1 Play Again.
    focus: usize,
    pointer: Option<(f64, f64)>,
    pads: Vec<Option<u32>>,
}

impl End {
    pub fn focus(&self) -> EndAsk {
        if self.focus == 0 { EndAsk::Back } else { EndAsk::Again }
    }

    /// One frame's input: what it asks for.
    pub fn frame(&mut self, input: &[MenuInput], size: [u32; 2]) -> Option<EndAsk> {
        let at = |x: f64, y: f64| {
            end_layout(size).iter().position(|r| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3])
        };
        let mut ask = None;
        for i in input {
            match *i {
                MenuInput::Key { key, down: true, repeat: false, .. } => match key {
                    "Left" | "Right" | "Up" | "Down" => self.focus = 1 - self.focus,
                    "Enter" | "SpaceBar" => ask = ask.or(Some(self.focus())),
                    _ => {}
                },
                MenuInput::Pad { pad, state, .. } => {
                    if self.pads.len() <= pad {
                        self.pads.resize(pad + 1, None);
                    }
                    let held = self.pads[pad].replace(state.buttons);
                    let pressed = held.map_or(0, |h| state.buttons & !h);
                    if pressed & (PAD_LEFT | PAD_RIGHT) != 0 {
                        self.focus = 1 - self.focus;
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

    /// Draws the end screen: the blurred World, the result's words, the two buttons.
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
        let mid = f64::from(size[0]) / 2.0;
        let (oy, l) = ((f64::from(size[1]) - 720.0 * u) / 2.0, layer + 1);
        let (head, tint) = if v.won {
            (words::GAUNTLET_VICTORY.to_owned(), rarity_color(Rarity::Legendary))
        } else {
            (words::gauntlet_fell(v.wave), rarity_color(Rarity::Cursed))
        };
        text(list, fonts, l, style, [mid, oy + 270.0 * u], 0.5, 56.0 * u, &head, tint);
        // (the score is shown once the run keeps one)
        if v.score > 0 {
            text(list, fonts, l, style, [mid, oy + 350.0 * u], 0.5, 30.0 * u, &words::gauntlet_score(v.score), WHITE);
        }
        for (k, (label, r)) in [words::GAUNTLET_BACK, words::GAUNTLET_AGAIN].iter().zip(end_layout(size)).enumerate() {
            rect(list, l, r, PLATE);
            let edge = if self.focus == k { FOCUS } else { [1.0, 1.0, 1.0, 0.25] };
            frame(list, l + 1, r, (if self.focus == k { 3.0 } else { 1.5 }) * u, edge);
            text(list, fonts, l + 1, style, [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0], 0.5, 20.0 * u, label, WHITE);
        }
    }
}

// ---------- the shop's stand-in ----------

/// The shop's one button (x, y, w, h): Continue.
pub fn shop_button(size: [u32; 2]) -> [f64; 4] {
    let u = unit(size);
    let (w, h) = (f64::from(size[0]), f64::from(size[1]));
    let (ox, oy) = ((w - 1280.0 * u) / 2.0, (h - 720.0 * u) / 2.0);
    [ox + (1280.0 - BUTTON[0]) / 2.0 * u, oy + 430.0 * u, BUTTON[0] * u, BUTTON[1] * u]
}

/// The shop's input state. The shop itself (its five slots, the prices) is a later slice: until it lands the run's
/// shop phase shows a title and a Continue button, so a held World is never left with nothing to press.
#[derive(Clone, Debug, Default)]
pub struct Shop {
    pointer: Option<(f64, f64)>,
    pads: Vec<Option<u32>>,
}

impl Shop {
    /// One frame's input: whether Continue was pressed.
    pub fn frame(&mut self, input: &[MenuInput], size: [u32; 2]) -> bool {
        let b = shop_button(size);
        let mut go = false;
        for i in input {
            match *i {
                MenuInput::Key { key: "Enter" | "SpaceBar", down: true, repeat: false, .. } => go = true,
                MenuInput::Pad { pad, state, .. } => {
                    if self.pads.len() <= pad {
                        self.pads.resize(pad + 1, None);
                    }
                    let held = self.pads[pad].replace(state.buttons);
                    go |= held.is_some_and(|h| state.buttons & !h & PAD_A != 0);
                }
                MenuInput::MouseMove { x, y } => self.pointer = Some((x, y)),
                MenuInput::MouseButton { button: 0, down: true } => {
                    go |=
                        self.pointer.is_some_and(|(x, y)| x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]);
                }
                _ => {}
            }
        }
        go
    }

    pub fn draw(&self, size: [u32; 2], layer: i32, style: &BarStyle, fonts: &mut Fonts, list: &mut ElementList) {
        let u = unit(size);
        backdrop(size, layer, list);
        let mid = f64::from(size[0]) / 2.0;
        let (oy, l) = ((f64::from(size[1]) - 720.0 * u) / 2.0, layer + 1);
        text(list, fonts, l, style, [mid, oy + 270.0 * u], 0.5, 56.0 * u, words::GAUNTLET_SHOP, WHITE);
        text(list, fonts, l, style, [mid, oy + 350.0 * u], 0.5, 22.0 * u, words::GAUNTLET_SHOP_SOON, GREY);
        let r = shop_button(size);
        rect(list, l, r, PLATE);
        frame(list, l + 1, r, 3.0 * u, FOCUS);
        text(
            list,
            fonts,
            l + 1,
            style,
            [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0],
            0.5,
            20.0 * u,
            words::GAUNTLET_CONTINUE,
            WHITE,
        );
    }
}
