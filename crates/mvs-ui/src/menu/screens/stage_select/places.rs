//! (the port's own) The stage select screen's board: a card per map offered, in the order of the stages the build
//! draws (Sky Arena's four layouts side by side), the filter that shows the cards of one layout kind (All first),
//! the card in focus and the picks. Plain state without widgets, so the screen's rules are tested alone.

use indexmap::IndexSet;

use crate::bundle::MapInfo;
use crate::menu::custom_text as words;

/// The places in the strip's order, each its stages and the word of each layout on its tabs, the one that names the
/// card first (its MapData display name is the place's: "Sky Arena", not "Sky Arena Platforms"). The stage keys are
/// `mvs_import::kinds::gamedata::STAGES`' (the MapData levels' stages).
const PLACES: &[&[(&str, &str)]] = &[
    &[("trainingroomlarge", words::LAYOUT_STANDARD), ("trainingroomsmall", words::LAYOUT_1V1)],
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
    &[("classic3platform_large", words::LAYOUT_STANDARD), ("classic3platform_small", words::LAYOUT_1V1)],
];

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
    /// Its place in the table's row (a custom layout after the row).
    rank: usize,
}

/// A place: a stage's layouts grouped (`group`), or a card of the strip (`cards`: one layout).
#[derive(Clone, Debug)]
pub struct Place {
    /// The name: a stage's, the display name of its first layout; a card's, its map's display name.
    pub name: String,
    pub variants: Vec<Variant>,
    /// The layout on show (a card's only one).
    pub current: usize,
    /// The layout kind a filter shows it under: its layout's word, `words::CUSTOM_WORD` for a custom map.
    pub kind: String,
    /// Every stage key of its stage's layouts (a weather pick is kept for each).
    family: Vec<String>,
}

impl Place {
    pub fn variant(&self) -> &Variant {
        &self.variants[self.current]
    }

    /// Any layout can be picked.
    pub fn open(&self) -> bool {
        self.variants.iter().any(|v| v.open)
    }

    /// Every stage key of the place's stage, its other layouts' too (a weather pick is kept for each).
    pub fn stages(&self) -> impl Iterator<Item = &str> {
        self.family.iter().map(String::as_str)
    }

    /// The players a layout takes, as its meta line shows them.
    pub fn players(&self) -> (f64, f64) {
        let d = &self.variant().map.data;
        (d.min, d.max)
    }
}

/// The places of `maps` in the table's order (a stage the table does not name after them, in the order its first map
/// comes in `maps`), each with its layouts in the table's order and the custom layouts after; `open` says whether
/// a map can be picked.
pub fn group(maps: &[MapInfo], open: &dyn Fn(&MapInfo) -> bool) -> Vec<Place> {
    // (the key a place is found by and its rank: its table row, or the stage key of a stage no row names)
    let mut keys: Vec<(String, usize)> = Vec::new();
    let mut places: Vec<Place> = Vec::new();
    for m in maps {
        let stage = m.stage.clone().unwrap_or_else(|| m.name.clone());
        let row = place_of(&stage);
        let key = match row {
            Some((i, _, _)) => (format!("row:{i}"), i),
            None => (format!("stage:{stage}"), PLACES.len() + keys.len()),
        };
        let (rank, word) = if m.data.custom {
            (usize::MAX, m.data.display_name.clone())
        } else {
            match row {
                Some((_, j, w)) => (j, w.to_string()),
                None => (0, words::LAYOUT_STANDARD.to_string()),
            }
        };
        let v = Variant { map: m.clone(), stage, word, open: open(m), rank };
        match keys.iter().position(|k| k.0 == key.0) {
            Some(i) => places[i].variants.push(v),
            None => {
                keys.push(key);
                places.push(Place {
                    name: String::new(),
                    variants: vec![v],
                    current: 0,
                    kind: String::new(),
                    family: Vec::new(),
                });
            }
        }
    }
    let mut ranked: Vec<(usize, Place)> = keys.into_iter().map(|k| k.1).zip(places).collect();
    ranked.sort_by_key(|(r, _)| *r);
    let mut places: Vec<Place> = ranked.into_iter().map(|(_, p)| p).collect();
    for p in &mut places {
        // (stable: two maps of one layout keep the list's order)
        p.variants.sort_by_key(|v| v.rank);
        let first = p.variants.iter().find(|v| !v.map.data.custom).unwrap_or(&p.variants[0]);
        p.name = first.map.data.display_name.clone();
        p.current = p.variants.iter().position(|v| v.open).unwrap_or(0);
        p.family = p.variants.iter().map(|v| v.stage.clone()).collect();
    }
    places
}

