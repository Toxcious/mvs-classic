//! (the port's own) The Chaos Wheel sits against the match clock. The spokes move one notch per name on the
//! reel. Once it stops, each drawn name gets a hint, including both picks in Two at Once.
//!
//! The match ticks give all the motion. Only sounds keep a history, so a rollback can't repeat a cue.

mod badge;
mod combat;

use crate::bundle::{Bundle, Rgba};
use crate::element::ElementList;
use crate::slate::{Geometry, HAlign, Tree, VAlign, Vis, Widget, WidgetId, layout, paint};
use crate::text::Fonts;

use super::WheelHud;
use super::custom_text::{WHEEL_FIRST, WHEEL_LIVE, WHEEL_NEXT, WHEEL_ONCE, WHEEL_RULE, wheel_hint, wheel_wait};

/// The frame in scoreboard units. An overlay wider than either card lets long lines measure in full before fitting.
const WIDTH: f64 = 860.0;
// The text box includes the font's ascenders, descenders and outline, even for an all-caps name.
const HEIGHT: f64 = 72.0;
const COLUMN: f64 = 264.0;
const TEXT_X: f64 = 15.0;
const BAR_Y: f64 = 32.5;
const BAR_H: f64 = 3.0;
const HUB_Y: f64 = -12.0;
const NAME_SIZE: f64 = 24.0;
const HINT_SIZE: f64 = 13.5;
const WHITE: Rgba = [1.0; 4];
const GOLD: Rgba = [1.0, 0.64, 0.055, 1.0];

/// One-shot effects from the build. Only matches with a wheel bring them into the HUD's sound scope.
pub const ROLL_SOUND: &str = "ui_rewards_basic_flash";
pub const CLICK_SOUND: &str = "ui_match_select_unclick";
const MILD_SOUND: &str = "ui_prematch_perk_block_select_defense";
const WILD_SOUND: &str = "ui_prematch_perk_block_select_utility";
const CHAOS_SOUND: &str = "ui_prematch_perk_block_select_offense";
pub const BELL_SOUND: &str = "ui_readysign_confirm";
pub const CHANGE_SOUND: &str = "ui_menu_stylized_select";
pub const SCOPE_SOUNDS: [&str; 7] =
    [ROLL_SOUND, CLICK_SOUND, MILD_SOUND, WILD_SOUND, CHAOS_SOUND, BELL_SOUND, CHANGE_SOUND];

/// The selected wedge has its own sound, even when the pool has a single entry and there is no spin.
pub fn land_sound(i: usize) -> &'static str {
    match mvs_mutators::ALL.get(i).map(|m| m.tier) {
        Some(mvs_mutators::Tier::Mild) => MILD_SOUND,
        Some(mvs_mutators::Tier::Chaos) => CHAOS_SOUND,
        _ => WILD_SOUND,
    }
}

/// Minimum interval between clicks of the ratchet. The name stands still for the second half of the warning.
const CLICK_GAP: u32 = 4;
const SPIN_SHARE: u32 = 2;
const ROW: f64 = 25.0;
const NAME_Y: f64 = -12.0;
const LAND_PUNCH: f64 = 0.20;
const CHANGE_PUNCH: f64 = 0.14;
const PUNCH_TICKS: f64 = 15.0;
const BEAT: f64 = 0.04;
const BEAT_TICKS: f64 = 30.0;
const GOLD_OUT_TICKS: f64 = 26.0;
const FLASH_TICKS: f64 = 8.0;
const BURST_TICKS: f64 = 26.0;
const SECOND: u32 = 60;
const PULSE_TICKS: f64 = 14.0;

/// The tiers' colours (`mvs_mutators::Tier`).
const MILD: Rgba = [0.12, 0.84, 1.0, 1.0];
const WILD: Rgba = [0.78, 0.46, 1.0, 1.0];
const CHAOS: Rgba = [1.0, 0.44, 0.085, 1.0];

/// What the card reads in a frame: the label, the name, the reel's neighbours, the bar's fill, the count and the
/// motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardLine {
    pub label: Label,
    pub name: Shown,
    /// The reel while it spins, None once it has landed and outside the warning.
    pub reel: Option<ReelLine>,
    /// The window left, 1 at its start, 0 at the change.
    pub fill: f64,
    /// The whole seconds to the change through the warning.
    pub count: Option<u32>,
    pub motion: Motion,
    /// The second name on the reel or card in Two at Once.
    pub also: Option<usize>,
}

