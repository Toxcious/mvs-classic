//! (the port's own) The stage select screen's board: the maps offered grouped into places, one card per stage the
//! build draws (Sky Arena's four layouts are one place; the Training Room and Classic 3 Platform, the Lab's rooms, are
//! one) and one per custom map (a variant of a stage is a layout on its card), the card in focus, each place's layout
//! shown and the picks. Plain state without widgets, so the screen's rules are tested alone.

use indexmap::{IndexMap, IndexSet};

use crate::bundle::MapInfo;
use crate::menu::custom_text as words;

/// The places in the strip's order, each its stages and the word of each layout on its tabs, the one that names the
/// card first (its MapData display name is the place's: "Sky Arena", not "Sky Arena Platforms"). The stage keys are
/// `mvs_import::kinds::gamedata::STAGES`' (the MapData levels' stages).
const PLACES: &[&[(&str, &str)]] = &[
    // (the Lab's rooms: Classic 3 Platform is the Training Room with three platforms, the same room in its picture)
    &[
        ("trainingroomlarge", words::LAYOUT_STANDARD),
        ("trainingroomsmall", words::LAYOUT_1V1),
        ("classic3platform_large", words::LAYOUT_THREE_PLATFORMS),
        ("classic3platform_small", words::LAYOUT_THREE_PLATFORMS_1V1),
    ],
    &[
        ("m011_largenoplat", words::LAYOUT_STANDARD),
        ("m011_smallnoplat", words::LAYOUT_1V1),
        ("m011", words::LAYOUT_PLATFORMS),
        ("m011_small", words::LAYOUT_PLATFORMS_1V1),
    ],
    &[("batcave", words::LAYOUT_STANDARD)],
    &[
        ("treehouse", words::LAYOUT_STANDARD),
        ("treehousesmall", words::LAYOUT_1V1),
        ("treehouse_1plat_large", words::LAYOUT_ONE_PLATFORM),
    ],
    &[("scoobydoo", words::LAYOUT_STANDARD), ("scoobydoo_noroof", words::LAYOUT_NO_ROOF)],
    &[("m009", words::LAYOUT_STANDARD), ("m009_small", words::LAYOUT_1V1)],
    &[("m008", words::LAYOUT_STANDARD)],
    &[("m010", words::LAYOUT_STANDARD)],
    &[("trophyroom_largeplatform", words::LAYOUT_STANDARD), ("trophyroom_2platforms", words::LAYOUT_TWO_PLATFORMS)],
];

/// A variant's rank starts here: past every layout of a row.
const AFTER_THE_ROW: usize = 100;

/// The place of stage `key` (its row of `PLACES`, or None: a place of its own) and the word of its layout.
fn place_of(key: &str) -> Option<(usize, usize, &'static str)> {
    PLACES.iter().enumerate().find_map(|(i, row)| row.iter().position(|(k, _)| *k == key).map(|j| (i, j, row[j].1)))
}

/// A layout of a place: one map offered.
#[derive(Clone, Debug)]
pub struct Variant {
    pub map: MapInfo,
    /// Its stage key (`MapInfo::stage`; the map's asset name when it has none).
    pub stage: String,
    /// The word on its tab.
    pub word: String,
    /// It can be picked: the screen's player count and big match rules hold.
    pub open: bool,
    /// Its place in the table's row (a variant after the row, in its base's order).
    rank: usize,
}

/// A place: a card of the strip.
#[derive(Clone, Debug)]
pub struct Place {
    /// The card's name: the display name of its first layout from the player's text.
    pub name: String,
    pub variants: Vec<Variant>,
    /// The layout on show (its tab underlined, the one a pick takes).
    pub current: usize,
}

impl Place {
    pub fn variant(&self) -> &Variant {
        &self.variants[self.current]
    }

    /// Any layout can be picked.
    pub fn open(&self) -> bool {
        self.variants.iter().any(|v| v.open)
    }

