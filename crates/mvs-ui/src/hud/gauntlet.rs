//! (the port's own) A Gauntlet run's HUD: the wave and the quota's counter in the scoreboard's label, the run's clock in
//! its clock, and under the clock the wave bar's quota pips, the wave's event card, the XP bar with the level and the
//! gold, and the names of the elites and bosses on the stage in their tier's colour; at the left edge the build strip
//! (up to 12 cards as icons with their level). Also the drawing helpers the draft's overlay shares (`menu::gauntlet`):
//! a plate, a line of text in the scoreboard clock's typeface, a card's icon and the rarity colours.
//!
//! Deviation: the elites' and bosses' names stand in a list under the XP bar, not over the fighters (every enemy of a
//! crowd mode shares one HUD slot, `ENEMY_SLOT`, so no marker follows one). The event card is drawn here in the Chaos
//! Wheel card's look (a small label over the name), not by the wheel's card object, which reads a mutator pool.
//!
//! Unverified: the tier colours of the elites' names (a table of the port's own: the Wild purple for the buffs that
//! change what a hit does, orange for the rest, gold for a boss); the card icons' art (the perk page's category
//! backings with the card's initials over them, as a perk with no icon of its own is shown) is the port's pick.

use mvs_sim::modes::gauntlet::catalogue::{self, CardId, Rarity, Tag};
use mvs_sim::modes::gauntlet::relics::RelicId;

use super::replay_bar::BarStyle;
use crate::bundle::Rgba;
use crate::element::{BoxEl, DrawEffects, Element, ElementList, PaintGeometry, TextEl};
use crate::menu::custom_text as words;
use crate::text::{FontInfo, Fonts};

/// The most cards the build strip shows.
pub const STRIP_MAX: usize = 12;

/// The perk page's three category backings (`UI_Perks_Item`'s icon of a perk with none): attack, defense, utility.
const BACKINGS: [&str; 3] = [
    "/Game/Panda_Main/UI/PreMatch/Images/Perks/ui_perkbg_attack.ui_perkbg_attack",
    "/Game/Panda_Main/UI/PreMatch/Images/Perks/ui_perkbg_defense.ui_perkbg_defense",
    "/Game/Panda_Main/UI/PreMatch/Images/Perks/ui_perkbg_utility.ui_perkbg_utility",
];

/// The folder of the perk page's icons (`UI_Perks_Item`'s PerkData.Icon textures).
const PERK_ICONS: &str = "/Game/Panda_Main/UI/PreMatch/Images/Perks/Icons";

/// The cards whose effect is a build perk's, with that perk's own icon texture (the perk's PerkData.Icon; the card's
/// effect in the build's class is the perk's, or the nearest one the build has an icon for). Every other card has no
/// art in the beta and stands on a category backing with its initials. No mutator has an icon: the Chaos Wheel's card
/// is text.
///
/// Unverified: the pairs where the card's effect is only like the perk's (hit_refund, armored_start, shields_up,
/// long_shot, collateral, wrecker); the rest are the same effect.
const PERK_ART: [(&str, &str); 28] = [
    ("heavy_fists", "ATK-Increased-Ground-Melee-Damage-v1"),
    ("sky_splitter", "ATK-Increased-Air-Melee-Damage-v1"),
    ("meteor_arm", "ATK-Increased-Air-Melee-Knockback-v3"),
    ("hot_shot", "ATK-Increased-Projectile-Damage-v2"),
    ("long_shot", "ATK-Sniper-V0"),
    ("home_run", "ATK-HorizontalDmgBoost"),
    ("uppercut", "ATK-VerticalDmgBoost"),
    ("pile_on", "ATK-Painted-Target-v0"),
    ("armor_breaker", "ATK-ArmorCrush"),
    ("wrecker", "ATK-ArmorCrush"),
    ("thick_skin", "DEF-Damage-Reduction-v2"),
    ("shields_up", "UTI-ProjectileGreyHealth"),
    ("dodge_armor", "DEF-DodgeArmor"),
    ("mirror_dodge", "DEF-DodgeReflect"),
    ("projectile_ward", "DEF-ProjectileBlock"),
    ("armored_start", "DEF-StrongerThanEver"),
    ("triple_jump", "PSV-Extra-Jump-v2"),
    ("moon_boots", "PSV-Jump-Height-v1"),
    ("fleet_foot", "PSV-Movement-Speed-v3"),
    ("refresher", "ATK-RefreshSpecials"),
    ("quick_draw", "PSV-Ability-Cooldown-Reduction-v1"),
    ("hit_refund", "DEF-AbilityRefundOnHit"),
    ("dodge_refund", "UTI-AbilityRefundDodge"),
    ("hex_refund", "ATK-DeubuffCooldown"),
    ("firestarter", "ATK-FireProjectile"),
    ("frost_shot", "ATK-IceProjectile"),
    ("static_shot", "ATK-ElectricProjectile"),
    ("collateral", "ATK-IncreaseProjectileKB"),
];

