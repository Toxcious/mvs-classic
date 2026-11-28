//! The Gauntlet's cards as data (`docs/gauntlet-plan.md` "The catalogue"): the contract the sim (the draft, the
//! cards' effects) and the UI (names and effect text by [`key`], in `mvs-ui` `custom_text.rs`) both read. The port's
//! own: no card is in the build.
//!
//! A card's id is its row in the plan's table and never changes: rows 1-69 keep their number, the cursed rows X1..
//! are 101.., the evolutions V1.. 201... A card's key is a stable word key the UI types its words by. Its fighters
//! kind, max level, tags and evolution parts are a first set the sim track may tune; the id and the key stay.

use crate::State;

/// A card of the catalogue: its row number in the plan's table (the module's doc).
#[derive(State, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct CardId(pub u16);

/// A card's rarity: how often the draft draws it, and its frame's colour. In rising order: a draft's floor
/// (`Draft::floor`) keeps it and those after it (Cursed and Evolution are no floor's).
#[derive(State, Copy, PartialEq, Eq, Debug, Default)]
pub enum Rarity {
    #[default]
    Common,
    Rare,
    Epic,
    Legendary,
    /// A strong upside with a real cost (the plan's X rows).
    Cursed,
    /// The fusion of two cards at their max level (the plan's V rows).
    Evolution,
}

/// How a card works (the plan's mechanism letter).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mech {
    /// A: a build class as it is.
    Build,
    /// B: a build class with the card's own values (`set_buff_values`).
    BuildValues,
    /// C: a port-own class `Gauntlet*` with code defaults and hooks.
    Own,
    /// D: a mode rule over the run's state.
    Rule,
    /// E: a new system.
    System,
}

/// The fighters a card is drawn for: every one, or those with a kind (the sim's `kinds.rs`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fighters {
    All,
    /// A move with a thrown or fired projectile (a hand table).
    Projectile,
    /// An ability row with more than one charge (the data's MaxCount > 1).
    Ammo,
    /// A throw or a hold (a hand table).
    Grab,
    /// A minion of its own (a hand table).
    Summon,
    /// Comp_Pawn_Rage (Shaggy).
    Rage,
}

/// A synergy tag: a card sharing one with the build weighs more in the draft.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tag {
    Fire,
    Ice,
    Shock,
    Dodge,
    Air,
    Ground,
    Projectile,
    RingOut,
    Gold,
    Ally,
    Cursed,
}

/// One row of the catalogue.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Card {
    pub id: CardId,
    /// The stable word key (the UI's names and effect text, the records' build).
    pub key: &'static str,
    pub rarity: Rarity,
    pub mech: Mech,
    pub fighters: Fighters,
    /// The highest level a card climbs to (1 for a card with no levels).
    pub max_level: u8,
    pub tags: &'static [Tag],
    /// An evolution's two parts, each at its max level before the evolution is drawn.
    pub parts: Option<(CardId, CardId)>,
}

use Fighters as F;
use Mech as M;
use Rarity as R;
use Tag as T;

const fn card(
    id: u16,
    key: &'static str,
    rarity: Rarity,
    mech: Mech,
    fighters: Fighters,
    max_level: u8,
    tags: &'static [Tag],
) -> Card {
    Card { id: CardId(id), key, rarity, mech, fighters, max_level, tags, parts: None }
}

const fn evolution(
    id: u16,
    key: &'static str,
    mech: Mech,
    fighters: Fighters,
    tags: &'static [Tag],
    a: u16,
    b: u16,
) -> Card {
    Card {
        id: CardId(id),
        key,
        rarity: R::Evolution,
        mech,
        fighters,
        max_level: 1,
        tags,
        parts: Some((CardId(a), CardId(b))),
    }
}