    /// Every stage key of the place (a weather pick is kept for each).
    pub fn stages(&self) -> impl Iterator<Item = &str> {
        self.variants.iter().map(|v| v.stage.as_str())
    }
}

/// Standalone packages keep independent picks even when they share scenery.
pub(crate) fn weather_key(m: &MapInfo) -> String {
    if m.data.custom && m.data.variant.is_none() && mvs_stage::package::find(&m.name).is_some() {
        m.name.clone()
    } else {
        m.stage.clone().unwrap_or_else(|| m.name.clone())
    }
}

/// The places of `maps` in the table's order (a stage the table does not name and each custom map, a place of its own,
/// after them in the order they come in `maps`), each with its layouts in the table's order, the variants last;
/// `open` says whether a map can be picked.
pub fn group(maps: &[MapInfo], open: &dyn Fn(&MapInfo) -> bool) -> Vec<Place> {
    // (the key a place is found by and its rank: its table row, or the stage key of a stage no row names)
    let mut places: IndexMap<String, (usize, Place)> = IndexMap::new();
    for m in maps {
        let stage = weather_key(m);
        // (a custom map is a stage of its own over its base's level: a card of its own, but for a variant)
        let own = m.data.custom && m.data.variant.is_none();
        let row = if own { None } else { place_of(&stage) };
        let (key, order) = match row {
            Some((i, _, _)) => (format!("row:{i}"), i),
            None if own => (format!("map:{}", m.name), PLACES.len() + places.len()),
            None => (format!("stage:{stage}"), PLACES.len() + places.len()),
        };
        let (rank, word) = row.map_or((0, words::LAYOUT_STANDARD), |(_, j, w)| (j, w));
        let (rank, word) = match m.data.variant {
            Some(v) => (AFTER_THE_ROW + rank, words::variant_layout(word, v)),
            None => (rank, word.to_string()),
        };
        let v = Variant { map: m.clone(), stage, word, open: open(m), rank };
        let (_, place) = places
            .entry(key)
            .or_insert_with(|| (order, Place { name: String::new(), variants: Vec::new(), current: 0 }));
        place.variants.push(v);
    }
    let mut ranked: Vec<_> = places.into_values().collect();
    ranked.sort_by_key(|(r, _)| *r);
    let mut places: Vec<Place> = ranked.into_iter().map(|(_, p)| p).collect();
    for p in &mut places {
        // (stable: two maps of one layout keep the list's order)
        p.variants.sort_by_key(|v| v.rank);
        p.name = p.variants[0].map.data.display_name.clone();
        p.current = p.variants.iter().position(|v| v.open).unwrap_or(0);
    }
    places
}

/// The strip's cards: the Random card first, then a card per place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Card {
    Random,
    Place(usize),
}

/// What a pick on the focused card did.
#[derive(Clone, Debug, PartialEq)]
pub enum Picked {
    /// Nothing: the card's layout cannot be picked.
    None,
    /// One pick: the map.
    One(String),
    /// The picks of a multi pick changed.
    Changed,
}

/// The screen's state.
#[derive(Clone, Debug)]
pub struct Board {
    pub places: Vec<Place>,
    /// The focused card: 0 the Random card, 1.. the places.
    pub focus: usize,
    /// Several maps are picked (a rotation): a pick ticks or unticks.
    pub multi: bool,
    /// The rotation limit also applies to picks hidden by the current search.
    pub(super) max_picks: Option<usize>,
    /// The maps picked (multi), by name.
    pub picked: IndexSet<String>,
    /// A lobby's current players skip these maps. The host can still tick or untick them.
    pub(super) skipped: std::collections::BTreeMap<String, String>,
    /// Names eligible for Select All in the current search.
    visible: IndexSet<String>,
    /// Every map offered in the caller's order: the order of the picks given back.
    order: Vec<String>,
}

