//! (the port's own) The stage select screen: the stages offered as a strip of cards over the focused stage drawn live
//! behind the screen (the night until a stage is drawn), its name and layout tiles, and a time of day and
//! weather pick per stage. It stands in for the beta's map picker (UI_LAB_MapSelector) wherever a map is picked: the Lab, a custom
//! game's rotation, Local Play's rotation and a Waves run.
//!
//! The screen is a modal of id "mapSelector" (the beta picker's), made by `open` with a `StageSpec`; it tells its
//! opener `picked_event` (one map), `accepted_event` (a multi pick's maps) and `canceled_event`. Its widgets are made
//! in code (`tree.rs`) on a root canvas `MenuView::create` makes for it; `motion.rs` places them each frame. The screen
//! covers the layers under it (`MenuView::set_covering`): they are neither drawn nor hit while it is up.

mod motion;
pub mod places;
mod strip;
pub(crate) mod tree;
mod window;

use std::any::Any;

use mvs_protocol::weather::{SkyPick, TimePick, Weather};

use self::motion::Motion;
use self::places::{Board, Card, Picked};
use self::tree::{Part, Ui};
use crate::bundle::MapInfo;
use crate::menu::controller::{Controller, Cx, Event, Handler};
use crate::menu::custom_text as words;
use crate::menu::manager::{Manager, Modal};
use crate::menu::scene::{Backdrop, SceneCmd};
use crate::menu::view::MenuView;
use crate::menu::weather::{takes_sky, takes_time};
use crate::menu::widgets::common::ModalBase;
use crate::menu::widgets::controls::bind;
use crate::menu::widgets::controls::interactor::{batch_set_context, set_focused, set_interactable};
use crate::menu::widgets::dialogs::TextInput;
use crate::slate::{Margin, Vis, WidgetId};

/// The screen's class: `MenuView::create` makes its root canvas, no tree of the build's.
pub const CLASS: &str = "StageSelect";
/// The modal's id (the beta picker's).
pub const MODAL_ID: &str = "mapSelector";
/// The owner of the pictures the screen holds.
const PICTURES: &str = "stageselect";
/// Cards per 60 Hz frame at full tilt. The manager sends ten steps for Page Up or Down.
const PAN_STEP: f64 = 0.1;
/// The build's words of UI_LAB_MapSelector's btn_SelectAll and btn_Clear (Game.locres, the empty namespace).
const SELECT_ALL_KEY: &str = "188023A64D6A48130A28E4AF57159F66";
const CLEAR_ALL_KEY: &str = "6CF8199144F2FECED13E0EB0AFE73F81";
/// The Rave's reveal: the sun picked this many times by its cell within `RAVE_CLICKS` s, or landed on by the
/// shoulders (the Time row's page keys) within `RAVE_STEPS` s, on the menu's clock.
const RAVE_PICKS: usize = 3;
const RAVE_CLICKS: f64 = 1.0;
const RAVE_STEPS: f64 = 1.5;
/// While the Rave is not found, a click on the sun steps the time only once no other has followed for this long (s):
/// at once, the second click would be on the next time's icon.
const SUN_WAIT: f64 = 0.4;
/// The menu sound of the reveal.
const RAVE_SOUND: &str = "ui_tutorial_task_complete";

/// What the opener asks of the screen.
#[derive(Clone, Debug, Default)]
pub struct StageSpec {
    /// The maps offered (MapData names), in the opener's order.
    pub maps: Vec<String>,
    /// The maps picked now: the one in focus (a single pick) or those ticked (a multi pick).
    pub picked: Vec<String>,
    /// The maps offered that cannot be picked (beside those the port has no stage for).
    pub closed: Vec<String>,
    /// Several maps are picked (a rotation), given back when the screen closes.
    pub multi: bool,
    /// A lobby's wire limit, independent of how many stages are installed.
    pub max_picks: Option<usize>,
    /// The five-to-eight-player rotation replaces the build's player limits on the cards.
    pub big: bool,
    /// A rotation's accept button, by its word (Start, Confirm): it gives the picks back and Back cancels, picks
    /// or none. None: Back gives the ticked maps back.
    pub accept: Option<&'static str>,
    /// The screen stays up after a pick or an accept: the opener dismisses it.
    pub stay_open: bool,
    /// The line beside the title: the match's rules.
    pub rules: String,
    /// The focused stage is asked drawn live behind the screen.
    pub backdrop: bool,
    /// The time and weather rows show and the pick carries them: where a match takes the pick (the Lab, Local Play,
    /// a custom game). Elsewhere the rows are hidden and every pick is Default.
    pub weather: bool,
}

/// A pick: a map and its stage's time and weather.
#[derive(Clone, Debug)]
pub struct StagePick {
    pub map: MapInfo,
    pub weather: Weather,
}

/// The screen shown as the modal "mapSelector" with `spec` (None: one is up already). The opener adds its handlers to
/// the events of the controller it gets back (`cx.visit::<StageSelect, _>`).
pub fn open(cx: &mut Cx<'_>, spec: StageSpec) -> Option<WidgetId> {
    let w = Manager::show_modal(cx, CLASS, MODAL_ID, "", "")?;
    cx.visit::<StageSelect, _>(w, |s, cx| s.init(cx, spec));
    Some(w)
}

// handler ids: the manager's input, then the interactors' (a base plus the card's, cell's or tab's index)
const H_SWITCH_PAGE: u32 = 1;
const H_SUBMIT2: u32 = 2;
const H_SUBMIT3: u32 = 3;
const H_RESET: u32 = 4;
const H_KEY: u32 = 5;
const H_SCROLL: u32 = 6;
const H_BACK: u32 = 7;
const H_START: u32 = 8;
const H_NAV: u32 = 9;
const H_POST_SHOW: u32 = 10;
const H_SCROLL_H: u32 = 11;
const H_SELECT_ALL: u32 = 12;
const H_SWITCH_ITEM: u32 = 13;
const H_PICK: u32 = 14;
const H_STEP: u32 = 15;
const H_SEARCH: u32 = 20;
const H_FILTER: u32 = 21;
const H_PREVIOUS: u32 = 22;
const H_NEXT: u32 = 23;
const H_TRACK: u32 = 24;
const H_LEAVE_SEARCH: u32 = 25;
const H_CARD_FOCUS: u32 = 0x100;
const H_CARD_CLICK: u32 = 0x200;
const H_WEATHER: u32 = 0x300;
const H_TAB: u32 = 0x400;

