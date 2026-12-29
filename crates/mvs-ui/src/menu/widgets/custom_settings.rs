//! The custom lobby settings board. Only the leader emits changes.
//! Deviation: the lobby swaps in a tabbed board in place of the half-page artwork.
mod board;
pub(super) use board::scope::players;
use board::scope::{PlayerSlot, Selection};
mod entries;
mod physics;
use crate::menu::custom_text::room as words;
use std::any::Any;

mod rules;
pub use rules::{RuleChoice, RuleLibrary};

use mvs_protocol::lobby_rules::{
    BETA_DODGES, DODGE_COUNT_CHOICES, DODGE_RECHARGE_CHOICES, DodgeOptions, LobbyOptions, MutatorSet, OptionKey,
    OptionValue, TEAM_COUNTS, WHEEL_SECONDS_CHOICES, WHEEL_WARN_CHOICES, WheelOptions,
};
use serde_json::{Value, json};

use super::common::{ModalBase, fill_page};
use super::controls::interactor::{self, batch_set_context};
use super::controls::{find, wd};
use super::input_binding_modal::CapturePlayersFocus;
use super::lobby_fighters::ModRow;
use crate::menu::controller::{Controller, Cx, Event, Handler};
use crate::menu::custom_text as text;
use crate::menu::manager::Modal;
use crate::slate::{Vis, WidgetId};
use mvs_protocol::fighters::ModKey;

/// A page's words: a Game string key (the menu's text table) or the port's own text (custom_text).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Words {
    Game(&'static str),
    Own(String),
}

/// One of the Chaos Wheel's choices, a part of `WheelOptions` (`wheel_page`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelPick {
    On(bool),
    Seconds(u32),
    Warn(u32),
    /// A rate by its place in `mvs_mutators::ChaosRate::ALL`.
    Chaos(u8),
    Two(bool),
    /// The pool's quick picks: every mutator, the Mild ones, all but the Chaos ones.
    All,
    Mild,
    NoChaos,
    /// One mutator of `mvs_mutators::ALL`, ticked or unticked.
    Mutator(usize),
}

/// One of the dodge meter's choices, a part of `DodgeOptions` (`dodge_rows`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DodgePick {
    On(bool),
    Count(u8),
    Recharge(u8),
    OnHits(bool),
    Steady(bool),
}

/// A drop menu entry: a lobby option's value, a Chaos Wheel choice or a dodge meter choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Value(OptionValue),
    Wheel(WheelPick),
    Dodge(DodgePick),
}

#[derive(Clone, Debug)]
pub struct Row {
    pub key: OptionKey,
    pub label: Words,
    /// The values in the order the drop menu lists them, with their names.
    pub values: Vec<(Pick, Words)>,
    /// A checklist (the mutators, the wheel's pool): the values are sets of one, ticked or not; the empty set (the
    /// quick picks) sets the whole list.
    pub multi: bool,
    /// Shown only while this holds of the options (None: always).
    pub when: Option<fn(&LobbyOptions) -> bool>,
}