impl Board {
    /// The board of `maps` with the maps `picked` ticked (multi) or the first of them in focus.
    pub fn new(maps: &[MapInfo], picked: &[String], multi: bool, open: &dyn Fn(&MapInfo) -> bool) -> Board {
        let places = group(maps, open);
        let mut b = Board {
            places,
            visible: maps.iter().filter(|m| open(m)).map(|m| m.name.clone()).collect(),
            focus: 1,
            multi,
            max_picks: None,
            picked: IndexSet::new(),
            skipped: Default::default(),
            order: maps.iter().map(|m| m.name.clone()).collect(),
        };
        if multi {
            b.picked = picked.iter().filter(|n| b.visible.contains(*n)).cloned().collect();
        }
        // the focus on the first pick (its layout on show), else on the first place that can be picked
        if let Some((p, v)) = picked.iter().find_map(|n| b.find(n)) {
            b.places[p].current = v;
            b.focus = p + 1;
        } else if let Some(p) = b.places.iter().position(Place::open) {
            b.focus = p + 1;
        }
        if b.places.is_empty() {
            b.focus = 0;
        }
        b
    }

    /// Search changes which cards are visible. Keep picks in hidden rows and
    /// always return the rotation in the opener's original order.
    pub(super) fn filter(&mut self, maps: &[MapInfo], open: &dyn Fn(&MapInfo) -> bool) {
        let focus = self.place().map(|p| p.variant().map.name.clone()).into_iter().collect::<Vec<_>>();
        let next = Self::new(maps, &focus, self.multi, open);
        self.places = next.places;
        self.focus = next.focus;
        self.visible = next.visible;
    }

    /// The place and layout of map `name`.
    pub fn find(&self, name: &str) -> Option<(usize, usize)> {
        self.places
            .iter()
            .enumerate()
            .find_map(|(i, p)| p.variants.iter().position(|v| v.map.name == name).map(|j| (i, j)))
    }

    /// The number of cards (the Random card and the places).
    pub fn cards(&self) -> usize {
        self.places.len() + 1
    }

    pub fn card(&self, i: usize) -> Card {
        if i == 0 { Card::Random } else { Card::Place(i - 1) }
    }

    /// The focused place (None: the Random card).
    pub fn place(&self) -> Option<&Place> {
        self.focus.checked_sub(1).and_then(|i| self.places.get(i))
    }

    /// The focus `dir` cards on, round the strip.
    pub fn step(&mut self, dir: i32) {
        let n = self.cards() as i32;
        self.focus = (self.focus as i32 + dir).rem_euclid(n) as usize;
    }

    /// The focused place's layout `dir` tabs on, round its tabs, past those that cannot be picked; false when it
    /// did not change.
    pub fn step_layout(&mut self, dir: i32) -> bool {
        let Some(i) = self.focus.checked_sub(1) else { return false };
        let Some(p) = self.places.get_mut(i) else { return false };
        let n = p.variants.len() as i32;
        for k in 1..n {
            let j = (p.current as i32 + dir * k).rem_euclid(n) as usize;
            if p.variants[j].open {
                p.current = j;
                return true;
            }
        }
        false
    }

    /// The focused place's layout set to `j` (a click on its tab); false when it cannot be picked.
    pub fn set_layout(&mut self, j: usize) -> bool {
        let Some(p) = self.focus.checked_sub(1).and_then(|i| self.places.get_mut(i)) else { return false };
        if p.variants.get(j).is_none_or(|v| !v.open) || p.current == j {
            return false;
        }
        p.current = j;
        true
    }

    /// Every map that can be picked is picked.
    pub fn all_picked(&self) -> bool {
        !self.visible.is_empty() && self.visible.is_subset(&self.picked)
    }

    /// Offer Clear All when Select All could never fit and there are visible picks to clear.
    pub(super) fn offers_clear(&self) -> bool {
        self.all_picked()
            || self.max_picks.is_some_and(|max| {
                !self.picked.is_disjoint(&self.visible)
                    && self.visible.len() + self.picked.difference(&self.visible).count() > max
            })
    }