/// A card's perk icon texture, if the build has art for its effect.
pub fn art_of(key: &str) -> Option<String> {
    let (_, n) = PERK_ART.iter().find(|(k, _)| *k == key)?;
    Some(format!("{PERK_ICONS}/{n}.{n}"))
}

/// The cards that are defence's, whatever their tags say (the rest are told by their tags).
const DEFENSE: [&str; 12] = [
    "thick_skin",
    "anchor",
    "back_off",
    "shields_up",
    "dodge_armor",
    "mirror_dodge",
    "projectile_ward",
    "armored_start",
    "dodge_frenzy",
    "dodge_refund",
    "blood_price",
    "glass_cannon",
];

const WHITE: Rgba = [0.95, 0.95, 0.95, 1.0];
const GREY: Rgba = [0.7, 0.72, 0.8, 1.0];
const PLATE: Rgba = [0.05, 0.06, 0.14, 0.78];
const GOLD: Rgba = [1.0, 0.8, 0.25, 1.0];
const XP_FILL: Rgba = [0.42, 0.78, 1.0, 1.0];
const PIP_ON: Rgba = [1.0, 0.82, 0.3, 1.0];
const PIP_OFF: Rgba = [1.0, 1.0, 1.0, 0.18];
/// The elite names' colours (the Chaos Wheel's tiers' colours: Mild, Wild, Chaos) and a boss's gold.
const MILD: Rgba = [0.38, 0.78, 1.0, 1.0];
const WILD: Rgba = [0.74, 0.48, 1.0, 1.0];
const CHAOS: Rgba = [1.0, 0.52, 0.12, 1.0];
const EVENT: Rgba = [1.0, 0.6, 0.25, 1.0];

/// A card's frame colour by rarity: white, blue, purple, gold; red for a cursed card, gold for an evolution.
pub fn rarity_color(r: Rarity) -> Rgba {
    match r {
        Rarity::Common => [0.92, 0.92, 0.92, 1.0],
        Rarity::Rare => [0.3, 0.55, 1.0, 1.0],
        Rarity::Epic => [0.66, 0.36, 0.95, 1.0],
        Rarity::Legendary | Rarity::Evolution => GOLD,
        Rarity::Cursed => [0.92, 0.16, 0.16, 1.0],
    }
}

/// An enemy of a tier past Plain, as the HUD lists it: the tier's word key and the fighter's name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnemyHud {
    pub tier: &'static str,
    pub name: String,
}

/// A Gauntlet run as the HUD reads it each frame (`Hud::set_gauntlet`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GauntletHud {
    pub wave: u32,
    pub waves: u32,
    /// The ring-outs this wave and the count that clears it.
    pub rung_out: u32,
    pub quota: u32,
    pub level: u32,
    pub xp: u32,
    pub xp_next: u32,
    pub gold: u32,
    /// The picks banked for the next intermission.
    pub picks: u32,
    /// The run's clock, seconds.
    pub seconds: f64,
    /// The cards taken, in pick order, with their level.
    pub build: Vec<(CardId, u8)>,
    /// The relics held (those no card of the build already shows).
    pub relics: Vec<RelicId>,
    /// This wave's event's key and its theme's.
    pub event: Option<&'static str>,
    pub theme: Option<&'static str>,
    /// The elites and bosses on the stage.
    pub enemies: Vec<EnemyHud>,
}