#[derive(Clone, Debug)]
pub struct SettingsPage {
    pub rows: Vec<Row>,
    /// A header over the rows from each index on (a page with headers scrolls).
    pub headers: Vec<(usize, &'static str)>,
}

fn on_off() -> Vec<(Pick, Words)> {
    vec![
        (Pick::Value(OptionValue::Bool(false)), Words::Own(text::OFF.into())),
        (Pick::Value(OptionValue::Bool(true)), Words::Own(text::ON.into())),
    ]
}

fn own(s: impl Into<String>) -> Words {
    Words::Own(s.into())
}

/// The Chaos Wheel's rows: on or off, then (while it is on) the window, the warning, the Chaos events' rate, two at
/// once, and the pool (a checklist of `mvs_mutators::ALL` under its quick picks, each named with its tier).
pub fn wheel_rows() -> Vec<Row> {
    let w = |p: WheelPick, s: Words| (Pick::Wheel(p), s);
    let wheel_on: fn(&LobbyOptions) -> bool = |o| o.wheel.on;
    let row = |label: &str, values: Vec<(Pick, Words)>, multi: bool| Row {
        key: OptionKey::Wheel,
        label: own(label),
        values,
        multi,
        when: Some(wheel_on),
    };
    let mut pool = vec![
        w(WheelPick::All, own(text::POOL_ALL)),
        w(WheelPick::Mild, own(text::POOL_MILD)),
        w(WheelPick::NoChaos, own(text::POOL_NO_CHAOS)),
    ];
    for (i, m) in mvs_mutators::ALL.iter().enumerate() {
        pool.push(w(WheelPick::Mutator(i), own(format!("{} ({})", text::wheel_name(m.key), text::tier_name(m.tier)))));
    }
    vec![
        Row {
            when: None,
            ..row(
                text::CHAOS_WHEEL,
                vec![w(WheelPick::On(false), own(text::OFF)), w(WheelPick::On(true), own(text::ON))],
                false,
            )
        },
        row(
            text::WHEEL_TIME,
            WHEEL_SECONDS_CHOICES.iter().map(|&s| w(WheelPick::Seconds(s), own(text::seconds(s)))).collect(),
            false,
        ),
        row(
            text::WHEEL_WARNING,
            WHEEL_WARN_CHOICES.iter().map(|&s| w(WheelPick::Warn(s), own(text::seconds(s)))).collect(),
            false,
        ),
        row(
            text::WHEEL_EVENTS,
            (0u8..4).map(|r| w(WheelPick::Chaos(r), own(text::WHEEL_RATES[usize::from(r)]))).collect(),
            false,
        ),
        row(
            text::WHEEL_TWO,
            vec![w(WheelPick::Two(false), own(text::OFF)), w(WheelPick::Two(true), own(text::ON))],
            false,
        ),
        row(text::WHEEL_POOL, pool, true),
    ]
}

/// The dodge meter's rows: the dodges a full meter holds, its refill over time, half a dodge back for each hit
/// dealt or taken, and whether a dodge's invulnerability fades as the meter empties (the beta's) or stays.
pub fn dodge_rows() -> Vec<Row> {
    let d = |p: DodgePick, s: Words| (Pick::Dodge(p), s);
    let custom: fn(&LobbyOptions) -> bool = |o| o.dodge.on;
    let row = |label: &str, values: Vec<(Pick, Words)>| Row {
        key: OptionKey::Dodge,
        label: own(label),
        values,
        multi: false,
        when: Some(custom),
    };
    vec![
        Row {
            when: None,
            ..row(
                text::DODGE_METER,
                vec![d(DodgePick::On(false), own(text::DODGE_BETA)), d(DodgePick::On(true), own(text::DODGE_CUSTOM))],
            )
        },
        row(
            text::DODGES,
            DODGE_COUNT_CHOICES
                .iter()
                .map(|&n| d(DodgePick::Count(n), own(text::dodge_count(n, BETA_DODGES))))
                .collect(),
        ),
        row(
            text::DODGE_RECHARGE,
            (0..DODGE_RECHARGE_CHOICES)
                .map(|r| d(DodgePick::Recharge(r), own(text::DODGE_RATES[usize::from(r)])))
                .collect(),
        ),
        row(
            text::DODGE_ON_HITS,
            vec![d(DodgePick::OnHits(false), own(text::OFF)), d(DodgePick::OnHits(true), own(text::ON))],
        ),
        row(
            text::DODGE_INVULNERABILITY,
            vec![
                d(DodgePick::Steady(false), own(text::DODGE_FADES)),
                d(DodgePick::Steady(true), own(text::DODGE_STEADY)),
            ],
        ),
    ]
}

/// The dodge options after the choice `p`.
pub fn dodge_after(o: DodgeOptions, p: DodgePick) -> DodgeOptions {
    match p {
        DodgePick::On(on) => DodgeOptions { on, ..o },
        DodgePick::Count(count) => DodgeOptions { count, ..o },
        DodgePick::Recharge(recharge) => DodgeOptions { recharge, ..o },
        DodgePick::OnHits(on_hits) => DodgeOptions { on_hits, ..o },
        DodgePick::Steady(steady) => DodgeOptions { steady, ..o },
    }
}

/// A dodge choice's id in its drop menu.
#[cfg(test)]
fn dodge_id(p: DodgePick) -> String {
    match p {
        DodgePick::On(b) => format!("on{}", u8::from(b)),
        DodgePick::Count(n) => format!("n{n}"),
        DodgePick::Recharge(r) => format!("r{r}"),
        DodgePick::OnHits(b) => format!("h{}", u8::from(b)),
        DodgePick::Steady(b) => format!("i{}", u8::from(b)),
    }
}

/// The choice a dodge row shows for `o`, by the row's kind (its first entry).
fn dodge_now(kind: DodgePick, o: DodgeOptions) -> DodgePick {
    match kind {
        DodgePick::On(_) => DodgePick::On(o.on),
        DodgePick::Count(_) => DodgePick::Count(o.count),
        DodgePick::Recharge(_) => DodgePick::Recharge(o.recharge),
        DodgePick::OnHits(_) => DodgePick::OnHits(o.on_hits),
        DodgePick::Steady(_) => DodgePick::Steady(o.steady),
    }
}

/// The pool's left-out bits of every mutator whose tier `keep` refuses.
fn off_where(keep: impl Fn(mvs_mutators::Tier) -> bool) -> u64 {
    mvs_mutators::ALL.iter().enumerate().filter(|(_, m)| !keep(m.tier)).fold(0, |o, (i, _)| o | (1 << i))
}

/// The options after the choice `p`; None where it is refused (a pool left empty).
pub fn wheel_after(o: WheelOptions, p: WheelPick) -> Option<WheelOptions> {
    use mvs_mutators::Tier;
    let n = match p {
        WheelPick::On(on) => WheelOptions { on, ..o },
        WheelPick::Seconds(seconds) => WheelOptions { seconds, ..o },
        WheelPick::Warn(warn) => WheelOptions { warn, ..o },
        WheelPick::Chaos(chaos) => WheelOptions { chaos, ..o },
        WheelPick::Two(two) => WheelOptions { two, ..o },
        WheelPick::All => WheelOptions { off: 0, ..o },
        WheelPick::Mild => WheelOptions { off: off_where(|t| t == Tier::Mild), ..o },
        WheelPick::NoChaos => WheelOptions { off: off_where(|t| t != Tier::Chaos), ..o },
        WheelPick::Mutator(i) => o.with(i, !o.has(i)),
    };
    n.valid().then_some(n)
}

/// A wheel choice's id in its drop menu.
#[cfg(test)]
fn wheel_id(p: WheelPick) -> String {
    match p {
        WheelPick::On(b) => format!("on{}", u8::from(b)),
        WheelPick::Seconds(s) => format!("s{s}"),
        WheelPick::Warn(s) => format!("w{s}"),
        WheelPick::Chaos(r) => format!("c{r}"),
        WheelPick::Two(b) => format!("t{}", u8::from(b)),
        WheelPick::All => "all".into(),
        WheelPick::Mild => "mild".into(),
        WheelPick::NoChaos => "nochaos".into(),
        WheelPick::Mutator(i) => format!("m{i}"),
    }
}

/// The choice a single wheel row shows for `o`, by the row's kind (its first entry).
fn wheel_now(kind: WheelPick, o: WheelOptions) -> WheelPick {
    match kind {
        WheelPick::On(_) => WheelPick::On(o.on),
        WheelPick::Seconds(_) => WheelPick::Seconds(o.seconds),
        WheelPick::Warn(_) => WheelPick::Warn(o.warn),
        WheelPick::Chaos(_) => WheelPick::Chaos(o.chaos),
        WheelPick::Two(_) => WheelPick::Two(o.two),
        other => other,
    }
}

/// The pool checklist's label: All, the one mutator's name, or the count.
fn pool_label(o: WheelOptions) -> String {
    let n = (0..mvs_mutators::ALL.len()).filter(|&i| o.has(i)).count();
    match n {
        _ if o.off == 0 => text::POOL_ALL.to_string(),
        1 => (0..mvs_mutators::ALL.len())
            .find(|&i| o.has(i))
            .map_or_else(String::new, |i| text::wheel_name(mvs_mutators::ALL[i].key).to_string()),
        n => text::mutator_count(n),
    }
}

/// The room's page. A game built without custom fighters has no row for them.
pub fn room_page() -> SettingsPage {
    SettingsPage {
        rows: vec![
            Row {
                key: OptionKey::Public,
                label: Words::Game("C51E56ED4E673B922BDE2AAFB938F8F2"), // Privacy
                values: vec![
                    (Pick::Value(OptionValue::Bool(false)), Words::Game("1164D2E24901624F6C0BF48A216689B8")), // Private
                    (Pick::Value(OptionValue::Bool(true)), Words::Game("37F7D5A94886770D20288BA8D91BCB3D")),  // Public
                ],
                multi: false,
                when: None,
            },
            // (the port's own) only the players a member invited may join (invitedOnly)
            Row {
                key: OptionKey::InvitedOnly,
                label: Words::Own(text::INVITED_ONLY.into()),
                values: on_off(),
                multi: false,
                when: None,
            },
        ],
        headers: Vec::new(),
    }
}

/// The mutators' checklist: Off (the empty set), then each of LOBBY_MUTATORS.
fn mutators_row() -> Row {
    Row {
        key: OptionKey::Mutators,
        label: Words::Own(text::MUTATOR.into()),
        values: text::MUTATORS
            .iter()
            .enumerate()
            .map(|(i, t)| (Pick::Value(OptionValue::Set(MutatorSet::default().with(i, true))), Words::Own((*t).into())))
            .collect(),
        multi: true,
        when: None,
    }
}

fn on_off_row(key: OptionKey, label: &str) -> Row {
    Row { key, label: own(label), values: on_off(), multi: false, when: None }
}

/// (the port's own) A Versus lobby's team count, 2 to 4 (`TEAM_COUNTS`).
fn teams_row() -> Row {
    Row {
        key: OptionKey::Teams,
        label: own(text::TEAMS),
        values: TEAM_COUNTS.iter().map(|&n| (Pick::Value(OptionValue::Count(n)), own(n.to_string()))).collect(),
        multi: false,
        when: None,
    }
}

/// The built-in rules and their groups.
pub fn experimental_page() -> SettingsPage {
    let mut rows = vec![
        teams_row(),
        on_off_row(OptionKey::Rotation, text::WINNER_STAYS_ON),
        on_off_row(OptionKey::Stocks, text::STOCK_MODE),
        on_off_row(OptionKey::KoCam, text::KO_CAM),
        Row {
            values: vec![
                (Pick::Value(OptionValue::Bool(false)), own(text::OFF)),
                (Pick::Value(OptionValue::Bool(true)), own(text::FINAL_KO)),
            ],
            key: OptionKey::KoZoom,
            label: own(text::KO_ZOOM),
            multi: false,
            when: None,
        },
        on_off_row(OptionKey::PlayOfMatch, text::PLAY_OF_THE_MATCH),
        on_off_row(OptionKey::FriendlyFire, text::FRIENDLY_FIRE),
    ];
    let defense = rows.len();
    rows.push(on_off_row(OptionKey::Parry, text::PARRY));
    rows.extend(dodge_rows());
    rows.push(mutators_row());
    let wheel = rows.len();
    rows.extend(wheel_rows());
    SettingsPage {
        rows,
        headers: vec![
            (0, text::SECTION_MATCH),
            (defense, text::SECTION_DEFENSE),
            (wheel - 1, text::MUTATOR),
            (wheel, text::CHAOS_WHEEL),
        ],
    }
}

/// The set after a click on a checklist row's `value`: Off clears it, a mutator is ticked or unticked.
pub fn toggled(set: MutatorSet, value: MutatorSet) -> MutatorSet {
    if value.is_empty() { MutatorSet::default() } else { MutatorSet(set.0 ^ value.0) }
}

/// A checklist's label: Off, the one mutator's name, or the count.
pub fn mutators_label(set: MutatorSet) -> String {
    match set.len() {
        0 => text::MUTATORS[0].to_string(),
        1 => set.indexes().next().map_or_else(String::new, |n| text::MUTATORS[n].to_string()),
        n => text::mutator_count(n),
    }
}

/// A checklist's ticked rows' ids: Off for the empty set, else each mutator's.
#[cfg(test)]
fn ticked_ids(set: MutatorSet) -> Vec<String> {
    if set.is_empty() {
        return vec![option_text(OptionValue::Set(set))];
    }
    set.indexes().map(|n| option_text(OptionValue::Set(MutatorSet::default().with(n, true)))).collect()
}

/// What the modal reads of the lobby (`Lobby.amILeader()`, `teamStyle`, `options`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LobbyView {
    pub revision: u64,
    pub ringouts: u32,
    pub seconds: u32,
    pub hazards: bool,
    pub timed: bool,
    pub stages: usize,
    pub leader: bool,
    /// (the port's own) An online lobby: Winner Stays On's row is offered (a local lobby has one human).
    pub online: bool,
    /// The mode art's ETeamStyle (0 1v1, 1 Teams, 2 Free For All).
    pub team_style: u8,
    pub options: LobbyOptions,
    pub(super) players: [Option<PlayerSlot>; 8],
}