#[derive(Debug, Default)]
pub struct StageSelect {
    base: ModalBase,
    pub picked_event: Event<StagePick>,
    pub accepted_event: Event<Vec<StagePick>>,
    pub canceled_event: Event<()>,
    spec: StageSpec,
    board: Option<Board>,
    ui: Option<Ui>,
    search: Option<tree::Search>,
    query: String,
    downloads: bool,
    motion: Option<Motion>,
    /// Moving cards under a stationary pointer must not change the preview.
    last_pointer: Option<[f64; 2]>,
    /// The device whose glyphs show (true: a pad).
    pad: Option<bool>,
    /// The backdrop asked for.
    asked: Option<Backdrop>,
    /// The card and layout the name block shows.
    shown: Option<(usize, usize)>,
    /// Skies taken as not taken by any stage (a test's).
    shut: Vec<SkyPick>,
    root: WidgetId,
    /// The menu's clock: the frames' time summed since the screen opened (s).
    clock: f64,
    /// When the sun was picked by its cell and landed on by the shoulders lately (`clock`), toward the Rave's reveal.
    sun_clicks: Vec<f64>,
    sun_steps: Vec<f64>,
    /// The clicks on the sun that have not stepped the time yet, and when the last came (`clock`).
    sun_held: (i32, f64),
}