/// The spinning reel's names around the one in the middle (`CardLine::name`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReelLine {
    /// The name coming down from above and the winning name, by `mvs_mutators::ALL` index.
    pub above: usize,
    pub winner: usize,
    pub also_above: Option<usize>,
    /// Notches to go until the wheel stops.
    pub remaining: f64,
    /// How far the middle name has moved down from its place, in rows (0..1): the one above as far from its own.
    pub frac: f64,
}

/// The card's motion in a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    /// The name's scale over 1.
    pub punch: f64,
    /// The share of the tier colour (past the reel's own share) in the name's colour.
    pub gold: f64,
    /// The share of white over it (the landing's flash).
    pub flash: f64,
    /// The bar in the tier colour (the warning).
    pub gold_bar: bool,
    /// The second's pulse on the bar and the count: 1 at a whole second, settling to 0.
    pub pulse: f64,
    /// The landing's burst: the ticks since the landing while it lasts.
    pub burst: Option<f64>,
}

/// The card's label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label {
    /// The plain first window.
    First,
    /// A mutator is on.
    Rule,
    /// The next one is drawn.
    Next,
}

/// The card's name line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// The rule's own name (the plain first window).
    Rule,
    /// A mutator, by its index in `mvs_mutators::ALL`.
    Mutator(usize),
}

/// A share falling from 1 at 0 ticks to 0 at `ticks`, cubic (fast, then settling).
fn fade(t: f64, ticks: f64) -> f64 {
    let x = (1.0 - t / ticks).clamp(0.0, 1.0);
    x * x * x
}

/// The card of a status, None when it shows nothing (before the match starts and once it is over). `pool`: the
/// wheel's pool by `mvs_mutators::ALL` index, the names the spin runs through.
pub fn card_line(h: &WheelHud, pool: &[usize]) -> Option<CardLine> {
    let left = h.ticks_left?;
    let fill = if h.window_ticks == 0 { 0.0 } else { (f64::from(left) / f64::from(h.window_ticks)).clamp(0.0, 1.0) };
    if let Some(next) = h.next {
        let r = reel(next, left, h.warn_ticks, pool);
        let second = h.also_next.map(|n| reel(n, left, h.warn_ticks, pool));
        let count = Some(left.div_ceil(SECOND)).filter(|&c| c > 0);
        let pulse = fade(f64::from((SECOND - left % SECOND) % SECOND), PULSE_TICKS);
        let (motion, reel) = match r.landed {
            Some(t) => {
                let t = f64::from(t);
                let beat = BEAT * (0.5 - 0.5 * (std::f64::consts::TAU * t / BEAT_TICKS).cos());
                let motion = Motion {
                    punch: LAND_PUNCH * fade(t, PUNCH_TICKS) + beat,
                    gold: 1.0,
                    flash: fade(t, FLASH_TICKS),
                    gold_bar: true,
                    pulse,
                    burst: (t < BURST_TICKS).then_some(t),
                };
                (motion, None)
            }
            None => {
                let motion = Motion { gold_bar: true, pulse, ..Motion::default() };
                (
                    motion,
                    Some(ReelLine {
                        above: r.above,
                        remaining: r.remaining,
                        winner: next,
                        also_above: second.map(|s| s.above),
                        frac: r.frac,
                    }),
                )
            }
        };
        let also = second.map(|s| s.name);
        return Some(CardLine { label: Label::Next, name: Shown::Mutator(r.name), reel, fill, count, motion, also });
    }
    let (label, name, motion) = match h.current {
        Some(c) => {
            let on = f64::from(h.window_ticks.saturating_sub(left));
            let motion = Motion {
                punch: CHANGE_PUNCH * fade(on, PUNCH_TICKS),
                gold: fade(on, GOLD_OUT_TICKS),
                ..Motion::default()
            };
            (Label::Rule, Shown::Mutator(c), motion)
        }
        None => (Label::First, Shown::Rule, Motion::default()),
    };
    let also = h.also.filter(|_| h.current.is_some());
    Some(CardLine { label, name, reel: None, fill, count: None, motion, also })
}

/// The reel at a tick of the warning: the name in the middle and the name above, the step it is at (names passed
/// since the spin started) and how far it has moved on to the next, and once landed the ticks since the landing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reel {
    pub name: usize,
    pub above: usize,
    pub remaining: f64,
    pub step: u32,
    pub frac: f64,
    pub landed: Option<u32>,
}