/// The leader's request of a row (the lobby's `setOption`).
pub type OptionRequest = (OptionKey, OptionValue);

const H_SCROLL: u32 = 3;
const H_NAV: u32 = 4;
const H_ROW: u32 = 16;
/// (the port's own) A drop menu made like the drop menu `like` (its class, its props and its slot's layout), named
/// `name`, with `label` over `items` (`P_LABEL` / `P_ID` entries) and no tooltip. None when `like` has no class.
/// The caller adds it to a parent and initializes it (`DropMenu::initialize`).
pub(crate) fn drop_menu_like(
    cx: &mut Cx<'_>,
    like: WidgetId,
    name: &str,
    label: &str,
    items: Vec<Value>,
) -> Option<WidgetId> {
    let (user, pad, h_align, v_align, fill, mut props) = {
        let t = cx.view.tree();
        let l = t.widget(like);
        (t.user_class(like).map(str::to_string)?, l.pad, l.h_align, l.v_align, l.fill, t.props(like).clone())
    };
    let w = crate::menu::view::MenuView::create(cx, &user);
    if let Value::Object(o) = &mut props {
        o.insert("LabelText".into(), json!({ "CultureInvariantString": label }));
        o.insert("TopTooltipText".into(), Value::Null);
        o.insert("Items".into(), Value::Array(items));
        for (k, v) in o.clone() {
            cx.view.tree_mut().set_prop(w, &k, v);
        }
    }
    let x = wd(cx, w);
    x.name = name.to_string();
    x.pad = pad;
    x.h_align = h_align;
    x.v_align = v_align;
    x.fill = fill;
    Some(w)
}