impl StageSelect {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<StageSelect>::default()
    }

    /// The screen's state (a test reads it).
    pub fn board(&self) -> Option<&Board> {
        self.board.as_ref()
    }

    /// The widgets a test clicks: the cards' interactors (the Random card first), the time icons' then the weather
    /// icons' (`TimePick::ALL`, `SkyPick::ALL`), the layout tiles', Back's, Select All's and Start's.
    pub fn interactors(&self) -> Option<StageInteractors> {
        let ui = self.ui.as_ref()?;
        Some(StageInteractors {
            cards: ui.cards.iter().map(|c| c.interactor).collect(),
            weathers: ui.cells.iter().map(|c| c.interactor).collect(),
            tabs: ui.tabs.iter().map(|t| t.interactor).collect(),
            back: ui.back,
            select_all: ui.select_all,
            start: ui.start,
        })
    }

    /// Skies drawn as no stage's (for a test of the disabled look).
    pub fn shut_skies(&mut self, cx: &mut Cx<'_>, shut: &[SkyPick]) {
        self.shut = shut.to_vec();
        self.refresh(cx);
    }

    /// A room's seats can change while its leader edits the rotation.
    pub(crate) fn set_skipped(&mut self, cx: &mut Cx<'_>, skipped: std::collections::BTreeMap<String, String>) {
        if let Some(b) = self.board.as_mut()
            && b.skipped != skipped
        {
            b.skipped = skipped;
            self.refresh(cx);
        }
    }

    /// The screen made for the caller's spec.
    fn init(&mut self, cx: &mut Cx<'_>, spec: StageSpec) {
        let maps: Vec<MapInfo> = spec.maps.iter().filter_map(|n| cx.view.map(n)).collect();
        let closed: indexmap::IndexSet<_> = spec.closed.iter().collect();
        // Deviation: as the beta picker's port, a map whose level the port has no stage for cannot be picked.
        let open = move |m: &MapInfo| m.stage.is_some() && !closed.contains(&m.name);
        let mut board = Board::new(&maps, &spec.picked, spec.multi, &open);
        board.max_picks = spec.max_picks;
        let bundle = cx.view.bundle.clone();
        let mut textures = vec![(String::new(), [0.0, 0.0])];
        for p in board.places.iter().take(window::SLOTS - 1) {
            let tex = p.variant().map.data.texture.clone();
            let size = bundle.textures.get(&tex).map_or([0.0, 0.0], |t| [f64::from(t.w), f64::from(t.h)]);
            textures.push((tex, size));
        }
        let mut held: Vec<String> = Vec::new();
        held.extend(TimePick::ALL.iter().map(|&p| crate::menu::weather::time_icon(p).to_string()));
        held.extend(SkyPick::ALL.iter().map(|&p| crate::menu::weather::sky_icon(p).to_string()));
        held.push("halftone_jagged".to_string());
        held.push(crate::menu::weather::RAMP.to_string());
        cx.view.hold_pictures(PICTURES, held.iter().map(String::as_str));
        let tabs = board.places.iter().map(|p| p.variants.len()).max().unwrap_or(1);
        let content = tree::panel(cx, "CanvasPanel", "StageSelectContent");
        {
            let x = cx.view.tree_mut().widget_mut(content);
            x.anchors = [0.0, 0.0, 1.0, 1.0];
            x.offsets = Margin::default();
            x.h_align = crate::slate::HAlign::Fill;
            x.v_align = crate::slate::VAlign::Fill;
        }
        let mut ui = tree::build(cx, content, &textures, tabs, spec.multi, spec.accept.filter(|_| spec.multi));
        let me = cx.w;
        if maps.iter().any(|m| m.name.starts_with(mvs_stage::package::MAP_PREFIX)) {
            let search = tree::search(cx, content, &mut ui.glyphs);
            cx.visit::<TextInput, _>(search.input, |input, _| {
                input.on_text_changed.add(Handler { owner: me, id: H_SEARCH });
                input.on_escape.add(Handler { owner: me, id: H_LEAVE_SEARCH });
            });
            bind(cx, search.toggle, |s| &mut s.on_click, H_FILTER);
            self.search = Some(search);
        }
        MenuView::add_child(cx, self.root, content, None);
        bind(cx, ui.strip.arrows[0].interactor, |s| &mut s.on_click, H_PREVIOUS);
        bind(cx, ui.strip.arrows[1].interactor, |s| &mut s.on_click, H_NEXT);
        bind(cx, ui.strip.track, |s| &mut s.on_click, H_TRACK);
        for (k, c) in ui.cards.iter().enumerate() {
            bind(cx, c.interactor, |s| &mut s.on_focus, H_CARD_FOCUS + k as u32);
            bind(cx, c.interactor, |s| &mut s.on_click, H_CARD_CLICK + k as u32);
        }
        for (k, c) in ui.cells.iter().enumerate() {
            bind(cx, c.interactor, |s| &mut s.on_click, H_WEATHER + k as u32);
        }
        for (k, t) in ui.tabs.iter().enumerate() {
            bind(cx, t.interactor, |s| &mut s.on_click, H_TAB + k as u32);
        }
        for (k, i) in ui.steps.iter().enumerate() {
            bind(cx, *i, |s| &mut s.on_click, H_STEP + k as u32);
        }
        bind(cx, ui.footer_back, |s| &mut s.on_click, H_BACK);
        bind(cx, ui.pick, |s| &mut s.on_click, H_PICK);
        bind(cx, ui.back, |s| &mut s.on_click, H_BACK);
        bind(cx, ui.select_all, |s| &mut s.on_click, H_SELECT_ALL);
        bind(cx, ui.start, |s| &mut s.on_click, H_START);
        // (the screen covers the layers under it: the opener's and the menus' screens are neither drawn nor hit)
        cx.view.set_covering(me, true);
        self.motion = Some(Motion::new());
        self.spec = spec;
        self.board = Some(board);
        self.ui = Some(ui);
        if let Some(ui) = &self.ui {
            cx.view.tree_mut().widget_mut(ui.rules).text = self.spec.rules.clone();
            let bar = if self.spec.rules.is_empty() { Vis::Collapsed } else { Vis::HitTestInvisible };
            cx.view.tree_mut().widget_mut(ui.rules_bar).vis = bar;
        }
        self.refresh(cx);
        self.frame(cx);
    }

    /// The pick a stage's time and weather show: the one kept for it, each part Default where the stage does not
    /// take it.
    fn weather_of(&self, cx: &Cx<'_>, stage: &str) -> Weather {
        if !self.spec.weather {
            return Weather::DEFAULT;
        }
        let w = cx.prefs.weather.of(stage);
        Weather::new(
            if takes_time(stage, w.time) { w.time } else { TimePick::Default },
            if self.takes_sky(stage, w.sky) { w.sky } else { SkyPick::Default },
        )
    }

    /// Whether the Time row shows the Rave cell: once it is found, or while the stage's kept pick is Rave (an older
    /// settings file's, a copied one's).
    fn rave_shown(&self, cx: &Cx<'_>, stage: Option<&str>) -> bool {
        mvs_protocol::weather::RAVE_OPEN && cx.prefs.weather.rave_found
            || stage.is_some_and(|s| self.weather_of(cx, s).time == TimePick::Rave)
    }

    fn takes_sky(&self, stage: &str, p: SkyPick) -> bool {
        takes_sky(stage, p) && (matches!(p, SkyPick::Default | SkyPick::Clear) || !self.shut.contains(&p))
    }

    /// Whether the focused place's map has a sky of its own (Frostfall's snow): its Weather row shows Default and
    /// Clear apart. Every beta stage's own sky is clear, so the row shows the one as Clear.
    fn own_sky(&self) -> bool {
        let own = self.board.as_ref().and_then(Board::place).map(|p| p.variant().map.data.own_weather);
        own.is_some_and(|w| w.sky != SkyPick::Default)
    }

    /// The pick the Weather row shows on: Default as Clear on a map of no sky of its own.
    fn shown_sky(&self, p: SkyPick) -> SkyPick {
        if p == SkyPick::Default && !self.own_sky() { SkyPick::Clear } else { p }
    }

    /// The focused place's stage key (None: the Random card).
    fn focused_stage(&self) -> Option<String> {
        self.board.as_ref()?.place().map(|p| p.variant().stage.clone())
    }

    /// The part `part`'s pick `k` (its index in `TimePick::ALL` or `SkyPick::ALL`) kept for every layout of the
    /// focused place, the other part as it is (the program saves the settings it holds). Clear on a map of no sky
    /// of its own is kept as Default (the same look there), so the stage's other maps keep their own sky.
    fn set_pick(&mut self, cx: &mut Cx<'_>, part: Part, k: usize) {
        if !self.spec.weather {
            return;
        }
        let Some(p) = self.board.as_ref().and_then(Board::place) else { return };
        let stage = p.variant().stage.clone();
        let stages: Vec<String> = p.stages().map(str::to_string).collect();
        let mut w = self.weather_of(cx, &stage);
        match part {
            Part::Time => {
                let Some(&t) = TimePick::ALL.get(k).filter(|&&t| takes_time(&stage, t)) else { return };
                w.time = t;
            }
            Part::Sky => {
                let Some(&s) = SkyPick::ALL.get(k).filter(|&&s| self.takes_sky(&stage, s)) else { return };
                w.sky = if s == SkyPick::Clear && !self.own_sky() { SkyPick::Default } else { s };
            }
        }
        for s in &stages {
            cx.prefs.weather.set(s, w);
        }
        self.refresh(cx);
    }

    /// The part `part`'s pick `dir` icons on round its row, past those the stage does not take (and the Weather
    /// row's Default and the Time row's Rave where they are not shown). Gives the pick stepped to.
    fn step_pick(&mut self, cx: &mut Cx<'_>, part: Part, dir: i32) -> Option<usize> {
        if !self.spec.weather {
            return None;
        }
        let stage = self.focused_stage()?;
        let now = self.weather_of(cx, &stage);
        let own_sky = self.own_sky();
        let rave = self.rave_shown(cx, Some(&stage));
        let (at, n) = match part {
            Part::Time => (TimePick::ALL.iter().position(|&t| t == now.time), TimePick::ALL.len()),
            Part::Sky => (SkyPick::ALL.iter().position(|&s| s == self.shown_sky(now.sky)), SkyPick::ALL.len()),
        };
        let (at, n) = (at.unwrap_or(0) as i32, n as i32);
        for k in 1..n {
            let j = (at + dir * k).rem_euclid(n) as usize;
            let open = match part {
                Part::Time => takes_time(&stage, TimePick::ALL[j]) && (rave || TimePick::ALL[j] != TimePick::Rave),
                Part::Sky => {
                    self.takes_sky(&stage, SkyPick::ALL[j]) && (own_sky || SkyPick::ALL[j] != SkyPick::Default)
                }
            };
            if open {
                cx.post("ui_menu_hover_generic");
                self.set_pick(cx, part, j);
                return Some(j);
            }
        }
        None
    }

    /// The sun picked (`click`: by its cell; else landed on by the shoulders): the third within the reveal's time
    /// reveals the Rave, until it is found.
    fn count_sun(&mut self, cx: &mut Cx<'_>, click: bool) {
        if !mvs_protocol::weather::RAVE_OPEN || cx.prefs.weather.rave_found {
            return;
        }
        let (list, within) =
            if click { (&mut self.sun_clicks, RAVE_CLICKS) } else { (&mut self.sun_steps, RAVE_STEPS) };
        let now = self.clock;
        list.push(now);
        list.retain(|&t| now - t <= within);
        if list.len() >= RAVE_PICKS {
            self.sun_clicks.clear();
            self.sun_steps.clear();
            self.reveal(cx);
        }
    }

    /// The time steps on for each click held on the sun (`SUN_WAIT`), which then counts no more toward the reveal.
    fn settle_sun(&mut self, cx: &mut Cx<'_>) {
        if self.sun_held.0 == 0 {
            return;
        }
        self.sun_clicks.clear();
        for _ in 0..std::mem::take(&mut self.sun_held).0 {
            self.step_pick(cx, Part::Time, 1);
        }
    }

    /// The Rave found: kept found in the settings (the program saves the settings it holds), a sound, the screen's
    /// banner (under the pick rows, so the cell's pop shows), its cell popping in, and Rave picked for the focused
    /// stage's layouts (the backdrop follows the pick).
    fn reveal(&mut self, cx: &mut Cx<'_>) {
        self.sun_held = (0, 0.0);
        cx.prefs.weather.rave_found = true;
        cx.post(RAVE_SOUND);
        let now = cx.now();
        if let Some(m) = self.motion.as_mut() {
            m.pop(now);
        }
        let k = TimePick::ALL.iter().position(|&t| t == TimePick::Rave).unwrap_or_default();
        self.set_pick(cx, Part::Time, k);
    }

    /// Moving within a card after a wheel step resumes previews even if the interactor
    /// already gained focus as the card passed under the pointer.
    fn follow_pointer(&mut self, cx: &mut Cx<'_>) {
        let pointer = cx.view.pointer();
        if self.last_pointer == pointer {
            return;
        }
        self.last_pointer = pointer;
        let (Some(ui), Some(m)) = (&self.ui, &self.motion) else { return };
        if !cx.view.manager.cursor_mode[0] || m.strip.dragging() {
            return;
        }
        let hovered = |c: &tree::CardParts| cx.view.manager.interactor(c.interactor).is_some_and(|s| s.hovered);
        if let Some(slot) = ui.cards.iter().position(hovered)
            && Manager::is_in_current_context(cx, ui.cards[slot].interactor, false, 0)
            && let Some(k) = m.window.card(slot)
        {
            self.on_card_focus(cx, k);
        }
    }

    fn on_card_focus(&mut self, cx: &mut Cx<'_>, k: usize) {
        if self.board.as_ref().is_none_or(|b| b.focus == k) {
            return;
        }
        self.settle_sun(cx);
        let Some(b) = self.board.as_mut() else { return };
        b.focus = k;
        self.sun_clicks.clear();
        self.sun_steps.clear();
        self.refresh(cx);
    }

    /// A pick on the focused card.
    fn pick(&mut self, cx: &mut Cx<'_>) {
        self.settle_sun(cx);
        let draw = cx.view.manager.random();
        let Some(b) = self.board.as_mut() else { return };
        let old = b.max_picks.map(|_| b.picked.clone());
        match b.pick(draw) {
            Picked::None => {}
            Picked::Changed if b.max_picks.is_some_and(|max| b.picked.len() > max) => {
                b.picked = old.unwrap_or_default();
                Self::limit_notice(cx);
            }
            Picked::Changed => self.refresh(cx),
            Picked::One(name) => {
                let Some(p) = self.pick_of(cx, &name) else { return };
                cx.emit(self, |c| &c.picked_event, &p);
                if !self.spec.stay_open {
                    self.dismiss(cx, false);
                }
            }
        }
    }

    fn pick_of(&self, cx: &Cx<'_>, name: &str) -> Option<StagePick> {
        let map = cx.view.map(name)?;
        let weather = self.weather_of(cx, &places::weather_key(&map));
        Some(StagePick { map, weather })
    }

    fn filter(&mut self, cx: &mut Cx<'_>) {
        let Some(b) = self.board.as_mut() else { return };
        let query = self.query.trim().to_lowercase();
        let maps: Vec<_> = self
            .spec
            .maps
            .iter()
            .filter_map(|n| cx.view.map(n))
            .filter(|m| {
                let external = m.name.starts_with(mvs_stage::package::MAP_PREFIX);
                (!self.downloads || external)
                    && (query.is_empty()
                        || m.data.display_name.to_lowercase().contains(&query)
                        || m.name.contains(&query)
                        || mvs_stage::package::find(&m.name).is_some_and(|p| p.author.to_lowercase().contains(&query)))
            })
            .collect();
        let closed: indexmap::IndexSet<_> = self.spec.closed.iter().collect();
        b.filter(&maps, &|m| m.stage.is_some() && !closed.contains(&m.name));
        self.shown = None;
        if let Some(m) = self.motion.as_mut() {
            m.strip = strip::Strip::new();
        }
        self.refresh(cx);
        self.frame(cx);
    }

    /// A rotation's ticked maps.
    fn picks(&self, cx: &Cx<'_>) -> Vec<StagePick> {
        match (&self.board, self.spec.multi) {
            (Some(b), true) => b.picks().iter().filter_map(|n| self.pick_of(cx, n)).collect(),
            _ => Vec::new(),
        }
    }

    /// Back: the screen closes; a rotation's picks are given back (none ticked: the rotation stays as it was, a
    /// cancel). Where the accept button gives them back, Back is a cancel with picks too.
    fn back(&mut self, cx: &mut Cx<'_>) {
        self.settle_sun(cx);
        let picks = if self.spec.accept.is_some() { Vec::new() } else { self.picks(cx) };
        if picks.is_empty() {
            self.dismiss(cx, true);
            return;
        }
        cx.emit(self, |c| &c.accepted_event, &picks);
        self.dismiss(cx, false);
    }

    /// The accept button (Start, Confirm): the ticked maps given back to the opener (none ticked: nothing).
    fn start(&mut self, cx: &mut Cx<'_>) {
        if self.spec.accept.is_none() || cx.view.manager.is_transitioning() {
            return;
        }
        self.settle_sun(cx);
        let picks = self.picks(cx);
        if picks.is_empty() {
            return;
        }
        cx.post("ui_menu_confirm");
        cx.emit(self, |c| &c.accepted_event, &picks);
        if !self.spec.stay_open {
            self.dismiss(cx, false);
        }
    }

    /// Select All or Clear All for the current search.
    fn select_all(&mut self, cx: &mut Cx<'_>) {
        let Some(b) = self.board.as_mut().filter(|b| b.multi) else { return };
        let old = b.max_picks.map(|_| b.picked.clone());
        let changed = if b.offers_clear() { b.clear_all() } else { b.select_all() };
        if b.max_picks.is_some_and(|max| b.picked.len() > max) {
            b.picked = old.unwrap_or_default();
            return Self::limit_notice(cx);
        }
        if changed {
            cx.post("ui_menu_confirm");
            self.refresh(cx);
        }
    }

    fn limit_notice(cx: &mut Cx<'_>) {
        Manager::show_notification(
            cx,
            crate::menu::manager::NotificationParams { title: words::STAGE_LIMIT.to_owned(), ..Default::default() },
        );
    }

    fn dismiss(&mut self, cx: &mut Cx<'_>, canceling: bool) {
        let id = self.base.modal_id.clone();
        Manager::dismiss_modal(cx, &id);
        if canceling {
            cx.emit(self, |c| &c.canceled_event, &());
        }
    }

    /// The widgets' words, marks and states for the board as it is.
    fn refresh(&mut self, cx: &mut Cx<'_>) {
        let (Some(b), Some(ui)) = (self.board.as_ref(), self.ui.as_ref()) else { return };
        let now = cx.now();
        let place = b.place().cloned();
        let card = (b.focus, place.as_ref().map_or(0, |p| p.current));
        let changed = self.shown != Some(card);
        // the name block
        let t = cx.view.tree_mut();
        if let Some(s) = &self.search {
            t.widget_mut(s.hint).vis = if self.query.is_empty() { Vis::HitTestInvisible } else { Vis::Collapsed };
            t.widget_mut(s.label).text = if self.downloads { words::STAGE_ALL } else { words::STAGE_DOWNLOADS }.into();
            if b.multi {
                t.widget_mut(s.count).text = words::stage_pick_count(b.picked.len());
            }
        }
        match &place {
            Some(p) => {
                let (at, of) = words::stage_number(b.focus, b.places.len());
                t.widget_mut(ui.number).text = at;
                let problem = b.skipped.get(&p.variant().map.name);
                let label = t.widget_mut(ui.number_of);
                label.text = if let Some(why) = problem { format!("{of}  ·  {why}") } else { of };
                label.color = tree::col(if problem.is_some() { tree::ORANGE } else { tree::WHITE });
                let long = p.name.chars().count() > 16;
                let x = t.widget_mut(ui.name);
                x.text = p.name.clone();
                x.font_size = tree::pt(if long { tree::NAME_LONG } else { tree::NAME });
                let author = mvs_stage::package::find(&p.variant().map.name)
                    .filter(|pkg| !pkg.included())
                    .map(|pkg| pkg.author.as_str())
                    .unwrap_or_default();
                t.widget_mut(ui.meta).vis = if author.is_empty() { Vis::Collapsed } else { Vis::HitTestInvisible };
                t.widget_mut(ui.meta).text = author.chars().take(40).collect();
                let shown = &p.variant().map.data;
                let custom = shown.custom && shown.variant.is_none();
                t.widget_mut(ui.custom_mark).vis = if custom { Vis::HitTestInvisible } else { Vis::Collapsed };
            }
            None => {
                t.widget_mut(ui.number).text = words::RANDOM_WORD.to_string();
                t.widget_mut(ui.number_of).color = tree::col(tree::WHITE);
                t.widget_mut(ui.number_of).text = format!("/ {:02}", b.places.len());
                let x = t.widget_mut(ui.name);
                x.text = if b.places.is_empty() { words::STAGE_NO_RESULTS } else { words::RANDOM_WORD }.into();
                x.font_size = tree::pt(tree::NAME);
                let meta = if b.multi { words::RANDOM_META_MULTI } else { words::RANDOM_META };
                let x = t.widget_mut(ui.meta);
                x.text = meta.to_string();
                x.vis = if b.places.is_empty() { Vis::Collapsed } else { Vis::HitTestInvisible };
                t.widget_mut(ui.custom_mark).vis = Vis::Collapsed;
            }
        }
        // the layouts: a tile per layout of a place that has more than one, its picture over its name; the one on
        // show framed in orange and checked (a rotation: each picked one checked)
        let variants = place.as_ref().map_or(&[][..], |p| &p.variants[..]);
        let many = variants.len() > 1;
        // (hidden, not collapsed, with its first tile kept: the row holds its height so the name stays put)
        t.widget_mut(ui.tabs_row).vis = if many { Vis::SelfHitTestInvisible } else { Vis::Hidden };
        let mut tab_open = Vec::new();
        for (j, tab) in ui.tabs.iter().enumerate() {
            let Some(v) = variants.get(j).filter(|_| many) else {
                t.widget_mut(tab.root).vis = if j == 0 { Vis::Hidden } else { Vis::Collapsed };
                if j == 0 {
                    // (a word, so the name line under the tile is measured)
                    t.widget_mut(tab.text).text = words::LAYOUT_STANDARD.to_string();
                }
                tab_open.push((tab.interactor, false));
                continue;
            };
            let current = place.as_ref().is_some_and(|p| p.current == j);
            t.widget_mut(tab.root).vis = Vis::SelfHitTestInvisible;
            let label = t.widget_mut(tab.text);
            label.text = v.word.clone();
            label.font_size = tree::pt(tree::EM * if v.word.len() > 12 { 0.68 } else { 0.84 });
            t.widget_mut(tab.picture).tex = Some(v.map.data.texture.clone());
            t.widget_mut(tab.frame).color =
                if current { tree::col(tree::ORANGE) } else { tree::alpha(tree::col(tree::WHITE), 0.28) };
            t.widget_mut(tab.lock).vis = if v.open { Vis::Collapsed } else { Vis::HitTestInvisible };
            t.widget_mut(tab.picture).opacity = if !v.open || b.skipped.contains_key(&v.map.name) {
                0.25
            } else if current {
                1.0
            } else {
                0.76
            };
            t.widget_mut(tab.text).opacity = if v.open { 1.0 } else { 0.6 };
            let ticked = if b.multi { b.picked.contains(&v.map.name) } else { current };
            t.widget_mut(tab.tick).vis = if ticked { Vis::HitTestInvisible } else { Vis::Collapsed };
            // (the one on show takes a click too, to no effect: a second press of a pad's A over it must not fall
            // to the card and load the map)
            tab_open.push((tab.interactor, true));
        }
        for (i, on) in tab_open {
            set_interactable(cx, i, on);
        }
        // Only the active icon sits between the two step keys.
        let stage = place.as_ref().map(|p| p.variant().stage.clone());
        let pick = stage.as_deref().map_or(Weather::DEFAULT, |s| self.weather_of(cx, s));
        let sky = self.shown_sky(pick.sky);
        let time_k = TimePick::ALL.iter().position(|&t| t == pick.time).unwrap_or(0);
        let sky_k = SkyPick::ALL.iter().position(|&s| s == sky).unwrap_or(0);
        let t = cx.view.tree_mut();
        let show = self.spec.weather && stage.is_some();
        t.widget_mut(ui.weather_row).vis = if show { Vis::SelfHitTestInvisible } else { Vis::Collapsed };
        t.widget_mut(ui.time_name).text = words::TIMES[time_k].to_string();
        t.widget_mut(ui.sky_name).text = words::SKIES[sky_k].to_string();
        for c in &ui.cells {
            let on = show && c.k == if c.part == Part::Time { time_k } else { sky_k };
            cx.view.tree_mut().widget_mut(c.root).vis = if on { Vis::SelfHitTestInvisible } else { Vis::Collapsed };
            set_interactable(cx, c.interactor, on);
        }
        let key = if b.offers_clear() { CLEAR_ALL_KEY } else { SELECT_ALL_KEY };
        let all = cx.view.text.get("", key).unwrap_or_default().to_string();
        cx.view.tree_mut().widget_mut(ui.select_all_text).text = all;
        // the accept button, dim until a stage is picked
        let any = !b.picked.is_empty();
        set_interactable(cx, ui.start, any);
        if let Some(spot) = cx.view.tree().widget(ui.start).parent {
            cx.view.tree_mut().widget_mut(spot).opacity = if any { 1.0 } else { 0.45 };
        }
        let layout_hint = if many { 1.0 } else { 0.35 };
        cx.view.tree_mut().widget_mut(ui.layout_hint).opacity = layout_hint;
        // the name block's entry
        if let Some(m) = self.motion.as_mut()
            && changed
            && self.shown.is_some()
        {
            m.enter(now);
        }
        if changed && let Some(m) = self.motion.as_mut() {
            m.window.invalidate();
        }
        self.shown = Some(card);
    }

    /// The frame's motion and the backdrop asked once the focus rests.
    fn frame(&mut self, cx: &mut Cx<'_>) {
        let now = cx.now();
        let pad = cx.view.manager.last_interaction_type[0] == 0;
        if let Some(ui) = &self.ui
            && self.pad != Some(pad)
        {
            self.pad = Some(pad);
            let glyphs = ui.glyphs.clone();
            for g in &glyphs {
                if let Some(icon) = cx.view.input_icon(g.pad_key).map(str::to_string) {
                    cx.view.load_texture(&icon);
                }
            }
            tree::show_glyphs(cx, &glyphs, pad);
        }
        // (asked at once: the program's switch waits for the focus to rest before it loads)
        if self.spec.backdrop {
            let want = self.board.as_ref().and_then(Board::place).map(|p| {
                let v = p.variant();
                Backdrop { map: v.map.name.clone(), weather: self.weather_of(cx, &v.stage) }
            });
            if want != self.asked {
                cx.scene(SceneCmd::Backdrop(want.clone()));
                self.asked = want;
            }
        }
        // the live stage: the one asked, or the last one while the next loads (never a still picture)
        let live = self.asked.is_some() && cx.view.backdrop.drawing;
        let (Some(b), Some(ui), Some(m)) = (self.board.as_ref(), self.ui.as_mut(), self.motion.as_mut()) else {
            return;
        };
        m.live(live, now);
        m.place(cx, ui, b, now);
    }

    fn update_context(&mut self, cx: &mut Cx<'_>, ctx: &str) {
        self.base.context = ctx.to_string();
        let Some(ui) = &self.ui else { return };
        let mut list: Vec<WidgetId> = ui.cards.iter().map(|c| c.interactor).collect();
        list.extend(ui.cells.iter().map(|c| c.interactor));
        list.extend(ui.tabs.iter().map(|t| t.interactor));
        list.extend(ui.steps);
        list.extend(ui.strip.arrows.iter().map(|a| a.interactor));
        list.push(ui.strip.track);
        list.extend([ui.back, ui.footer_back, ui.pick, ui.select_all, ui.start]);
        if let Some(s) = &self.search {
            list.extend([s.toggle, TextInput::interactor(cx, s.input)]);
        }
        batch_set_context(cx, &list, ctx);
        let me = cx.w;
        cx.view.manager.navigation_start.insert(ctx.to_string(), Handler { owner: me, id: H_NAV });
    }
}