/// The name the spin shows `left` ticks before the change (the reel's).
#[cfg(test)]
fn spin(next: usize, left: u32, warn: u32, pool: &[usize]) -> usize {
    reel(next, left, warn, pool).name
}

/// The reel `left` ticks before the change, the next mutator drawn `warn` ticks ahead of it: the pool's names, fast
/// and slowing (a cubic ease out over a count of steps), landed on `next` at `warn / SPIN_SHARE` ticks in. A
/// name outside the pool, a pool of one, or a warning too short for a step shows landed at once.
pub fn reel(next: usize, left: u32, warn: u32, pool: &[usize]) -> Reel {
    let gone = warn.saturating_sub(left);
    let landed = |t: u32, step: u32| Reel { name: next, above: next, remaining: 0.0, step, frac: 0.0, landed: Some(t) };
    let Some(at) = pool.iter().position(|&m| m == next) else { return landed(gone, 0) };
    let n = pool.len();
    let land = (warn / SPIN_SHARE).max(1);
    // (two turns of the pool, fewer in a short warning: at most one name every four ticks at the start)
    let steps = (2 * n).min(usize::try_from(land / 6).unwrap_or(usize::MAX));
    let steps = u32::try_from(steps).unwrap_or(u32::MAX);
    if n < 2 || steps == 0 {
        return landed(gone, 0);
    }
    if gone >= land {
        return landed(gone - land, steps);
    }
    let p = f64::from(gone) / f64::from(land);
    let x = p * (1.5 - 0.5 * p * p) * f64::from(steps);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a floored count in 0..steps")]
    let step = (x.floor().clamp(0.0, f64::from(steps))) as u32;
    // (step k shows the name `steps - k` before the drawn one: the last step shows it)
    let name_at = |k: i64| {
        let back = (i64::from(steps) - k).rem_euclid(i64::try_from(n).expect("a short pool"));
        pool[(at + n - usize::try_from(back).expect("a remainder")) % n]
    };
    let k = i64::from(step);
    Reel {
        name: name_at(k),
        above: name_at(k + 1),
        remaining: f64::from(steps) - x,
        step,
        frac: x - x.floor(),
        landed: None,
    }
}

/// Geometry shared by the wheel and the text. The time bar drains from its right end.
#[derive(Clone, Copy)]
struct Plate {
    icon: f64,
    bar: f64,
    half: f64,
}

impl Plate {
    fn new(double: bool) -> Self {
        if double {
            Self { icon: -290.0, bar: 528.0, half: 320.0 }
        } else {
            Self { icon: -128.0, bar: 230.0, half: 160.0 }
        }
    }
}

/// A name with its own explanation. Both lines are centred in the same column.
#[derive(Clone, Copy, Debug)]
struct Pick {
    above: WidgetId,
    name: WidgetId,
    hint: WidgetId,
}

/// The card.
#[derive(Debug)]
pub struct WheelCard {
    pub t: Tree,
    badge: WidgetId,
    /// A stationary plate is reused until its place or either pick changes. The timer paints separately.
    still: Option<badge::Still>,
    label: WidgetId,
    count: WidgetId,
    first: Pick,
    also: Pick,
    fill: WidgetId,
    /// The pool and upper-case names by `mvs_mutators::ALL` index.
    pool: Vec<usize>,
    names: Vec<String>,
    seen: Option<Track>,
    pub(super) seventh: Option<(u8, i32)>,
}

/// What the card keeps of the last observe: its mutator on, its next, whether the next had landed, the furthest
/// step of its reel seen and the ticks left at its last click.
#[derive(Clone, Copy, Debug)]
struct Track {
    current: Option<usize>,
    next: Option<usize>,
    landed: bool,
    step: u32,
    click_left: u32,
}

/// What an observe saw change since the last one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// The next mutator was drawn: the spin started.
    pub rolled: bool,
    /// The reel moved on to a name it had not shown yet.
    pub click: bool,
    /// The spin landed on the next mutator.
    pub landed: Option<usize>,
    /// The mutator that came on.
    pub changed: Option<usize>,
}