#[cfg(test)]
fn option_text(v: OptionValue) -> String {
    match v {
        OptionValue::Bool(b) => b.to_string(),
        OptionValue::Set(m) => m.0.to_string(),
        OptionValue::Count(n) => n.to_string(),
        // (a wheel or dodge row's entries are `Pick::Wheel` / `Pick::Dodge`, each with its own id)
        OptionValue::Physics(_) | OptionValue::Wheel(_) | OptionValue::Dodge(_) => String::new(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Overview,
    Match,
    Fighters,
    Mutators,
    Wheel,
    Mods,
}
impl Tab {
    const ALL: [Self; 6] = [Self::Overview, Self::Match, Self::Fighters, Self::Mutators, Self::Wheel, Self::Mods];
    fn icon(self) -> &'static str {
        match self {
            Self::Overview => "UI_icons_movelist",
            Self::Match => "ui_icons_sliders",
            Self::Fighters => "ui_icons_fighters",
            Self::Mutators => "ui_icons_perks",
            Self::Wheel => "ui_icons_dice",
            Self::Mods => "ui_icons_box",
        }
    }
    fn name(self) -> &'static str {
        words::TABS[self as usize]
    }
}
#[derive(Clone, Copy, Debug)]
enum Action {
    Tab(Tab),
    Inspect(Tab, usize, u8),
    Select(u8),
    Players,
    Set(OptionRequest),
    Rule(usize),
    Mod(usize, bool),
    Reset,
    Done,
}
struct Entry {
    section: Option<&'static str>,
    tab: Tab,
    label: String,
    current: String,
    standard: String,
    prev: OptionRequest,
    next: OptionRequest,
    binary: bool,
}
struct Item {
    scope: u8,
    section: Option<&'static str>,
    index: usize,
    tab: Tab,
    label: String,
    current: String,
    standard: String,
    prev: Action,
    action: Action,
    binary: bool,
}
impl From<Entry> for Item {
    fn from(e: Entry) -> Self {
        Self {
            index: 0,
            scope: 0,
            section: e.section,
            tab: e.tab,
            label: e.label,
            current: e.current,
            standard: e.standard,
            prev: Action::Set(e.prev),
            action: Action::Set(e.next),
            binary: e.binary,
        }
    }
}
struct Model<'a> {
    view: LobbyView,
    picker: Selection,
    tab: Tab,
    items: Vec<Item>,
    reveal: Option<usize>,
    summary: [String; 5],
    mods: &'a [ModRow],
    note: &'a str,
}