    /// The place `i` holds a pick.
    pub fn place_picked(&self, i: usize) -> bool {
        self.places.get(i).is_some_and(|p| p.variants.iter().any(|v| self.picked.contains(&v.map.name)))
    }

    /// A pick on the focused card. One pick: the place's layout, or for the Random card a place drawn with `draw`
    /// (a number in [0, 1)) among those that can be picked, its layout on show. Multi: the place's layout ticked or
    /// unticked. The Random card follows the rotation's Select All or Clear All button.
    pub fn pick(&mut self, draw: f64) -> Picked {
        match (self.card(self.focus), self.multi) {
            (Card::Random, false) => {
                let open: Vec<usize> = (0..self.places.len()).filter(|&i| self.places[i].variant().open).collect();
                if open.is_empty() {
                    return Picked::None;
                }
                let k = ((draw * open.len() as f64) as usize).min(open.len() - 1);
                Picked::One(self.places[open[k]].variant().map.name.clone())
            }
            (Card::Random, true) => {
                if self.offers_clear() {
                    self.clear_all();
                } else {
                    self.select_all();
                }
                Picked::Changed
            }
            (Card::Place(i), multi) => {
                let v = self.places[i].variant();
                if !v.open {
                    return Picked::None;
                }
                let name = v.map.name.clone();
                if !multi {
                    return Picked::One(name);
                }
                if !self.picked.shift_remove(&name) {
                    self.picked.insert(name);
                }
                Picked::Changed
            }
        }
    }

    /// Select All (UI_LAB_MapSelector btn_SelectAll @4407: MapGrid.DeselectAll, then SelectAll(RespectInteractable)):
    /// every map that can be picked is picked; false when nothing changed.
    pub fn select_all(&mut self) -> bool {
        let before = self.picked.len();
        self.picked.extend(self.visible.iter().cloned());
        before != self.picked.len()
    }

    /// Clear All (btn_Clear @4402: MapGrid.DeselectAll); false when nothing was picked.
    pub fn clear_all(&mut self) -> bool {
        let before = self.picked.len();
        self.picked.retain(|n| !self.visible.contains(n));
        before != self.picked.len()
    }