/// The colour of the tier of `mvs_mutators::ALL`'s entry `i`.
fn tier_color(i: usize) -> Rgba {
    match mvs_mutators::ALL.get(i).map(|m| m.tier) {
        Some(mvs_mutators::Tier::Mild) => MILD,
        Some(mvs_mutators::Tier::Chaos) => CHAOS,
        _ => WILD,
    }
}

/// `c` blended toward `to` by `share`.
fn blend(c: Rgba, to: Rgba, share: f64) -> Rgba {
    std::array::from_fn(|i| c[i] + (to[i] - c[i]) * share)
}

impl WheelCard {
    /// A card in the scoreboard's fonts. Both the pool and the names use `mvs_mutators::ALL` indices.
    pub fn new(b: &Bundle, pool: Vec<usize>, label_like: &Widget, name_like: &Widget, names: &[&str]) -> WheelCard {
        let mut t = Tree::empty(b);
        let root = t.create_plain(b, "Overlay", "WheelCard");
        let badge = t.create_plain(b, "Image", "WheelBadge");
        t.add(root, badge);
        let fill = t.create_plain(b, "Image", "WheelBarFill");
        let x = t.widget_mut(fill);
        x.tex = None;
        x.brush_w = COLUMN;
        x.brush_h = BAR_H;
        x.brush_tint = WHITE;
        x.h_align = HAlign::Center;
        x.v_align = VAlign::Center;
        x.transform.pivot = [0.0, 0.5];
        t.add(root, fill);
        let mut text = |name: &str, like: &Widget, size: f64, outline: f64| {
            let w = t.create_plain(b, "TextBlock", name);
            let x = t.widget_mut(w);
            x.typeface.clone_from(&like.typeface);
            x.font_size = size;
            x.snap_glyphs = true;
            x.outline = outline;
            x.outline_color = badge::INK;
            x.shadow_offset = [0.0, 1.0];
            x.shadow_color = [0.0, 0.0, 0.0, 0.50];
            x.outline_shadows = true;
            x.color = WHITE;
            x.h_align = HAlign::Center;
            x.v_align = VAlign::Center;
            t.add(root, w);
            w
        };
        let label = text("WheelLabel", label_like, 11.5, 2.0);
        let count = text("WheelCount", name_like, 17.0, 1.0);
        let first = Pick {
            above: text("WheelAbove", label_like, NAME_SIZE, 2.8),
            name: text("WheelName", label_like, NAME_SIZE, 2.8),
            hint: text("WheelHint", label_like, HINT_SIZE, 1.65),
        };
        let also = Pick {
            above: text("WheelAlsoAbove", label_like, NAME_SIZE, 2.8),
            name: text("WheelAlso", label_like, NAME_SIZE, 2.8),
            hint: text("WheelAlsoHint", label_like, HINT_SIZE, 1.65),
        };
        t.widget_mut(root).vis = Vis::Collapsed;
        let names = names.iter().map(|s| s.to_uppercase()).collect();
        WheelCard { t, badge, label, count, first, also, fill, pool, names, still: None, seen: None, seventh: None }
    }

    /// After each observe: what changed since the last one. A status that shows no card (before the start, the
    /// match over) changes nothing and is not kept: online the status is the predicted match's, and a match end a
    /// rollback takes back must not play the change again. A next that landed stays landed until it is gone, and
    /// the reel clicks only past the furthest name it showed, so a rollback into the spin neither lands it nor
    /// clicks it twice.
    pub fn observe(&mut self, h: Option<&WheelHud>) -> Seen {
        let Some((h, left)) = h.and_then(|h| Some((h, h.ticks_left?))) else { return Seen::default() };
        let (current, next) = (h.current, h.next);
        let was = self.seen.unwrap_or(Track { current: None, next: None, landed: false, step: 0, click_left: 0 });
        let same = next == was.next;
        let (was_landed, step, click_left) =
            if same { (was.landed, was.step, was.click_left) } else { (false, 0, u32::MAX) };
        let r = next.map(|n| reel(n, left, h.warn_ticks, &self.pool));
        let landed = r.is_some_and(|r| r.landed.is_some());
        let click = r.is_some_and(|r| {
            r.landed.is_none() && r.step > step && click_left.saturating_sub(left) >= CLICK_GAP && !was_landed
        });
        self.seen = Some(Track {
            current,
            next,
            landed: was_landed || landed,
            step: step.max(r.map_or(0, |r| r.step)),
            click_left: if click { left } else { click_left },
        });
        Seen {
            rolled: next.is_some() && was.next.is_none() && !landed,
            click,
            landed: next.filter(|_| landed && !was_landed),
            changed: current.filter(|_| current != was.current),
        }
    }