/// The screen's interactors, for a test.
#[derive(Clone, Debug)]
pub struct StageInteractors {
    pub cards: Vec<WidgetId>,
    pub weathers: Vec<WidgetId>,
    pub tabs: Vec<WidgetId>,
    pub back: WidgetId,
    /// A rotation's Select All button.
    pub select_all: WidgetId,
    /// A rotation's accept button (Start, Confirm).
    pub start: WidgetId,
}

impl Modal for StageSelect {
    fn pre_show(&mut self, cx: &mut Cx<'_>, id: &str) {
        self.base.pre_show(cx, id);
    }

    fn post_show(&mut self, cx: &mut Cx<'_>, _instructions: &str, _extra_data: &str) {
        // (once `init` has run: the opener calls it after the show)
        let me = cx.w;
        cx.view.delay(0.0, Handler { owner: me, id: H_POST_SHOW });
    }

    fn pre_dismiss(&mut self, cx: &mut Cx<'_>) {
        self.base.pre_dismiss(cx);
    }

    fn post_dismiss(&mut self, cx: &mut Cx<'_>) {
        self.base.post_dismiss(cx);
    }

    fn request_dismiss(&mut self, cx: &mut Cx<'_>, _reason: &str, from_cancel: bool) {
        if from_cancel {
            self.back(cx);
        } else {
            self.dismiss(cx, false);
        }
    }