/// Every card, by id.
pub const CARDS: &[Card] = &[
    card(1, "heavy_fists", R::Common, M::Build, F::All, 3, &[T::Ground]),
    card(2, "sky_splitter", R::Common, M::Build, F::All, 3, &[T::Air]),
    card(3, "launch_pad", R::Common, M::Build, F::All, 3, &[T::Ground]),
    card(4, "meteor_arm", R::Common, M::Build, F::All, 3, &[T::Air]),
    card(5, "hot_shot", R::Common, M::Build, F::Projectile, 3, &[T::Projectile]),
    card(6, "far_reach", R::Rare, M::Build, F::Projectile, 3, &[T::Projectile]),
    card(7, "long_shot", R::Rare, M::Build, F::Projectile, 3, &[T::Projectile]),
    card(8, "home_run", R::Rare, M::Build, F::All, 3, &[]),
    card(9, "uppercut", R::Rare, M::Build, F::All, 3, &[T::Air]),
    card(10, "bully", R::Rare, M::Own, F::All, 3, &[]),
    card(11, "pile_on", R::Common, M::Build, F::All, 3, &[]),
    card(12, "armor_breaker", R::Rare, M::Build, F::All, 1, &[]),
    card(13, "desperado", R::Epic, M::Build, F::All, 3, &[]),
    card(14, "wrecker", R::Epic, M::Build, F::All, 1, &[]),
    card(15, "combo_starter", R::Rare, M::Own, F::All, 3, &[]),
    card(16, "finisher", R::Rare, M::Own, F::All, 3, &[T::RingOut]),
    card(17, "spec_ops", R::Rare, M::Own, F::All, 3, &[]),
    card(18, "thick_skin", R::Common, M::Own, F::All, 3, &[]),
    card(19, "anchor", R::Common, M::BuildValues, F::All, 3, &[]),
    card(20, "back_off", R::Rare, M::Own, F::All, 3, &[]),
    card(21, "shields_up", R::Epic, M::Build, F::All, 1, &[]),
    card(22, "dodge_armor", R::Common, M::Build, F::All, 2, &[T::Dodge]),
    card(23, "mirror_dodge", R::Rare, M::Build, F::All, 1, &[T::Dodge, T::Projectile]),
    card(24, "projectile_ward", R::Rare, M::Build, F::All, 3, &[T::Projectile]),
    card(25, "armored_start", R::Common, M::Rule, F::All, 3, &[]),
    card(26, "triple_jump", R::Rare, M::Build, F::All, 1, &[T::Air]),
    card(27, "moon_boots", R::Common, M::BuildValues, F::All, 1, &[T::Air]),
    card(28, "fleet_foot", R::Common, M::Own, F::All, 3, &[T::Ground]),
    card(29, "air_show", R::Legendary, M::Build, F::All, 1, &[T::Air]),
    card(30, "feather_fall", R::Rare, M::Own, F::All, 3, &[T::Air]),
    card(31, "dodge_frenzy", R::Epic, M::BuildValues, F::All, 1, &[T::Dodge, T::Air]),
    card(32, "refresher", R::Common, M::Build, F::All, 1, &[T::RingOut]),
    card(33, "quick_draw", R::Common, M::Own, F::All, 3, &[]),
    card(34, "ability_frenzy", R::Legendary, M::Own, F::All, 1, &[T::RingOut]),
    card(35, "big_brain", R::Epic, M::Build, F::All, 1, &[]),
    card(36, "hit_refund", R::Rare, M::Build, F::All, 1, &[]),
    card(37, "dodge_refund", R::Common, M::Build, F::All, 1, &[T::Dodge]),
    card(38, "hex_refund", R::Rare, M::Build, F::All, 2, &[]),
    card(39, "quick_charge", R::Common, M::Own, F::All, 3, &[]),
    card(40, "overcharge", R::Epic, M::Build, F::All, 1, &[T::Ice]),
    card(41, "deep_pockets", R::Rare, M::Own, F::Ammo, 3, &[]),
    card(42, "firestarter", R::Rare, M::Build, F::Projectile, 1, &[T::Fire, T::Projectile]),
    card(43, "frost_shot", R::Rare, M::Build, F::Projectile, 2, &[T::Ice, T::Projectile]),
    card(44, "static_shot", R::Rare, M::Build, F::Projectile, 3, &[T::Shock, T::Projectile]),
    card(45, "freeze_touch", R::Epic, M::Build, F::All, 1, &[T::Ice]),
    card(46, "chain_lightning", R::Epic, M::Own, F::All, 3, &[T::Shock]),
    card(47, "burning_combo", R::Rare, M::Own, F::All, 3, &[T::Fire]),
    card(48, "collateral", R::Epic, M::Build, F::All, 3, &[T::RingOut]),
    card(49, "vampires_kiss", R::Rare, M::BuildValues, F::All, 3, &[]),
    card(50, "ring_out_snack", R::Common, M::Rule, F::All, 3, &[T::RingOut]),
    card(51, "send_off", R::Epic, M::Build, F::All, 3, &[T::RingOut]),
    card(52, "momentum", R::Rare, M::Own, F::All, 3, &[T::RingOut]),
    card(53, "bounty_hunter", R::Common, M::Rule, F::All, 3, &[T::Gold]),
    card(54, "scholar", R::Common, M::Rule, F::All, 3, &[]),
    card(55, "lucky", R::Rare, M::Rule, F::All, 3, &[T::Gold]),
    card(56, "shadow_partner", R::Legendary, M::System, F::All, 1, &[T::Ally]),
    card(57, "helper_tv", R::Epic, M::Rule, F::All, 1, &[T::Ally]),
    card(58, "pie_tin", R::Common, M::Rule, F::All, 1, &[T::Projectile]),
    card(59, "demolition", R::Rare, M::Rule, F::All, 1, &[]),
    card(60, "supply_drop", R::Rare, M::Rule, F::All, 1, &[]),
    card(61, "snowfall", R::Common, M::Rule, F::All, 1, &[T::Ice]),
    card(62, "giant_growth", R::Epic, M::BuildValues, F::All, 1, &[T::RingOut]),
    card(63, "afterimage", R::Epic, M::System, F::All, 3, &[T::Dodge]),
    card(64, "orbit", R::Legendary, M::System, F::All, 1, &[]),
    card(65, "gravity_well", R::Legendary, M::System, F::All, 1, &[T::RingOut]),
    card(66, "shockwave_landing", R::Epic, M::Build, F::All, 1, &[T::Ground]),
    card(67, "rage_engine", R::Rare, M::Own, F::Rage, 3, &[]),
    card(68, "grappler", R::Rare, M::Own, F::Grab, 3, &[]),
    card(69, "summoner", R::Rare, M::Own, F::Summon, 3, &[T::Ally]),
    card(101, "glass_cannon", R::Cursed, M::Own, F::All, 1, &[T::Cursed]),
    card(102, "featherweight_pact", R::Cursed, M::BuildValues, F::All, 1, &[T::Cursed]),
    card(103, "blood_price", R::Cursed, M::Own, F::All, 1, &[T::Cursed]),
    card(104, "bounty_board", R::Cursed, M::Rule, F::All, 1, &[T::Cursed, T::Gold]),
    card(105, "miniature_me", R::Cursed, M::Build, F::All, 1, &[T::Cursed]),
    card(106, "overclock", R::Cursed, M::Own, F::All, 1, &[T::Cursed]),
    evolution(201, "thunder_god", M::Own, F::Projectile, &[T::Shock], 44, 46),
    evolution(202, "avalanche", M::Own, F::Projectile, &[T::Ice], 43, 45),
    evolution(203, "wrecking_crew", M::Own, F::All, &[T::RingOut], 48, 51),
    evolution(204, "blood_moon", M::Own, F::All, &[], 49, 13),
    evolution(205, "perpetual_motion", M::Own, F::All, &[], 33, 36),
    evolution(206, "event_horizon", M::System, F::All, &[T::RingOut], 65, 51),
    evolution(207, "army_of_me", M::System, F::All, &[T::Ally], 56, 52),
];