    /// Under the clock, or above it with a bottom HUD. Both share the scoreboard's scale and opacity.
    pub fn draw(
        &mut self,
        h: Option<&WheelHud>,
        board: &super::fixed::Scoreboard,
        setup: &super::HudSetup,
        cues: &super::portrait::Cues,
        fonts: &mut Fonts,
        out: &mut ElementList,
    ) -> bool {
        let root = self.t.root();
        let Some((h, line, (r, opacity, dpi))) =
            h.and_then(|h| Some((h, card_line(h, &self.pool)?, board.clock_place()?)))
        else {
            self.t.widget_mut(root).vis = Vis::Collapsed;
            return false;
        };
        let m = line.motion;
        let name_of = |i: usize| self.names.get(i).map_or("", String::as_str);
        let key = |i: usize| mvs_mutators::ALL.get(i).map_or("", |v| v.key);
        let (name, hint, tint) = match line.name {
            Shown::Rule => {
                let left = h.ticks_left.unwrap_or_default().saturating_sub(h.warn_ticks);
                (WHEEL_RULE, wheel_wait(left.div_ceil(SECOND)), GOLD)
            }
            Shown::Mutator(i) => (name_of(i), wheel_hint(key(i)).to_owned(), tier_color(i)),
        };
        let label = match line.label {
            Label::First => WHEEL_FIRST,
            Label::Next => WHEEL_NEXT,
            Label::Rule => match h.current.map(key) {
                Some("Chaos_Shuffle" | "Chaos_FreshStart" | "Chaos_DamageSwap") if line.also.is_none() => WHEEL_ONCE,
                _ => WHEEL_LIVE,
            },
        };
        let above = line.reel.map_or("", |r| name_of(r.above));
        let also = line.also.map_or("", |i| name_of(i));
        let second = line.also.map_or("", |i| wheel_hint(key(i)));
        let count = line.count.map(|c| c.to_string()).unwrap_or_default();
        let mut set = |w, text: &str| {
            let x = self.t.widget_mut(w);
            x.vis = if text.is_empty() { Vis::Collapsed } else { Vis::HitTestInvisible };
            if x.text != text {
                text.clone_into(&mut x.text);
            }
        };
        set(self.label, label);
        set(self.count, &count);
        set(self.first.name, name);
        set(self.first.hint, if line.reel.is_some() { "" } else { &hint });
        set(self.first.above, above);
        set(self.also.above, line.reel.and_then(|r| r.also_above).map_or("", name_of));
        set(self.also.name, also);
        set(self.also.hint, if line.reel.is_some() { "" } else { second });

        // Use the clock's painted scale, including the player's HUD setting. A single pick spans 320 px at 1080p.
        let dpi = dpi * 1.46;
        let double = line.also.is_some();
        let plate = Plate::new(double);
        let cx = r[0] + r[2] / 2.0;
        // A double draw spans both inner names on a crowded scoreboard. Clear that row on either HUD edge.
        let gap: f64 = if double
            && (0..setup.players.len())
                .filter_map(|i| board.slot_rect(i))
                .any(|[x, _, w, _]| x < cx + plate.half * dpi && x + w > cx - plate.half * dpi)
        {
            56.0
        } else {
            0.0
        };
        let bottom = setup.ui.hud_position_bottom;
        let clock_edge = if bottom { r[1] } else { r[1] + r[3] };
        let gap =
            gap.max(cues.clearance(board, [cx - plate.half * dpi, cx + plate.half * dpi], clock_edge, bottom) / dpi);
        let cx = cx / dpi;
        let y = if bottom { r[1] / dpi - gap - HEIGHT } else { (r[1] + r[3]) / dpi + gap };
        let centre = [cx * dpi, (y + HEIGHT / 2.0) * dpi];
        let x = self.t.widget_mut(root);
        x.vis = Vis::HitTestInvisible;
        x.opacity = opacity;

        // The moving reel keeps a gold accent until its winner lands.
        let accent = if line.reel.is_some() { GOLD } else { tint };
        let still =
            (line.label != Label::Next).then_some(badge::Still { centre, dpi, name: line.name, also: line.also });
        if still.is_none() || still != self.still {
            self.t.widget_mut(self.badge).mesh = Some(badge::draw(centre, dpi, plate, line, accent));
            self.still = still;
        }
        let fill = self.t.widget_mut(self.fill);
        fill.brush_w = plate.bar;
        fill.transform.translation = [TEXT_X, BAR_Y];
        fill.transform.scale = [line.fill, 1.0 + 0.6 * m.pulse];
        let bar = if m.gold_bar { blend(accent, WHITE, 0.18) } else { accent };
        fill.color = blend(bar, WHITE, 0.65 * m.pulse);
        // Rasterize settled text at the size it will be shown. Scaling an atlas glyph
        // to fit the column blurs its edges and defeats pixel snapping.
        let room = if double { 246.0 } else { 230.0 };
        let name_size = if double { NAME_SIZE * 0.9 } else { NAME_SIZE };
        for p in [self.first, self.also] {
            self.t.widget_mut(p.name).font_size = name_size;
            self.t.widget_mut(p.above).font_size = name_size;
            self.t.widget_mut(p.hint).font_size = HINT_SIZE;
        }
        crate::slate::measure_tree(&mut self.t, fonts, dpi);
        if line.reel.is_none() {
            for p in [self.first, self.also] {
                for (id, minimum) in [(p.name, 19.0), (p.hint, 12.0)] {
                    let width = self.t.desired_size(id)[0];
                    if width > room {
                        let x = self.t.widget_mut(id);
                        x.font_size = (x.font_size * (room - 4.0) / width).max(minimum);
                        crate::slate::measure_widget(&mut self.t, fonts, id, dpi);
                    }
                }
            }
        }
        let mut place = |w, pos, room: f64, scale: f64, color, alpha| {
            let fit = room / self.t.desired_size(w)[0].max(1.0);
            let x = self.t.widget_mut(w);
            x.transform.translation = pos;
            x.transform.scale = [scale.min(fit), scale];
            x.color = color;
            x.opacity = alpha;
        };
        let pale = |c| blend(c, WHITE, 0.68);
        let label_room = if line.label == Label::First { 60.0 } else { 46.0 };
        place(self.label, [plate.icon, 18.0], label_room, 1.0, pale(accent), 1.0);
        // The clock face leaves room below the baseline. Centre the visible digits on the hub.
        place(self.count, [plate.icon, HUB_Y + 1.5], 25.0, 1.0 + 0.20 * m.pulse, WHITE, 1.0);

        let first = if double { TEXT_X - COLUMN / 2.0 } else { TEXT_X };
        if let Some(reel) = line.reel {
            // The final notch settles into the title position. Both reels make space for the hints together.
            let settle = (1.0 - reel.remaining).clamp(0.0, 1.0);
            let mut spin = |p: Pick, x: f64, c, above| {
                for (id, offset, color) in [(p.name, reel.frac, c), (p.above, reel.frac - 1.0, tier_color(above))] {
                    let d = offset.abs();
                    let y = offset * ROW + NAME_Y * settle;
                    let alpha = (1.0 - (y.abs() - NAME_Y.abs()).max(0.0) / 10.0).clamp(0.0, 1.0);
                    place(id, [x, y], room, 1.0 - 0.28 * d, pale(color), alpha);
                }
            };
            spin(self.first, first, tint, reel.above);
            if let (Some(i), Some(above)) = (line.also, reel.also_above) {
                spin(self.also, first + COLUMN, tier_color(i), above);
            }
        } else {
            let mut pick = |p: Pick, x: f64, c| {
                let color = blend(blend(c, WHITE, 0.72 - 0.10 * m.gold), WHITE, m.flash);
                place(p.name, [x, NAME_Y], room, 1.0 + m.punch, color, 1.0);
                place(p.hint, [x, 15.5], room, 1.0, WHITE, 1.0);
            };
            pick(self.first, first, tint);
            if let Some(i) = line.also {
                pick(self.also, first + COLUMN, tier_color(i));
            }
        }
        layout(&mut self.t, fonts, Geometry { pos: [cx - WIDTH / 2.0, y], size: [WIDTH, HEIGHT] }, dpi);
        paint(&self.t, fonts, out, 1.0);
        if let Some((count, age)) = self.seventh {
            let offset = if setup.ui.hud_position_bottom { -48.0 } else { BAR_Y + 23.5 };
            combat::pips(out, [centre[0], centre[1] + offset * dpi], 1.5 * dpi, opacity, count, age);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POOL: [usize; 13] = [4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

    fn hud(current: Option<usize>, next: Option<usize>, left: Option<u32>) -> WheelHud {
        WheelHud { current, next, ticks_left: left, window_ticks: 1200, warn_ticks: 180, ..WheelHud::default() }
    }

    #[test]
    fn every_pick_has_a_hint() {
        for key in mvs_mutators::keys() {
            let hint = wheel_hint(key);
            assert!(!hint.is_empty(), "{key}");
            assert!(!hint.contains(|c: char| c.is_ascii_digit()), "{key}: {hint}");
        }
    }

    #[test]
    fn the_card_of_each_part_of_the_match() {
        // before the start and once the match is over: nothing
        assert_eq!(card_line(&hud(None, None, None), &POOL), None);
        assert_eq!(card_line(&hud(Some(6), None, None), &POOL), None);
        // the plain first window: the rule's own name, the bar full at the start, no motion, reel or count
        let l = card_line(&hud(None, None, Some(1200)), &POOL).unwrap();
        assert_eq!((l.label, l.name, l.fill, l.motion), (Label::First, Shown::Rule, 1.0, Motion::default()));
        assert_eq!((l.reel, l.count), (None, None));
        // a window: the mutator on, the bar at the share left, still
        let l = card_line(&hud(Some(6), None, Some(300)), &POOL).unwrap();
        assert_eq!((l.label, l.name, l.fill, l.motion), (Label::Rule, Shown::Mutator(6), 0.25, Motion::default()));
        // the warning: NEXT, and the spin's name, the bar gold, the seconds counted
        let l = card_line(&hud(Some(6), Some(9), Some(10)), &POOL).unwrap();
        assert_eq!((l.label, l.name, l.motion.gold_bar, l.count), (Label::Next, Shown::Mutator(9), true, Some(1)));
        let l = card_line(&hud(None, Some(9), Some(0)), &POOL).unwrap();
        assert_eq!((l.fill, l.count), (0.0, None));
    }

    #[test]
    fn the_reel_spins_lands_with_a_punch_and_a_burst_and_comes_on_gold() {
        let at = |left| card_line(&hud(None, Some(9), Some(left)), &POOL).unwrap();
        // the spin: a reel, no gold on the name, the count at 3 pulsing at its start
        let first = at(180);
        assert!(first.reel.is_some() && first.motion.gold == 0.0 && first.motion.punch == 0.0, "{first:?}");
        assert_eq!((first.count, first.motion.pulse), (Some(3), 1.0));
        // a pulse at each whole second, settled between
        assert_eq!(at(150).motion.pulse, 0.0);
        assert_eq!((at(120).count, at(120).motion.pulse), (Some(2), 1.0));
        assert_eq!((at(60).count, at(60).motion.pulse), (Some(1), 1.0));
        // the landing (90 ticks in): no reel, the full punch, gold, the burst; settled to the beat a punch later
        let land = at(90).motion;
        assert!(at(90).reel.is_none());
        assert!((land.punch - LAND_PUNCH).abs() < 1e-9 && land.gold == 1.0 && land.burst == Some(0.0), "{land:?}");
        assert!(land.flash == 1.0 && at(80).motion.flash == 0.0, "the flash goes white to gold");
        assert!(at(60).motion.punch <= BEAT + 1e-9 && at(60).motion.burst.is_none());
        // the change: a smaller punch, the gold leaving, the bar back to the name's colour, no count
        let on = |left| card_line(&hud(Some(9), None, Some(left)), &POOL).unwrap();
        let c = on(1200);
        assert!((c.motion.punch - CHANGE_PUNCH).abs() < 1e-9 && c.motion.gold == 1.0 && !c.motion.gold_bar, "{c:?}");
        assert!(c.count.is_none() && c.reel.is_none());
        assert!(on(1150).motion == Motion::default());
    }

    #[test]
    fn the_spin_runs_fast_then_slows_and_lands_by_half_the_warning() {
        let names: Vec<usize> = (0..=180).rev().map(|left| spin(9, left, 180, &POOL)).collect();
        // landed by 90 ticks in, the last steps' slowing landing it a little ahead of that
        let landed = (0..names.len()).find(|&i| names[i..].iter().all(|&m| m == 9)).unwrap();
        assert!((70..=90).contains(&landed), "{landed}");
        // every name shown is the pool's
        assert!(names.iter().all(|m| POOL.contains(m)));
        // more changes of name in the first quarter than in the second
        let changes = |s: &[usize]| s.windows(2).filter(|p| p[0] != p[1]).count();
        assert!(changes(&names[..45]) > changes(&names[45..90]), "{names:?}");
        assert!(changes(&names[..90]) >= POOL.len());
        // the reel: the one above comes next as the wheel turns, the step never goes back, the share
        // moved on stays in 0..1
        for left in (91..180).rev() {
            let (a, b) = (reel(9, left + 1, 180, &POOL), reel(9, left, 180, &POOL));
            assert!(b.remaining < a.remaining && b.step >= a.step && (0.0..1.0).contains(&b.frac), "{left}");
            if b.step == a.step + 1 {
                assert_eq!(b.name, a.above, "{left}");
            }
        }
        // a short warning lands too, and a name outside the pool or a pool of one shows at once
        assert_eq!(spin(9, 30, 60, &POOL), 9);
        assert_eq!(spin(3, 180, 180, &POOL), 3);
        assert_eq!(spin(9, 180, 180, &[9]), 9);
        assert_eq!(spin(9, 1, 1, &POOL), 9);
        assert_eq!(spin(9, 2, 2, &POOL), 9);
    }

    #[test]
    fn the_roll_the_clicks_the_landing_and_the_change_are_seen_once() {
        let b = Bundle::default();
        let w = Widget::default();
        let mut c = WheelCard::new(&b, POOL.to_vec(), &w, &w, &["a"; 18]);
        let none = Seen::default();
        let rolled = Seen { rolled: true, ..none };
        let click = Seen { click: true, ..none };
        let landed = |i| Seen { landed: Some(i), ..none };
        let changed = |m| Seen { changed: Some(m), ..none };
        assert_eq!(c.observe(Some(&hud(None, None, Some(500)))), none);
        assert_eq!(c.observe(Some(&hud(None, Some(9), Some(180)))), rolled);
        assert_eq!(c.observe(Some(&hud(None, Some(9), Some(179)))), none);
        // the clicks: one a name, no closer than CLICK_GAP ticks
        let clicks: Vec<u32> =
            (91..179).rev().filter(|&l| c.observe(Some(&hud(None, Some(9), Some(l)))).click).collect();
        assert_eq!(clicks.len() + 1, usize::try_from(reel(9, 90, 180, &POOL).step).unwrap(), "{clicks:?}");
        assert!(clicks.windows(2).all(|p| p[0] - p[1] >= CLICK_GAP), "{clicks:?}");
        // the landing at half the warning, once, and not again, nor a click, when a rollback goes back into the spin
        assert_eq!(c.observe(Some(&hud(None, Some(9), Some(90)))), landed(9));
        assert_eq!(c.observe(Some(&hud(None, Some(9), Some(89)))), none);
        assert_eq!(c.observe(Some(&hud(None, Some(9), Some(95)))), none);
        assert_eq!(c.observe(Some(&hud(None, Some(9), Some(88)))), none);
        assert_eq!(c.observe(Some(&hud(Some(9), None, Some(1200)))), changed(9));
        assert_eq!(c.observe(Some(&hud(Some(9), None, Some(1199)))), none);
        // a predicted end a rollback takes back (no card, or no status at all, between two frames of one window):
        // neither the change nor, inside the warning, the roll or the landing plays again
        assert_eq!(c.observe(Some(&hud(Some(9), None, None))), none);
        assert_eq!(c.observe(None), none);
        assert_eq!(c.observe(Some(&hud(Some(9), None, Some(1198)))), none);
        assert_eq!(c.observe(Some(&hud(Some(9), Some(4), Some(180)))), rolled);
        assert_eq!(c.observe(Some(&hud(Some(9), Some(4), None))), none);
        assert_eq!(c.observe(Some(&hud(Some(9), Some(4), Some(150)))), click);
        assert_eq!(c.observe(Some(&hud(Some(9), Some(4), Some(80)))), landed(4));
        assert_eq!(c.observe(Some(&hud(Some(9), Some(4), None))), none);
        assert_eq!(c.observe(Some(&hud(Some(9), Some(4), Some(79)))), none);
        assert_eq!(c.observe(Some(&hud(Some(4), None, Some(1200)))), changed(4));
    }
}