/// The order of the layout kinds on the filter row, after All.
const KINDS: [&str; 8] = [
    words::LAYOUT_STANDARD,
    words::LAYOUT_1V1,
    words::LAYOUT_PLATFORMS,
    words::LAYOUT_PLATFORMS_1V1,
    words::LAYOUT_ONE_PLATFORM,
    words::LAYOUT_TWO_PLATFORMS,
    words::LAYOUT_NO_ROOF,
    words::CUSTOM_WORD,
];

/// The strip's cards: a card per map of `maps`, the stages in `group`'s order, each stage's layouts side by side.
pub fn cards(maps: &[MapInfo], open: &dyn Fn(&MapInfo) -> bool) -> Vec<Place> {
    let mut out = Vec::new();
    for p in group(maps, open) {
        for v in &p.variants {
            let kind = if v.map.data.custom { words::CUSTOM_WORD.to_string() } else { v.word.clone() };
            out.push(Place {
                name: v.map.data.display_name.clone(),
                variants: vec![v.clone()],
                current: 0,
                kind,
                family: p.family.clone(),
            });
        }
    }
    out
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
    /// The cards after the Random card, every map's (a filter hides some).
    pub places: Vec<Place>,
    /// The filter row's words: All, then the layout kinds the maps have.
    pub filters: Vec<String>,
    /// The filter on (0: All).
    pub filter: usize,
    /// The focused card: 0 the Random card, 1.. the places.
    pub focus: usize,
    /// Several maps are picked (a rotation): a pick ticks or unticks.
    pub multi: bool,
    /// The maps picked (multi), by name.
    pub picked: IndexSet<String>,
    /// Every map offered in the caller's order: the order of the picks given back.
    order: Vec<String>,
}

impl Board {
    /// The board of `maps` with the maps `picked` ticked (multi) or the first of them in focus.
    pub fn new(maps: &[MapInfo], picked: &[String], multi: bool, open: &dyn Fn(&MapInfo) -> bool) -> Board {
        let places = cards(maps, open);
        let mut filters = vec![words::ALL_WORD.to_string()];
        filters.extend(KINDS.iter().filter(|k| places.iter().any(|p| p.kind == **k)).map(|k| k.to_string()));
        // (a kind the table does not order, after the rest)
        for p in &places {
            if !filters.contains(&p.kind) {
                filters.push(p.kind.clone());
            }
        }
        let mut b = Board {
            places,
            filters,
            filter: 0,
            focus: 1,
            multi,
            picked: IndexSet::new(),
            order: maps.iter().map(|m| m.name.clone()).collect(),
        };
        if multi {
            b.picked = picked
                .iter()
                .filter(|n| b.find(n).is_some_and(|(p, v)| b.places[p].variants[v].open))
                .cloned()
                .collect();
        }
        // the focus on the first pick, else on the first card that can be picked
        if let Some((p, _)) = picked.iter().find_map(|n| b.find(n)) {
            b.focus = p + 1;
        } else if let Some(p) = b.places.iter().position(Place::open) {
            b.focus = p + 1;
        }
        if b.places.is_empty() {
            b.focus = 0;
        }
        b
    }

    /// The place and layout of map `name`.
    pub fn find(&self, name: &str) -> Option<(usize, usize)> {
        self.places
            .iter()
            .enumerate()
            .find_map(|(i, p)| p.variants.iter().position(|v| v.map.name == name).map(|j| (i, j)))
    }

    /// The number of cards (the Random card and the places, the hidden ones too).
    pub fn cards(&self) -> usize {
        self.places.len() + 1
    }

    /// Card `k` shows under the filter (the Random card always).
    pub fn shown(&self, k: usize) -> bool {
        match k.checked_sub(1).and_then(|i| self.places.get(i)) {
            None => k == 0,
            Some(p) => self.filter == 0 || self.filters.get(self.filter) == Some(&p.kind),
        }
    }

    /// The cards shown, in the strip's order (the Random card first).
    pub fn shown_cards(&self) -> Vec<usize> {
        (0..self.cards()).filter(|&k| self.shown(k)).collect()
    }

    /// The places shown that can be picked.
    fn open_shown(&self) -> Vec<usize> {
        (0..self.places.len()).filter(|&i| self.shown(i + 1) && self.places[i].open()).collect()
    }

    /// The card `dir` shown cards on from card `k`, round the strip.
    pub fn next(&self, k: usize, dir: i32) -> usize {
        let shown = self.shown_cards();
        let at = shown.iter().position(|&c| c == k).unwrap_or(0) as i32;
        shown[(at + dir).rem_euclid(shown.len() as i32) as usize]
    }

    pub fn card(&self, i: usize) -> Card {
        if i == 0 { Card::Random } else { Card::Place(i - 1) }
    }