/// The card of `id`, or None for an id no row has.
pub fn card_of(id: CardId) -> Option<&'static Card> {
    CARDS.iter().find(|c| c.id == id)
}

/// The card of `id`; panics for an id no row has (an id the sim made is always a row's).
fn row(id: CardId) -> &'static Card {
    card_of(id).unwrap_or_else(|| panic!("gauntlet: no card {}", id.0))
}

/// The card's stable word key (the module's doc).
pub fn key(id: CardId) -> &'static str {
    row(id).key
}

/// The card's synergy tags.
pub fn tags(id: CardId) -> &'static [Tag] {
    row(id).tags
}

/// The card of word key `key`, or None.
pub fn of_key(key: &str) -> Option<CardId> {
    CARDS.iter().find(|c| c.key == key).map(|c| c.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_keys_are_unique() {
        for (i, a) in CARDS.iter().enumerate() {
            for b in &CARDS[i + 1..] {
                assert_ne!(a.id, b.id, "id {} twice", a.id.0);
                assert_ne!(a.key, b.key, "key {} twice", a.key);
            }
        }
    }

    #[test]
    fn ids_are_the_plans_rows() {
        let ids: Vec<u16> = CARDS.iter().map(|c| c.id.0).collect();
        let want: Vec<u16> = (1..=69).chain(101..=106).chain(201..=207).collect();
        assert_eq!(ids, want);
        // (a card keeps its id and key for good: the records' builds and the UI's words read them)
        assert_eq!(key(CardId(1)), "heavy_fists");
        assert_eq!(key(CardId(49)), "vampires_kiss");
        assert_eq!(key(CardId(101)), "glass_cannon");
        assert_eq!(key(CardId(207)), "army_of_me");
    }

    #[test]
    fn evolutions_have_two_rows_as_parts_and_only_they_do() {
        for c in CARDS {
            assert_eq!(c.parts.is_some(), c.rarity == Rarity::Evolution, "{}", c.key);
            if let Some((a, b)) = c.parts {
                assert!(card_of(a).is_some_and(|p| p.rarity != Rarity::Evolution), "{}", c.key);
                assert!(card_of(b).is_some_and(|p| p.rarity != Rarity::Evolution), "{}", c.key);
            }
            assert!(c.max_level >= 1, "{}", c.key);
            assert_eq!(c.tags.contains(&Tag::Cursed), c.rarity == Rarity::Cursed, "{}", c.key);
        }
    }
}