#[derive(Debug)]
pub struct CustomGameSettings {
    base: ModalBase,
    view: Option<LobbyView>,
    board: Option<board::Board>,
    picker: Selection,
    tab: Tab,
    reveal: Option<usize>,
    pub(super) mods: Vec<ModRow>,
    pub(super) mod_notice: Option<&'static str>,
    pub(super) on_mod: Event<(ModKey, bool)>,
    note: &'static str,
    pub on_option: Event<OptionRequest>,
    pub(super) rules: rules::RuleMenu,
}

impl CustomGameSettings {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(Self {
            base: ModalBase::default(),
            view: None,
            board: None,
            picker: Selection::default(),
            tab: Tab::Overview,
            reveal: None,
            mods: vec![],
            mod_notice: None,
            on_mod: Event::default(),
            note: "",
            on_option: Event::default(),
            rules: rules::RuleMenu::default(),
        })
    }
    fn words(cx: &Cx<'_>, w: &Words) -> String {
        match w {
            Words::Game(k) => cx.view.game_text(k).to_string(),
            Words::Own(s) => s.clone(),
        }
    }
    pub fn bind(&mut self, cx: &mut Cx<'_>, view: LobbyView) {
        self.tab = Tab::Overview;
        self.picker = Selection::default();
        self.reveal = Some(0);
        cx.view.hold_pictures(&self.base.modal_id, ["ui_icons_downarrow"].into_iter().chain(Tab::ALL.map(Tab::icon)));
        self.board.get_or_insert_with(|| board::Board::new(cx));
        self.refresh(cx, Some(view));
    }

    fn items(&self, cx: &Cx<'_>, v: LobbyView) -> Vec<Item> {
        let mut items = Vec::new();
        let overview = self.tab == Tab::Overview;
        let selected = if self.tab == Tab::Fighters { self.picker.scope } else { 0 };
        for row in entries::entries(cx, v, selected, Selection::team(&v, selected)) {
            if overview || self.tab == row.tab {
                items.push(row.into());
            }
        }
        if overview || self.tab == Tab::Match {
            for (i, c) in cx.view.rule_library.choices.iter().enumerate() {
                let on = self.rules.selected.contains(&c.reference);

                let action = Action::Rule(i + 1);
                items.push(Item {
                    index: 0,
                    scope: 0,
                    section: Some(words::RULES),
                    tab: Tab::Match,
                    label: text::rule_choice(&c.name, c.mode, c.zone.as_deref()),
                    current: if on { self.rules.status(&c.reference.id) } else { text::OFF }.into(),
                    standard: text::OFF.into(),
                    prev: action,
                    action,
                    binary: false,
                });
            }
            if !self.rules.selected.is_empty() && v.leader {
                items.push(Item {
                    index: 0,
                    scope: 0,
                    section: Some(words::RULES),
                    tab: Tab::Match,
                    label: text::RULE_CLEAR.into(),
                    current: String::new(),
                    standard: String::new(),
                    prev: Action::Rule(0),
                    action: Action::Rule(0),
                    binary: false,
                });
            }
            for rule in &self.rules.selected {
                if !cx.view.rule_library.choices.iter().any(|c| c.reference == *rule) {
                    items.push(Item {
                        index: 0,
                        scope: 0,
                        section: Some(words::RULES),
                        tab: Tab::Match,
                        label: rule.id.clone(),
                        current: self.rules.status(&rule.id).into(),
                        standard: text::OFF.into(),
                        prev: Action::Tab(Tab::Match),
                        action: Action::Tab(Tab::Match),
                        binary: false,
                    });
                }
            }
        }
        if overview {
            // Jump directly to a changed setting even in a long list such as the wheel pool.
            let mut offsets = [0; Tab::ALL.len()];
            items.retain_mut(|item| {
                let index = &mut offsets[item.tab as usize];
                item.index = *index;
                *index += 1;
                item.tab == Tab::Overview || item.current != item.standard
            });
            for scope in 1..=12 {
                if !v.options.physics.has_scope(scope) || !Selection::available(&v, scope) {
                    continue;
                }
                let team = Selection::team(&v, scope);
                for (index, row) in entries::entries(cx, v, scope, team).into_iter().enumerate() {
                    if row.current != row.standard {
                        let mut item = Item::from(row);
                        item.scope = scope;
                        item.index = index;
                        item.label = words::scoped(&Selection::name(scope), &item.label);
                        items.push(item);
                    }
                }
            }
        }
        items
    }

    pub fn refresh(&mut self, cx: &mut Cx<'_>, view: Option<LobbyView>) {
        if let Some(v) = view {
            if self.view.is_some_and(|old| old != v && old.leader == v.leader) {
                self.note = if v.leader { "" } else { words::UPDATED };
            }
            if let Some(old) = &self.view {
                self.picker.follow(old, &v);
            }
            self.view = Some(v);
        }
        let Some(v) = self.view else { return };
        if self.tab == Tab::Mods && self.mods.is_empty() {
            self.tab = Tab::Overview;
            self.reveal = Some(0);
        }
        self.picker.sync(&v);
        let items = self.items(cx, v);
        let summary = [
            if v.team_style == 1 { text::VERSUS } else { text::RULES_FFA }.into(),
            if v.timed { "—".into() } else { v.ringouts.to_string() },
            text::match_time(v.seconds),
            if v.hazards { text::ON } else { text::OFF }.into(),
            v.stages.to_string(),
        ];
        let model = Model {
            view: v,
            picker: self.picker,
            tab: self.tab,
            items,
            reveal: self.reveal.take(),
            summary,
            mods: &self.mods,
            note: if self.tab == Tab::Mods { self.mod_notice.unwrap_or(self.note) } else { self.note },
        };
        if let Some(board) = &mut self.board {
            board.paint(cx, &model, &self.base.context);
        }
    }

    fn send(&mut self, cx: &mut Cx<'_>, request: OptionRequest) {
        let (key, value) = request;
        let Some(v) = &mut self.view else { return };
        if !v.leader || v.options.get(key) == value || !v.options.set(key, value) {
            return;
        }
        self.refresh(cx, None);
        cx.emit(self, |c| &c.on_option, &request);
    }

    fn act(&mut self, cx: &mut Cx<'_>, action: Action) {
        let Some(v) = self.view else { return };
        self.note = "";
        match action {
            Action::Done => {
                self.request_dismiss(cx, "", false);
                return;
            }
            Action::Tab(t) => {
                self.picker.open = false;
                self.tab = t;
                self.reveal = Some(0);
            }
            Action::Players => self.picker.open = !self.picker.open,
            Action::Select(scope) => {
                self.picker.select(scope);
            }
            Action::Inspect(tab, index, scope) => {
                self.picker.select(scope);
                self.tab = tab;
                self.reveal = Some(index);
            }
            _ if !v.leader => return,
            Action::Set(r) => {
                self.send(cx, r);
                return;
            }
            Action::Rule(i) => {
                if let Some(next) = self.rules.pick(cx, i) {
                    cx.emit(self, |c| &c.rules.changed, &next);
                }
            }
            Action::Mod(index, enabled) => {
                if let Some(row) = self.mods.get(index)
                    && row.enabled != enabled
                {
                    let request = (row.key.clone(), enabled);
                    cx.emit(self, |c| &c.on_mod, &request);
                }
                return;
            }
            Action::Reset => {
                let mut keys = vec![];
                for item in self.items(cx, v) {
                    if let Action::Set((key, _)) = item.action
                        && !keys.contains(&key)
                    {
                        keys.push(key);
                    }
                }
                self.reveal = Some(0);
                for key in keys {
                    let value = if key == OptionKey::Physics {
                        let scope = if self.tab == Tab::Fighters { self.picker.scope } else { 0 };
                        OptionValue::Physics(physics::reset(v.options.physics, self.tab, scope))
                    } else {
                        LobbyOptions::default().get(key)
                    };
                    self.send(cx, (key, value));
                }
                if self.tab == Tab::Match && !self.rules.selected.is_empty() {
                    self.act(cx, Action::Rule(0));
                }
            }
        }
        self.refresh(cx, None);
    }
    pub fn update_context(&mut self, cx: &mut Cx<'_>, ctx: &str) {
        self.base.context = ctx.to_string();
        batch_set_context(cx, &[find(cx, "contextInteractor")], ctx);
        let cap = find(cx, "UI_CapturePlayersFocus");
        cx.visit::<CapturePlayersFocus, _>(cap, |c, cx| c.update_context(cx, ctx));
        // (the port's own) the pad's first press focuses the top row (the manager's default is the newest
        // interactor, the last row, which scrolls a long page to its end)
        let me = cx.w;
        cx.view.manager.navigation_start.insert(ctx.to_string(), Handler { owner: me, id: H_NAV });
    }
}