    /// The picks in the caller's order.
    pub fn picks(&self) -> Vec<String> {
        self.order.iter().filter(|n| self.picked.contains(*n)).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::MapData;

    fn map(name: &str, stage: &str, display: &str) -> MapInfo {
        MapInfo {
            name: name.into(),
            data: MapData { display_name: display.into(), min: 2.0, max: 4.0, ..MapData::default() },
            stage: Some(stage.into()),
        }
    }

    fn custom(name: &str, base: &str, display: &str) -> MapInfo {
        let mut m = map(name, base, display);
        m.data.custom = true;
        m
    }

    fn maps() -> Vec<MapInfo> {
        vec![
            map("MD_Small", "m011_smallnoplat", "Sky Arena (1 vs 1)"),
            map("MD_Batcave", "batcave", "Batcave"),
            map("MD_Sky", "m011_largenoplat", "Sky Arena"),
            custom("map_custom_rising", "m011", "Rising Arena"),
            map("MD_NoPlat", "m011", "Sky Arena Platforms"),
            map("MD_New", "somewhere", "Somewhere"),
        ]
    }

    fn all(_: &MapInfo) -> bool {
        true
    }

    #[test]
    fn filtering_preserves_the_rotation_and_changes_only_visible_picks() {
        let maps = maps();
        let mut b = Board::new(&maps, &["MD_Batcave".into()], true, &all);
        b.filter(&maps[2..4], &all);
        assert!(b.select_all());
        assert_eq!(b.picks(), ["MD_Batcave", "MD_Sky", "map_custom_rising"]);
        b.focus = 0;
        assert_eq!(b.pick(0.0), Picked::Changed);
        assert_eq!(b.picks(), ["MD_Batcave"]);
        b.filter(&[], &all);
        assert!(!b.all_picked() && !b.clear_all());
        b.filter(&maps, &all);
        assert_eq!(b.picks(), ["MD_Batcave"]);

        // Two visible stages fit on their own, but a hidden pick already uses one slot.
        b.max_picks = Some(2);
        b.picked.insert("MD_Sky".into());
        b.filter(&maps[2..4], &all);
        assert!(!b.all_picked() && b.offers_clear());
        b.focus = 0;
        assert_eq!(b.pick(0.0), Picked::Changed);
        assert_eq!(b.picks(), ["MD_Batcave"]);
        assert!(!b.offers_clear(), "a hidden pick cannot be cleared here");
    }

    #[test]
    fn the_layouts_of_a_stage_are_one_place() {
        let p = group(&maps(), &all);
        let names: Vec<&str> = p.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            ["Sky Arena", "Batcave", "Rising Arena", "Somewhere"],
            "in the table's order, a custom map and an unknown stage after in the list's order"
        );
        let sky: Vec<(&str, &str)> = p[0].variants.iter().map(|v| (v.map.name.as_str(), v.word.as_str())).collect();
        assert_eq!(
            sky,
            [
                ("MD_Sky", words::LAYOUT_STANDARD),
                ("MD_Small", words::LAYOUT_1V1),
                ("MD_NoPlat", words::LAYOUT_PLATFORMS),
            ],
            "the table's order"
        );
        assert_eq!(p[2].variants.len(), 1, "a custom map is a card of its own");
        assert_eq!(p[2].variants[0].map.name, "map_custom_rising");
        assert_eq!(p[3].variants[0].word, words::LAYOUT_STANDARD, "a stage no row names is a place of its own");
        assert_eq!(p[0].stages().collect::<Vec<_>>(), ["m011_largenoplat", "m011_smallnoplat", "m011"]);
    }

    #[test]
    fn a_variant_is_a_tab_of_its_stage_after_the_builds() {
        let large = |name: &str, base: &str| {
            let mut m = custom(name, base, "");
            m.data.variant = Some(mvs_stage::Variant::Large);
            m
        };
        let mut all_maps = vec![large("map_custom_b", "m011"), large("map_custom_a", "m011_largenoplat")];
        all_maps.extend(maps());
        let p = group(&all_maps, &all);
        assert_eq!(p[0].name, "Sky Arena", "the build's layout names the card");
        let words: Vec<&str> = p[0].variants.iter().map(|v| v.word.as_str()).collect();
        assert_eq!(words, ["Standard", "1 vs 1", "Platforms", "Large", "Platforms Large"]);
        assert_eq!(p[0].variants[3].map.name, "map_custom_a");
        assert_eq!(p.len(), 4, "no card of its own");
    }

    #[test]
    fn a_place_opens_on_a_layout_that_can_be_picked() {
        let p = group(&maps(), &|m| m.name != "MD_Sky");
        assert_eq!(p[0].variant().map.name, "MD_Small");
        let none = group(&maps(), &|m| m.name == "MD_Batcave");
        assert!(!none[0].open() && none[1].open());
    }

    #[test]
    fn the_layout_steps_past_those_that_cannot_be_picked() {
        let mut b = Board::new(&maps(), &[], false, &|m| m.name != "MD_Small");
        assert_eq!(b.focus, 1);
        assert_eq!(b.place().unwrap().variant().map.name, "MD_Sky");
        assert!(b.step_layout(1));
        assert_eq!(b.place().unwrap().variant().map.name, "MD_NoPlat");
        assert!(b.step_layout(1));
        assert_eq!(b.place().unwrap().variant().map.name, "MD_Sky", "round the tabs");
        assert!(!b.set_layout(1), "a closed layout is not set");
        b.step(1);
        assert!(!b.step_layout(1), "a place of one layout keeps it");
        b.step(-3);
        assert_eq!(b.card(b.focus), Card::Place(3), "the focus goes round the strip");
    }