/// The scoreboard's counter: the wave of the run's waves.
pub fn counter(h: &GauntletHud) -> String {
    super::custom_text::gauntlet_counter(h.wave, h.waves)
}

/// The text beside the quota's pips: the ring-outs of the wave's quota.
pub fn quota_line(h: &GauntletHud) -> String {
    super::custom_text::gauntlet_quota(h.rung_out.min(h.quota), h.quota)
}

/// One u: a pixel of a 1280 x 720 screen.
pub fn unit(size: [u32; 2]) -> f64 {
    (f64::from(size[1]) / 720.0).min(f64::from(size[0]) / 1280.0)
}

/// A filled rectangle (x, y, w, h) in device pixels.
pub fn rect(list: &mut ElementList, layer: i32, r: [f64; 4], tint: Rgba) {
    let geometry = PaintGeometry { size: [r[2], r[3]], transform: [1.0, 0.0, 0.0, 1.0, r[0], r[1]] };
    let el = BoxEl { geometry, tint, uv: [0.0, 0.0, 1.0, 1.0], ..BoxEl::default() };
    list.push(layer, None, DrawEffects::NONE, Element::Box(el));
}

/// A picture (a store texture by its path) over `r`.
pub fn picture(list: &mut ElementList, layer: i32, r: [f64; 4], texture: &str, tint: Rgba) {
    let geometry = PaintGeometry { size: [r[2], r[3]], transform: [1.0, 0.0, 0.0, 1.0, r[0], r[1]] };
    let el = BoxEl { geometry, texture: Some(texture.to_owned()), tint, uv: [0.0, 0.0, 1.0, 1.0], ..BoxEl::default() };
    list.push(layer, None, DrawEffects::NONE, Element::Box(el));
}

/// A frame of `w` pixels around `r`, as four plates.
pub fn frame(list: &mut ElementList, layer: i32, r: [f64; 4], w: f64, tint: Rgba) {
    rect(list, layer, [r[0], r[1], r[2], w], tint);
    rect(list, layer, [r[0], r[1] + r[3] - w, r[2], w], tint);
    rect(list, layer, [r[0], r[1] + w, w, r[3] - 2.0 * w], tint);
    rect(list, layer, [r[0] + r[2] - w, r[1] + w, w, r[3] - 2.0 * w], tint);
}

/// A line of `size` pixels with its left (`align` 0), centre (0.5) or right (1) at `at.0` and its middle at `at.1`,
/// in the style's typeface; `color` over the style's.
#[allow(clippy::too_many_arguments)]
pub fn text(
    list: &mut ElementList,
    fonts: &mut Fonts,
    layer: i32,
    style: &BarStyle,
    at: [f64; 2],
    align: f64,
    size: f64,
    s: &str,
    color: Rgba,
) {
    if s.is_empty() {
        return;
    }
    let info = FontInfo { typeface: style.typeface.clone(), size, outline: style.outline, ..FontInfo::default() };
    let m = fonts.measure(&info, s, 1.0);
    let run = fonts.shape(&info, s, 1.0);
    let geometry = PaintGeometry {
        size: [m.width, m.height],
        transform: [1.0, 0.0, 0.0, 1.0, at[0] - m.width * align, at[1] - m.height / 2.0],
    };
    let mut outline_color = style.outline_color;
    outline_color[3] *= color[3];
    let el = TextEl { geometry, run, color, outline_color, material: None };
    list.push(layer, None, DrawEffects::NONE, Element::Text(el));
}

/// The category backing a card's icon stands on: 0 attack, 1 defense, 2 utility.
pub fn category(key: &str, tags: &[Tag]) -> usize {
    if DEFENSE.contains(&key) {
        1
    } else if tags
        .iter()
        .any(|t| matches!(t, Tag::Fire | Tag::Ice | Tag::Shock | Tag::Projectile | Tag::RingOut | Tag::Ground))
    {
        0
    } else if tags.iter().any(|t| matches!(t, Tag::Dodge)) {
        1
    } else if tags.is_empty() && !matches!(key, "pie_tin") {
        // (a plain damage or hitstun card with no tag is an attack's)
        0
    } else {
        2
    }
}