    fn get_modal_context(&self) -> String {
        self.base.context.clone()
    }
}

impl Controller for StageSelect {
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        self.root = cx.w;
        let me = cx.w;
        let m = &mut cx.view.manager;
        m.on_request_switch_page.add(Handler { owner: me, id: H_SWITCH_PAGE });
        m.on_request_switch_item.add(Handler { owner: me, id: H_SWITCH_ITEM });
        m.on_submit2.add(Handler { owner: me, id: H_SUBMIT2 });
        m.on_submit3.add(Handler { owner: me, id: H_SUBMIT3 });
        m.on_reset_key.add(Handler { owner: me, id: H_RESET });
        m.on_key_input.add(Handler { owner: me, id: H_KEY });
        m.on_scroll.add(Handler { owner: me, id: H_SCROLL });
        m.on_scroll_horizontal.add(Handler { owner: me, id: H_SCROLL_H });
    }

    /// A notch moves one card. Keep fractional input from high-resolution wheels.
    fn wheel(&mut self, _cx: &mut Cx<'_>, notches: f64) -> bool {
        let Some(m) = self.motion.as_mut() else { return false };
        m.strip.pan(-notches);
        true
    }

    fn destruct(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        let m = &mut cx.view.manager;
        m.on_request_switch_page.remove_owner(me);
        m.on_request_switch_item.remove_owner(me);
        m.on_submit2.remove_owner(me);
        m.on_submit3.remove_owner(me);
        m.on_reset_key.remove_owner(me);
        m.on_key_input.remove_owner(me);
        m.on_scroll.remove_owner(me);
        m.on_scroll_horizontal.remove_owner(me);
        let ctx = self.base.context.clone();
        if m.navigation_start.get(&ctx).is_some_and(|h| h.owner == me) {
            m.navigation_start.remove(&ctx);
        }
        cx.view.release_pictures(PICTURES);
        cx.view.release_pictures(window::PICTURES);
        cx.view.set_covering(me, false);
        // (a close of its own, apart from the Random card's None: the Lab resumes on it)
        if self.spec.backdrop {
            cx.scene(SceneCmd::BackdropClosed);
            self.asked = None;
        }
    }

    fn tick(&mut self, cx: &mut Cx<'_>, dt: f64) {
        self.follow_pointer(cx);
        self.clock += dt;
        if self.sun_held.0 > 0 && self.clock - self.sun_held.1 > SUN_WAIT {
            self.settle_sun(cx);
        }
        self.frame(cx);
    }

    fn resume(&mut self, cx: &mut Cx<'_>, id: u32) {
        if id == H_POST_SHOW {
            let ctx = cx.view.manager.new_guid();
            self.update_context(cx, &ctx);
            if let Some(i) = self.navigation_start(cx, H_NAV) {
                set_focused(cx, i, false);
            }
        }
    }

    fn navigation_start(&mut self, _cx: &mut Cx<'_>, _id: u32) -> Option<WidgetId> {
        let k = self.board.as_ref()?.focus;
        self.motion.as_ref()?.window.interactor(self.ui.as_ref()?, k)
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        if self.board.is_none() || !cx.view.visible_in_hierarchy(cx.w) {
            return;
        }
        match id {
            // the time on the page keys (Q / E, the shoulders), the weather on the item keys (H / J, the triggers)
            H_SWITCH_PAGE | H_SWITCH_ITEM => {
                if let Some(&(_, dir)) = arg.downcast_ref::<(i32, i32)>() {
                    let part = if id == H_SWITCH_PAGE { Part::Time } else { Part::Sky };
                    let to = self.step_pick(cx, part, dir.signum());
                    if part == Part::Time && to.is_some_and(|j| TimePick::ALL[j] == TimePick::Day) {
                        self.count_sun(cx, false);
                    }
                }
            }
            H_SUBMIT2 => {
                if self.board.as_mut().is_some_and(|b| b.step_layout(1)) {
                    cx.post("ui_menu_hover_generic");
                    self.refresh(cx);
                }
            }
            H_RESET => self.select_all(cx),
            H_SELECT_ALL => self.select_all(cx),
            H_SEARCH => {
                if let Some(q) = arg.downcast_ref::<String>() {
                    self.query.clone_from(q);
                    self.filter(cx);
                }
            }
            H_LEAVE_SEARCH => {
                // The filter is live. Leave it in place even during the opening key's debounce.
                cx.view.manager.text_entry_mode = false;
                MenuView::clear_keyboard_focus(cx, 2, false);
            }
            H_FILTER => {
                self.downloads = !self.downloads;
                self.filter(cx);
            }
            H_KEY => {
                let Some((p, key)) = arg.downcast_ref::<(i32, String)>() else { return };
                if cx.view.manager.text_entry_mode {
                    return;
                }
                match key.as_str() {
                    "X" | "Gamepad_FaceButton_Left" if self.search.is_some() => {
                        self.downloads = !self.downloads;
                        self.filter(cx);
                    }
                    "F" => self.select_all(cx),
                    "V" | "Gamepad_Special_Right" => self.start(cx),
                    // The manager navigates or submits after this event. Start from the
                    // highlighted card even if the pointer last hovered another control.
                    "SpaceBar"
                    | "Enter"
                    | "C"
                    | "Gamepad_FaceButton_Bottom"
                    | "A"
                    | "Left"
                    | "Gamepad_DPad_Left"
                    | "D"
                    | "Right"
                    | "Gamepad_DPad_Right"
                        if *p == 0 =>
                    {
                        // (what the stick points at takes its own click: a layout's tile, a step key)
                        let clicks = matches!(key.as_str(), "SpaceBar" | "Enter" | "C" | "Gamepad_FaceButton_Bottom");
                        if clicks && cx.view.manager.stick_target().is_some() {
                            return;
                        }
                        // A direction reveals its destination in H_CARD_FOCUS. Revealing the old
                        // card first would undo a wheel step when the destination is already visible.
                        if clicks && let (Some(m), Some(b)) = (&mut self.motion, &self.board) {
                            m.strip.reveal(b.focus);
                        }
                        if let Some(i) = self.navigation_start(cx, H_NAV)
                            && Manager::is_in_current_context(cx, i, false, 0)
                            && cx.view.manager.get_currently_focused(0) != Some(i)
                        {
                            Manager::set_focused(cx, i);
                        }
                    }
                    _ => {}
                }
            }
            H_PREVIOUS | H_NEXT => {
                if let Some(m) = &mut self.motion {
                    m.strip.page(if id == H_NEXT { 1.0 } else { -1.0 });
                }
            }
            H_TRACK => {
                if let (Some(m), Some(ui)) = (&mut self.motion, &self.ui) {
                    m.strip.grab(cx, &ui.strip);
                }
            }
            // Right stick and Page Up / Down pan without moving the highlight.
            H_SCROLL | H_SCROLL_H => {
                if let Some(&(_, _, amount)) = arg.downcast_ref::<(i32, i32, f64)>()
                    && let Some(m) = self.motion.as_mut()
                {
                    let by = if id == H_SCROLL { -amount } else { amount };
                    m.strip.pan(by * PAN_STEP);
                }
            }
            H_PICK => self.pick(cx),
            H_BACK => self.back(cx),
            H_START => self.start(cx),
            _ if (H_CARD_FOCUS..H_CARD_FOCUS + 0x100).contains(&id) => {
                if !cx.view.manager.cursor_mode[0]
                    && let Some(m) = &mut self.motion
                    && let Some(k) = m.window.card((id - H_CARD_FOCUS) as usize)
                {
                    m.strip.reveal(k);
                    self.on_card_focus(cx, k);
                }
            }
            _ if (H_CARD_CLICK..H_CARD_CLICK + 0x100).contains(&id) => {
                let Some(k) = self.motion.as_ref().and_then(|m| m.window.card((id - H_CARD_CLICK) as usize)) else {
                    return;
                };
                self.on_card_focus(cx, k);
                self.pick(cx);
            }
            _ if (H_WEATHER..H_WEATHER + 0x100).contains(&id) => {
                let cell = self.ui.as_ref().and_then(|u| u.cells.get((id - H_WEATHER) as usize)).map(|c| (c.part, c.k));
                if let Some((part, k)) = cell {
                    if part == Part::Time
                        && TimePick::ALL[k] == TimePick::Day
                        && mvs_protocol::weather::RAVE_OPEN
                        && !cx.prefs.weather.rave_found
                    {
                        self.sun_held = (self.sun_held.0 + 1, self.clock);
                        self.count_sun(cx, true);
                    } else {
                        self.step_pick(cx, part, 1);
                    }
                }
            }
            _ if (H_STEP..H_STEP + 4).contains(&id) => {
                let part = if id < H_STEP + 2 { Part::Time } else { Part::Sky };
                let dir = if id == H_STEP || id == H_STEP + 2 { -1 } else { 1 };
                let to = self.step_pick(cx, part, dir);
                if part == Part::Time && to.is_some_and(|j| TimePick::ALL[j] == TimePick::Day) {
                    self.count_sun(cx, true);
                }
            }
            _ if (H_TAB..H_TAB + 0x100).contains(&id) => {
                let j = (id - H_TAB) as usize;
                let Some(b) = self.board.as_mut() else { return };
                if b.set_layout(j) {
                    self.refresh(cx);
                } else if b.multi && b.place().is_some_and(|p| p.current == j) {
                    // (a rotation: a click on the layout on show ticks or unticks it)
                    self.pick(cx);
                }
            }
            _ => {}
        }
    }

    fn as_modal(&mut self) -> Option<&mut dyn Modal> {
        Some(self)
    }
}

impl StageSelect {
    /// Ask the picture maker for these custom maps first, in order.
    pub fn thumbnail_order(&self) -> &[String] {
        self.motion.as_ref().map_or(&[], |m| m.window.priority.as_slice())
    }

    /// The card in focus.
    pub fn focused(&self) -> Option<Card> {
        self.board.as_ref().map(|b| b.card(b.focus))
    }
}