    #[test]
    fn a_single_pick_takes_the_layout_on_show() {
        let mut b = Board::new(&maps(), &["MD_NoPlat".to_string()], false, &all);
        assert_eq!(b.focus, 1, "the current map's place in focus");
        assert_eq!(b.pick(0.0), Picked::One("MD_NoPlat".into()), "with its layout on show");
        b.focus = 0;
        assert_eq!(b.pick(0.99), Picked::One("MD_New".into()), "Random draws a place");
        assert_eq!(b.pick(0.0), Picked::One("MD_NoPlat".into()));
        let mut shut = Board::new(&maps(), &[], false, &|m| m.name == "MD_Batcave");
        assert_eq!(shut.focus, 2, "the focus starts on a place that can be picked");
        shut.focus = 1;
        assert_eq!(shut.pick(0.0), Picked::None);
        shut.focus = 0;
        assert_eq!(shut.pick(0.7), Picked::One("MD_Batcave".into()), "Random draws only what can be picked");
    }

    #[test]
    fn a_multi_pick_ticks_and_unticks() {
        let mut b = Board::new(&maps(), &["MD_Batcave".into(), "MD_Gone".into()], true, &|m| m.name != "MD_New");
        assert_eq!(b.picks(), ["MD_Batcave"], "a map not offered is not kept");
        assert_eq!(b.focus, 2);
        b.focus = 1;
        assert_eq!(b.pick(0.0), Picked::Changed);
        assert!(b.place_picked(0));
        assert_eq!(b.picks(), ["MD_Batcave", "MD_Sky"], "in the caller's order");
        b.step_layout(1);
        b.pick(0.0);
        assert_eq!(b.picks(), ["MD_Small", "MD_Batcave", "MD_Sky"]);
        b.focus = 4;
        assert_eq!(b.pick(0.0), Picked::None, "a closed map is not ticked");
        b.focus = 0;
        b.pick(0.0);
        assert!(b.all_picked());
        assert_eq!(b.picks().len(), 5, "Random ticks every map that can be picked");
        b.pick(0.0);
        assert!(b.picks().is_empty(), "and unticks them all");
        b.focus = 1;
        b.pick(0.0);
        b.pick(0.0);
        assert!(!b.place_picked(0), "a second pick unticks");
    }

    #[test]
    fn select_all_picks_every_open_map_and_clear_all_none() {
        let mut b = Board::new(&maps(), &["MD_Batcave".into()], true, &|m| m.name != "MD_New");
        assert!(b.select_all());
        assert_eq!(b.picks().len(), 5, "every map that can be picked");
        assert!(!b.picks().contains(&"MD_New".to_string()));
        assert!(b.all_picked());
        assert!(!b.select_all(), "nothing more to pick");
        assert!(b.clear_all());
        assert!(b.picks().is_empty());
        assert!(!b.clear_all());
    }

    #[test]
    fn the_lab_rooms_are_one_card() {
        let lab = vec![
            map("Map_TrainingRoomSmall", "trainingroomsmall", "Training Room (1 vs 1)"),
            map("Map_TrainingRoomLarge", "trainingroomlarge", "Training Room"),
            map("map_classic_3_platform_1v1", "classic3platform_small", "Classic 3 Platform (1 vs 1)"),
            map("map_classic_3_platform_2v2", "classic3platform_large", "Classic 3 Platform"),
        ];
        let p = group(&lab, &all);
        assert_eq!(p.len(), 1, "one Lab card");
        assert_eq!(p[0].name, "Training Room");
        let words_of: Vec<&str> = p[0].variants.iter().map(|v| v.word.as_str()).collect();
        assert_eq!(
            words_of,
            [
                words::LAYOUT_STANDARD,
                words::LAYOUT_1V1,
                words::LAYOUT_THREE_PLATFORMS,
                words::LAYOUT_THREE_PLATFORMS_1V1
            ]
        );
    }
}