/// A card's initials, as a perk with no icon of its own shows its name's.
pub fn initials(name: &str) -> String {
    name.split(|c: char| c.is_whitespace() || c == '-').filter_map(|s| s.chars().next()).take(2).collect()
}

/// A card's icon in `r`: its category's backing with the card's initials over it, a frame in `edge` and a level
/// pip at the corner (`level` 0: none).
#[allow(clippy::too_many_arguments)]
pub fn card_icon(
    list: &mut ElementList,
    fonts: &mut Fonts,
    layer: i32,
    style: &BarStyle,
    r: [f64; 4],
    id: CardId,
    level: u8,
    edge: Rgba,
    u: f64,
) {
    let Some(row) = catalogue::card_of(id) else { return };
    let name = words::gauntlet_card_name(row.key);
    let pip = if level > 0 && row.max_level > 1 { words::gauntlet_pip(level) } else { String::new() };
    let art = art_of(row.key);
    icon(list, fonts, layer, style, r, category(row.key, row.tags), art.as_deref(), &initials(name), &pip, edge, u);
}

/// An icon of a shop stock that is no card (a reroll, a heal): the utility backing with `initials`.
#[allow(clippy::too_many_arguments)]
pub fn plain_icon(
    list: &mut ElementList,
    fonts: &mut Fonts,
    layer: i32,
    style: &BarStyle,
    r: [f64; 4],
    initials: &str,
    edge: Rgba,
    u: f64,
) {
    icon(list, fonts, layer, style, r, 2, None, initials, "", edge, u);
}

#[allow(clippy::too_many_arguments)]
fn icon(
    list: &mut ElementList,
    fonts: &mut Fonts,
    layer: i32,
    style: &BarStyle,
    r: [f64; 4],
    backing: usize,
    art: Option<&str>,
    initials: &str,
    pip: &str,
    edge: Rgba,
    u: f64,
) {
    rect(list, layer, r, PLATE);
    let size = (r[3] * 0.36).max(8.0 * u);
    if let Some(art) = art {
        // (a perk's own icon)
        picture(list, layer, r, art, WHITE);
    } else {
        picture(list, layer, r, BACKINGS[backing.min(2)], [1.0, 1.0, 1.0, 0.9]);
        text(list, fonts, layer + 1, style, [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0], 0.5, size, initials, WHITE);
    }
    frame(list, layer + 2, r, (2.0 * u).max(1.0), edge);
    let s = size * 0.55;
    text(list, fonts, layer + 2, style, [r[0] + r[2] - 3.0 * u, r[1] + r[3] - s * 0.6], 1.0, s, pip, WHITE);
}

/// The frame colour of a build icon: the card's rarity (red cursed, gold evolution).
fn icon_edge(id: CardId) -> Rgba {
    catalogue::card_of(id).map_or(WHITE, |c| rarity_color(c.rarity))
}

/// The colour an enemy tier's name takes (`Elite::key`, `"boss"`).
pub fn tier_color(tier: &str) -> Rgba {
    match tier {
        "boss" => GOLD,
        "shields_up" => MILD,
        "heavy_hitters" | "double_damage" | "giant" => CHAOS,
        _ => WILD,
    }
}