    /// The focused place (None: the Random card).
    pub fn place(&self) -> Option<&Place> {
        self.focus.checked_sub(1).and_then(|i| self.places.get(i))
    }

    /// The focus `dir` shown cards on, round the strip.
    pub fn step(&mut self, dir: i32) {
        self.focus = self.next(self.focus, dir);
    }

    /// The filter `dir` words on, round the row; false when it did not change.
    pub fn step_filter(&mut self, dir: i32) -> bool {
        let n = self.filters.len() as i32;
        self.set_filter((self.filter as i32 + dir).rem_euclid(n) as usize)
    }

    /// The filter set to `j` (a click on its word); false when it did not change. A focus the filter hides moves
    /// to the first shown card that can be picked (else the first shown, else the Random card).
    pub fn set_filter(&mut self, j: usize) -> bool {
        if j >= self.filters.len() || j == self.filter {
            return false;
        }
        self.filter = j;
        if !self.shown(self.focus) {
            let first = (0..self.places.len()).find(|&i| self.shown(i + 1));
            self.focus = self.open_shown().first().copied().or(first).map_or(0, |i| i + 1);
        }
        true
    }

    /// The focused card's place among the shown places (0 the Random card) and how many places are shown: the
    /// name block's number.
    pub fn shown_number(&self) -> (usize, usize) {
        let shown = self.shown_cards();
        (shown.iter().position(|&k| k == self.focus).unwrap_or(0), shown.len() - 1)
    }

    /// Every map shown that can be picked, in the caller's order.
    fn open_maps(&self) -> Vec<String> {
        self.order
            .iter()
            .filter(|n| self.find(n).is_some_and(|(p, v)| self.shown(p + 1) && self.places[p].variants[v].open))
            .cloned()
            .collect()
    }

    /// Every map shown that can be picked is picked.
    pub fn all_picked(&self) -> bool {
        let open = self.open_maps();
        !open.is_empty() && open.iter().all(|n| self.picked.contains(n))
    }

    /// The place `i` holds a pick.
    pub fn place_picked(&self, i: usize) -> bool {
        self.places.get(i).is_some_and(|p| p.variants.iter().any(|v| self.picked.contains(&v.map.name)))
    }