impl Modal for CustomGameSettings {
    fn pre_show(&mut self, cx: &mut Cx<'_>, id: &str) {
        self.base.pre_show(cx, id);
    }

    fn post_show(&mut self, cx: &mut Cx<'_>, _instructions: &str, _extra_data: &str) {
        let guid = cx.view.manager.new_guid();
        self.update_context(cx, &guid);
        let cap = find(cx, "UI_CapturePlayersFocus");
        cx.visit::<CapturePlayersFocus, _>(cap, |c, cx| c.focus(cx));
        let ctx = find(cx, "contextInteractor");
        interactor::set_focused(cx, ctx, true);
        self.refresh(cx, None);
    }

    fn pre_dismiss(&mut self, cx: &mut Cx<'_>) {
        self.base.pre_dismiss(cx);
    }

    fn post_dismiss(&mut self, cx: &mut Cx<'_>) {
        self.base.post_dismiss(cx);
    }

    fn request_dismiss(&mut self, cx: &mut Cx<'_>, reason: &str, from_cancel: bool) {
        if from_cancel && self.picker.open {
            self.act(cx, Action::Players);
            return;
        }
        self.base.request_dismiss(cx, reason, from_cancel);
    }

    fn get_modal_context(&self) -> String {
        self.base.get_modal_context()
    }
}