/// The wave bar, event card, XP bar and tier names under the clock (`clock`: the clock's rectangle in device pixels,
/// if shown), or from the top middle of a canvas of `size` while the scoreboard is not shown; the build strip at the
/// left edge.
pub fn draw(
    h: &GauntletHud,
    clock: Option<[f64; 4]>,
    size: [u32; 2],
    layer: i32,
    style: &BarStyle,
    fonts: &mut Fonts,
    list: &mut ElementList,
) {
    let u = unit(size);
    let mid = f64::from(size[0]) / 2.0;
    let mut y = match clock {
        Some(r) => r[1] + r[3] + 10.0 * u,
        None => 96.0 * u,
    };
    let mid = clock.map_or(mid, |r| r[0] + r[2] / 2.0);
    // the quota's pips with their count after them, the pair centred
    if h.quota > 0 {
        let n = f64::from(h.quota);
        let pip = (240.0 * u / n).min(18.0 * u);
        let total = pip * n;
        let count = quota_line(h);
        let count_w = 12.0 * u * count.chars().count() as f64;
        let x0 = mid - (total + 10.0 * u + count_w) / 2.0;
        for i in 0..h.quota {
            let on = i < h.rung_out;
            let r = [x0 + f64::from(i) * pip + 1.0, y + 3.0 * u, pip - 2.0, 9.0 * u];
            rect(list, layer, r, if on { PIP_ON } else { PIP_OFF });
        }
        text(list, fonts, layer, style, [x0 + total + 10.0 * u, y + 8.0 * u], 0.0, 17.0 * u, &count, WHITE);
        y += 24.0 * u;
    }
    // the event card: a label over the name, in the wheel card's look
    if let Some(e) = h.event {
        text(list, fonts, layer, style, [mid, y + 7.0 * u], 0.5, 12.0 * u, words::GAUNTLET_EVENT, GREY);
        text(list, fonts, layer, style, [mid, y + 24.0 * u], 0.5, 22.0 * u, words::gauntlet_event_name(e), EVENT);
        y += 42.0 * u;
    }
    if let Some(t) = h.theme {
        text(list, fonts, layer, style, [mid, y + 8.0 * u], 0.5, 17.0 * u, words::gauntlet_theme_name(t), CHAOS);
        y += 22.0 * u;
    }
    // the XP row: the level left of the bar, the gold and the banked picks right of it, the level's pips under it
    let bar = [mid - 130.0 * u, y + 4.0 * u, 260.0 * u, 10.0 * u];
    let mid_y = bar[1] + bar[3] / 2.0;
    text(
        list,
        fonts,
        layer,
        style,
        [bar[0] - 10.0 * u, mid_y],
        1.0,
        17.0 * u,
        &super::custom_text::gauntlet_lv(h.level),
        style.color,
    );
    rect(list, layer, bar, [0.0, 0.0, 0.0, 0.5]);
    let fill = if h.xp_next > 0 { (f64::from(h.xp) / f64::from(h.xp_next)).clamp(0.0, 1.0) } else { 0.0 };
    rect(list, layer + 1, [bar[0], bar[1], bar[2] * fill, bar[3]], XP_FILL);
    frame(list, layer + 2, bar, 1.0, [1.0, 1.0, 1.0, 0.35]);
    let right = bar[0] + bar[2] + 10.0 * u;
    // (a coin: a gold disc made of two plates, then the sum)
    let coin = 12.0 * u;
    rect(list, layer, [right + 2.0 * u, mid_y - coin / 2.0, coin - 4.0 * u, coin], GOLD);
    rect(list, layer, [right, mid_y - coin / 2.0 + 2.0 * u, coin, coin - 4.0 * u], GOLD);
    text(list, fonts, layer, style, [right + coin + 5.0 * u, mid_y], 0.0, 17.0 * u, &h.gold.to_string(), GOLD);
    if h.picks > 0 {
        let at = right + coin + 5.0 * u + 11.0 * u * (h.gold.to_string().len() as f64) + 14.0 * u;
        text(
            list,
            fonts,
            layer,
            style,
            [at, mid_y],
            0.0,
            15.0 * u,
            &super::custom_text::gauntlet_banked(h.picks),
            PIP_ON,
        );
    }
    let pips = h.level.min(20);
    for i in 0..pips {
        let r = [bar[0] + f64::from(i) * 7.0 * u, bar[1] + bar[3] + 3.0 * u, 5.0 * u, 5.0 * u];
        rect(list, layer, r, PIP_ON);
    }
    y = bar[1] + bar[3] + 16.0 * u;
    // the elites' and bosses' names
    for e in h.enemies.iter().take(6) {
        let tier = words::gauntlet_tier_name(e.tier);
        if tier.is_empty() {
            continue;
        }
        let s = format!("{tier}  {}", e.name);
        text(list, fonts, layer, style, [mid, y + 8.0 * u], 0.5, 17.0 * u, &s, tier_color(e.tier));
        y += 20.0 * u;
    }
    draw_strip(h, size, layer, style, fonts, list);
}