    /// A pick on the focused card. One pick: the card's map, or for the Random card one drawn with `draw` (a number
    /// in [0, 1)) among the shown that can be picked. Multi: the card's map ticked or unticked; the Random card
    /// ticks every map shown, or unticks them when every one is ticked (a hidden pick stays).
    pub fn pick(&mut self, draw: f64) -> Picked {
        match (self.card(self.focus), self.multi) {
            (Card::Random, false) => {
                let open = self.open_shown();
                if open.is_empty() {
                    return Picked::None;
                }
                let k = ((draw * open.len() as f64) as usize).min(open.len() - 1);
                Picked::One(self.places[open[k]].variant().map.name.clone())
            }
            (Card::Random, true) => {
                let shown = self.open_maps();
                if self.all_picked() {
                    self.picked.retain(|n| !shown.contains(n));
                } else {
                    self.picked.extend(shown);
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
    fn the_layouts_of_a_stage_are_one_place() {
        let p = group(&maps(), &all);
        let names: Vec<&str> = p.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Sky Arena", "Batcave", "Somewhere"], "in the table's order, an unknown stage after");
        let sky: Vec<(&str, &str)> = p[0].variants.iter().map(|v| (v.map.name.as_str(), v.word.as_str())).collect();
        assert_eq!(
            sky,
            [
                ("MD_Sky", words::LAYOUT_STANDARD),
                ("MD_Small", words::LAYOUT_1V1),
                ("MD_NoPlat", words::LAYOUT_PLATFORMS),
                ("map_custom_rising", "Rising Arena"),
            ],
            "the table's order, the custom layout last under its own name"
        );
        assert_eq!(p[2].variants[0].word, words::LAYOUT_STANDARD, "a stage no row names is a place of its own");
        assert_eq!(p[0].stages().collect::<Vec<_>>(), ["m011_largenoplat", "m011_smallnoplat", "m011", "m011"]);
    }

    #[test]
    fn a_place_opens_on_a_layout_that_can_be_picked() {
        let p = group(&maps(), &|m| m.name != "MD_Sky");
        assert_eq!(p[0].variant().map.name, "MD_Small");
        let none = group(&maps(), &|m| m.name == "MD_Batcave");
        assert!(!none[0].open() && none[1].open());
    }

    #[test]
    fn a_card_per_map_with_its_kind_and_its_stages_weathers() {
        let b = Board::new(&maps(), &[], false, &all);
        let cards: Vec<(&str, &str)> = b.places.iter().map(|p| (p.name.as_str(), p.kind.as_str())).collect();
        assert_eq!(
            cards,
            [
                ("Sky Arena", words::LAYOUT_STANDARD),
                ("Sky Arena (1 vs 1)", words::LAYOUT_1V1),
                ("Sky Arena Platforms", words::LAYOUT_PLATFORMS),
                ("Rising Arena", words::CUSTOM_WORD),
                ("Batcave", words::LAYOUT_STANDARD),
                ("Somewhere", words::LAYOUT_STANDARD),
            ],
            "each stage's layouts side by side, a custom map under Custom"
        );
        assert_eq!(
            b.filters,
            [words::ALL_WORD, words::LAYOUT_STANDARD, words::LAYOUT_1V1, words::LAYOUT_PLATFORMS, words::CUSTOM_WORD],
            "All first, then the kinds the maps have"
        );
        assert_eq!(b.filter, 0, "the screen opens on All");
        assert_eq!(b.shown_cards(), [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(b.places[1].stages().count(), 4, "a weather pick is kept for every layout of the stage");
    }

    #[test]
    fn a_filter_shows_its_kind_and_moves_a_hidden_focus() {
        let mut b = Board::new(&maps(), &[], false, &|m| m.name != "MD_Sky");
        assert_eq!(b.focus, 2, "the focus starts on a map that can be picked");
        assert!(b.set_filter(1));
        assert_eq!(b.shown_cards(), [0, 1, 5, 6], "Standard: the Random card and the standard maps");
        assert_eq!(b.focus, 5, "the focus off a hidden card, onto the first shown that can be picked");
        assert_eq!(b.shown_number(), (2, 3));
        b.step(1);
        assert_eq!(b.focus, 6);
        b.step(1);
        assert_eq!(b.focus, 0, "round the shown cards");
        assert_eq!(b.next(0, -1), 6);
        assert!(!b.set_filter(1), "the same filter again changes nothing");
        assert!(b.step_filter(1));
        assert_eq!(b.shown_cards(), [0, 2]);
        assert!(b.step_filter(-2));
        assert_eq!(b.filter, 0, "back to All");
        assert_eq!(b.shown_cards().len(), 7);
    }

    #[test]
    fn a_single_pick_takes_the_card_shown() {
        let mut b = Board::new(&maps(), &["MD_NoPlat".to_string()], false, &all);
        assert_eq!(b.focus, 3, "the current map in focus");
        assert_eq!(b.pick(0.0), Picked::One("MD_NoPlat".into()));
        b.focus = 0;
        assert_eq!(b.pick(0.99), Picked::One("MD_New".into()), "Random draws a map");
        assert_eq!(b.pick(0.0), Picked::One("MD_Sky".into()));
        b.set_filter(2);
        assert_eq!(b.pick(0.99), Picked::One("MD_Small".into()), "Random draws among the shown");
        let mut shut = Board::new(&maps(), &[], false, &|m| m.name == "MD_Batcave");
        assert_eq!(shut.focus, 5, "the focus starts on a map that can be picked");
        shut.focus = 1;
        assert_eq!(shut.pick(0.0), Picked::None);
        shut.focus = 0;
        assert_eq!(shut.pick(0.7), Picked::One("MD_Batcave".into()), "Random draws only what can be picked");
    }

    #[test]
    fn a_multi_pick_ticks_and_unticks() {
        let mut b = Board::new(&maps(), &["MD_Batcave".into(), "MD_Gone".into()], true, &|m| m.name != "MD_New");
        assert_eq!(b.picks(), ["MD_Batcave"], "a map not offered is not kept");
        assert_eq!(b.focus, 5);
        b.focus = 1;
        assert_eq!(b.pick(0.0), Picked::Changed);
        assert!(b.place_picked(0));
        assert_eq!(b.picks(), ["MD_Batcave", "MD_Sky"], "in the caller's order");
        b.step(1);
        b.pick(0.0);
        assert_eq!(b.picks(), ["MD_Small", "MD_Batcave", "MD_Sky"]);
        b.focus = 6;
        assert_eq!(b.pick(0.0), Picked::None, "a closed map is not ticked");
        b.focus = 0;
        b.pick(0.0);
        assert!(b.all_picked());
        assert_eq!(b.picks().len(), 5, "Random ticks every map that can be picked");
        b.pick(0.0);
        assert!(b.picks().is_empty(), "and unticks them all");
        b.set_filter(2);
        b.pick(0.0);
        assert_eq!(b.picks(), ["MD_Small"], "under a filter Random ticks the shown maps");
        b.set_filter(0);
        b.focus = 1;
        b.pick(0.0);
        b.set_filter(2);
        b.focus = 0;
        b.pick(0.0);
        assert_eq!(b.picks(), ["MD_Sky"], "and unticks them, a hidden pick kept");
    }
}