impl Controller for CustomGameSettings {
    /// Use the same page aspect as the lobby so its header and sidebar stay aligned.
    fn construct(&mut self, cx: &mut Cx<'_>) {
        let b = find(cx, "SizeBox_0");
        fill_page(cx, b);
    }

    fn tick(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        let b = find(cx, "SizeBox_0");
        fill_page(cx, b);
        if self.board.as_ref().is_some_and(|board| board.tick(cx)) {
            self.refresh(cx, None);
        }
    }

    fn destruct(&mut self, cx: &mut Cx<'_>) {
        cx.view.release_pictures(&self.base.modal_id);
        let m = &mut cx.view.manager;
        if let Some(board) = &self.board {
            m.unregister_scrollbox(board.scroll);
            m.on_scroll.remove(Handler { owner: cx.w, id: H_SCROLL });
        }
        if m.navigation_start.get(&self.base.context).is_some_and(|h| h.owner == cx.w) {
            m.navigation_start.remove(&self.base.context);
        }
    }
    fn navigation_start(&mut self, _cx: &mut Cx<'_>, _id: u32) -> Option<WidgetId> {
        let board = self.board.as_ref()?;
        if self.picker.open { board.picker.first() } else { board.first() }
    }
    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        if id == H_SCROLL
            && !self.picker.open
            && let Some((player, _, amount)) = arg.downcast_ref::<(i32, i32, f64)>()
            && cx.view.manager.get_current_context(*player) == self.base.context
            && let Some(board) = &self.board
        {
            crate::menu::scroll::scroll_list(cx.view.tree_mut(), board.scroll, *amount);
        }
        if id >= H_ROW
            && let Some(a) = self.board.as_ref().and_then(|b| b.event(id))
        {
            self.act(cx, a);
        }
    }
    fn as_modal(&mut self) -> Option<&mut dyn Modal> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_experimental_page_lists_every_mutator() {
        let p = experimental_page();
        assert_eq!(p.rows[13].values.len(), mvs_protocol::lobby_rules::MUTATOR_CHOICES);
        assert_eq!(
            p.rows.iter().map(|r| r.key).take(14).collect::<Vec<_>>(),
            [
                OptionKey::Teams,
                OptionKey::Rotation,
                OptionKey::Stocks,
                OptionKey::KoCam,
                OptionKey::KoZoom,
                OptionKey::PlayOfMatch,
                OptionKey::FriendlyFire,
                OptionKey::Parry,
                OptionKey::Dodge,
                OptionKey::Dodge,
                OptionKey::Dodge,
                OptionKey::Dodge,
                OptionKey::Dodge,
                OptionKey::Mutators
            ]
        );
        assert_eq!(p.rows.len(), 14 + 6, "the Chaos Wheel's rows on the page");
        assert_eq!(
            p.headers,
            [(0, text::SECTION_MATCH), (7, text::SECTION_DEFENSE), (13, text::MUTATOR), (14, text::CHAOS_WHEEL)]
        );
        let counts: Vec<Pick> = p.rows[0].values.iter().map(|v| v.0).collect();
        assert_eq!(counts, [2, 3, 4].map(|n| Pick::Value(OptionValue::Count(n))));
        // the wheel's and the dodge meter's own rows only while their switch is on
        let mut o = LobbyOptions::default();
        assert!(p.rows[8].when.is_none() && p.rows[14].when.is_none());
        let shown = |o: &LobbyOptions, r: &Row| r.when.is_some_and(|f| f(o));
        assert!(p.rows[9..13].iter().chain(&p.rows[15..]).all(|r| r.when.is_some() && !shown(&o, r)));
        o.wheel.on = true;
        o.dodge.on = true;
        assert!(p.rows[9..13].iter().chain(&p.rows[15..]).all(|r| shown(&o, r)));
        // (the KO cam on and the play of the match off by default, and a value round-trips through the options)
        let mut o = mvs_protocol::lobby_rules::LobbyOptions::default();
        assert_eq!(o.get(OptionKey::KoCam), OptionValue::Bool(true));
        assert!(o.set(OptionKey::KoCam, OptionValue::Bool(false)));
        for k in [OptionKey::KoCam, OptionKey::KoZoom, OptionKey::PlayOfMatch, OptionKey::Parry] {
            assert_eq!(o.get(k), OptionValue::Bool(false));
            assert!(o.set(k, OptionValue::Bool(true)));
            assert_eq!(o.get(k), OptionValue::Bool(true));
        }
        let room: Vec<OptionKey> = room_page().rows.iter().map(|r| r.key).collect();
        assert_eq!(room, [OptionKey::Public, OptionKey::InvitedOnly]);
    }

    #[test]
    fn the_dodge_rows_set_each_choice_and_offer_only_valid_ones() {
        let rows = dodge_rows();
        let mut o = DodgeOptions::default();
        for r in &rows {
            for (pick, _) in &r.values {
                let Pick::Dodge(d) = *pick else { panic!("a dodge row's entries are dodge picks") };
                let n = dodge_after(o, d);
                assert!(n.valid(), "{d:?} gives valid options");
                assert_eq!(dodge_id(dodge_now(d, n)), dodge_id(d), "the row shows the choice made");
            }
        }
        o = dodge_after(o, DodgePick::On(true));
        o = dodge_after(o, DodgePick::Count(0));
        o = dodge_after(o, DodgePick::Steady(true));
        assert_eq!(o, DodgeOptions { on: true, count: 0, steady: true, ..DodgeOptions::default() });
        assert_eq!(text::dodge_count(12, BETA_DODGES), "12 (Beta)");
        assert_eq!(text::dodge_count(0, BETA_DODGES), "Unlimited");
    }

    #[test]
    fn the_wheel_page_sets_each_choice_and_keeps_a_pool() {
        let rows = wheel_rows();
        assert_eq!(rows.len(), 6);
        assert!(rows.iter().all(|r| r.key == OptionKey::Wheel));
        assert_eq!(rows[5].values.len(), 3 + mvs_mutators::ALL.len());
        let o = WheelOptions::default();
        let o = wheel_after(o, WheelPick::On(true)).expect("on");
        let o = wheel_after(o, WheelPick::Seconds(45)).expect("a window");
        let o = wheel_after(o, WheelPick::Chaos(0)).expect("a rate");
        assert_eq!((o.on, o.seconds, o.rate()), (true, 45, mvs_mutators::ChaosRate::Off));
        assert_eq!(wheel_id(wheel_now(WheelPick::Seconds(10), o)), "s45");
        // the quick picks and a single mutator
        let mild = wheel_after(o, WheelPick::Mild).expect("mild");
        assert!(mvs_mutators::ALL.iter().enumerate().all(|(i, m)| mild.has(i) == (m.tier == mvs_mutators::Tier::Mild)));
        let one = wheel_after(mild, WheelPick::Mutator(1)).expect("one out");
        assert!(!one.has(1));
        assert_eq!(pool_label(wheel_after(one, WheelPick::All).expect("all")), text::POOL_ALL);
        // the last mutator cannot be unticked
        let last = (1..mvs_mutators::ALL.len()).fold(o, |o, i| o.with(i, false));
        assert_eq!(pool_label(last), text::wheel_name(mvs_mutators::ALL[0].key));
        assert_eq!(wheel_after(last, WheelPick::Mutator(0)), None);
    }

    #[test]
    fn a_checklist_click_ticks_unticks_or_clears() {
        let one = |n| MutatorSet::default().with(n, true);
        let s = toggled(toggled(MutatorSet::default(), one(2)), one(6));
        assert_eq!(s, MutatorSet((1 << 2) | (1 << 6)));
        assert_eq!(mutators_label(s), text::mutator_count(2));
        assert_eq!(ticked_ids(s), ["4", "64"]);
        let s = toggled(s, one(2));
        assert_eq!(mutators_label(s), text::MUTATORS[6]);
        assert_eq!(toggled(s, MutatorSet::default()), MutatorSet::default());
        assert_eq!(mutators_label(MutatorSet::default()), text::MUTATORS[0]);
        assert_eq!(ticked_ids(MutatorSet::default()), ["0"]);
    }

    #[test]
    fn option_values_name_the_menu_ids() {
        assert_eq!(option_text(OptionValue::Bool(true)), "true");
        assert_eq!(option_text(OptionValue::Set(MutatorSet::default().with(3, true))), "8");
    }
}