/// The build strip: a column of up to `STRIP_MAX` icons at the left edge, the relics after the cards.
fn draw_strip(
    h: &GauntletHud,
    size: [u32; 2],
    layer: i32,
    style: &BarStyle,
    fonts: &mut Fonts,
    list: &mut ElementList,
) {
    let u = unit(size);
    let ox = (f64::from(size[0]) - 1280.0 * u) / 2.0;
    let oy = (f64::from(size[1]) - 720.0 * u) / 2.0;
    let icon = 38.0 * u;
    let shown = h
        .build
        .iter()
        .map(|&(id, lv)| (id, lv))
        .chain(h.relics.iter().map(|&r| (CardId(r.0), 0)).filter(|(id, _)| !h.build.iter().any(|(b, _)| b == id)));
    for (i, (id, level)) in shown.take(STRIP_MAX).enumerate() {
        let r = [ox + 12.0 * u, oy + (150.0 + i as f64 * 44.0) * u, icon, icon];
        card_icon(list, fonts, layer, style, r, id, level, icon_edge(id), u);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> GauntletHud {
        GauntletHud {
            wave: 3,
            waves: 20,
            rung_out: 2,
            quota: 7,
            level: 2,
            xp: 4,
            xp_next: 7,
            gold: 35,
            picks: 0,
            seconds: 61.0,
            ..GauntletHud::default()
        }
    }

    #[test]
    fn the_counter_and_the_line_read_the_run() {
        assert_eq!(counter(&run()), "WAVE 3/20");
        assert_eq!(quota_line(&run()), "2 / 7");
        // (a count past the quota while the wave ends is shown as the quota)
        assert_eq!(quota_line(&GauntletHud { rung_out: 9, ..run() }), "7 / 7");
    }

    #[test]
    fn perk_art_belongs_to_cards_and_is_counted() {
        for (key, _) in PERK_ART {
            assert!(catalogue::of_key(key).is_some(), "{key} is no card");
            assert!(art_of(key).is_some_and(|a| a.starts_with(PERK_ICONS)));
        }
        let with = catalogue::CARDS.iter().filter(|c| art_of(c.key).is_some()).count();
        assert_eq!(with, 28);
        assert_eq!(catalogue::CARDS.len() - with, 82 - 28, "the cards left on a backing with initials");
        assert_eq!(
            art_of("heavy_fists").as_deref(),
            Some(
                "/Game/Panda_Main/UI/PreMatch/Images/Perks/Icons/ATK-Increased-Ground-Melee-Damage-v1.ATK-Increased-Ground-Melee-Damage-v1"
            )
        );
        assert!(art_of("glass_cannon").is_none());
    }

    #[test]
    fn a_card_stands_on_the_backing_of_its_kind() {
        assert_eq!(category("heavy_fists", &[Tag::Ground]), 0);
        assert_eq!(category("thick_skin", &[]), 1);
        assert_eq!(category("dodge_armor", &[Tag::Dodge]), 1);
        assert_eq!(category("triple_jump", &[Tag::Air]), 2);
        assert_eq!(initials("Heavy Fists"), "HF");
        assert_eq!(initials("Ring-Out Snack"), "RO");
        // (every card of the catalogue has a name here, or the HUD would show its key)
        for c in catalogue::CARDS {
            assert_ne!(words::gauntlet_card_name(c.key), "", "{}", c.key);
        }
    }

    #[test]
    fn tiers_have_colours_and_names() {
        for e in mvs_sim::modes::gauntlet::Elite::ALL {
            assert!(!words::gauntlet_tier_name(e.key()).is_empty(), "{}", e.key());
        }
        assert_eq!(words::gauntlet_tier_name("boss"), "Boss");
        assert_eq!(words::gauntlet_tier_name("plain"), "");
        assert_eq!(tier_color("boss"), GOLD);
    }
}
