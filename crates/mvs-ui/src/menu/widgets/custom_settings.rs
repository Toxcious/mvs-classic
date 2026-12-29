//! (the port's own) A custom lobby's settings: a page of lobby options
//! (mvs_protocol::lobby_rules `OptionKey`), a row each, drawn on UI_QuickMatchSettings' tree (the art, the panel, a
//! drop menu per row, Done and the close button; its own three menus and the hazards toggle stay collapsed). Two
//! pages: the room's (modal id `customGameSettings`, the lobby screen's ROOM SETTINGS button, an online lobby's) and
//! the experimental rules (`customGameExperimental`, the button in Reset To Defaults' place; the Lab's
//! `labExperimental`): one list in a scroll box, its rows under the headers of their groups (Match, Defense (Parry and the dodge meter),
//! Mutators, Chaos Wheel), a row whose group is off collapsed (the wheel's own rows while it is off). The leader's
//! rows ask the lobby for the change at once (`on_option`); the others' show the values, greyed. The lobby screen
//! hands the modal its lobby's state and page (`bind`) and calls `refresh` at each change of the options or the
//! leader.
//!
//! Deviation: the modal holds no Lobby; the lobby is the lobby screen's, which is busy while it calls this
//! modal, so the modal takes a `LobbyView` copy at `bind` / `refresh` and asks for a change through `on_option`.

use std::any::Any;

mod rules;
pub use rules::{RuleChoice, RuleLibrary};

use mvs_protocol::lobby_rules::{
    BETA_DODGES, DODGE_COUNT_CHOICES, DODGE_RECHARGE_CHOICES, DodgeOptions, LobbyOptions, MutatorSet, OptionKey,
    OptionValue, TEAM_COUNTS, WHEEL_SECONDS_CHOICES, WHEEL_WARN_CHOICES, WheelOptions,
};
use serde_json::{Value, json};

use super::common::{ModalBase, fill_page};
use super::controls::bar_buttons::{P_ID, P_LABEL};
use super::controls::buttons::{ButtonMain, IconButton};
use super::controls::drop_menu::DropMenu;
use super::controls::interactor::{self, batch_set_context, batch_set_scroll_box};
use super::controls::{find, wd};
use super::input_binding_modal::CapturePlayersFocus;
use super::lobby_chat::plain;
use super::quick_match_settings::{MODE_BG, MODE_FG};
use crate::menu::controller::{Controller, Cx, Event, Handler};
use crate::menu::custom_text as text;
use crate::menu::manager::Modal;
use crate::slate::{Vis, WidgetId};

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
    pub title: Words,
    pub rows: Vec<Row>,
    /// A header over the rows from each index on (a page with headers scrolls).
    pub headers: Vec<(usize, &'static str)>,
    /// The art on the left: the lobby's mode art (None), or a texture of its own.
    pub art: Option<&'static str>,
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

fn pick_id(p: Pick) -> String {
    match p {
        Pick::Value(v) => option_text(v),
        Pick::Wheel(w) => wheel_id(w),
        Pick::Dodge(d) => dodge_id(d),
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

/// The pool checklist's ticked ids: each mutator in it.
fn pool_ticked(o: WheelOptions) -> Vec<String> {
    (0..mvs_mutators::ALL.len()).filter(|&i| o.has(i)).map(|i| wheel_id(WheelPick::Mutator(i))).collect()
}

/// The room's page. A game built without custom fighters has no row for them.
pub fn room_page() -> SettingsPage {
    SettingsPage {
        title: Words::Game("2EFD913A40EFFF6563B156AE62312528"), // Settings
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
        art: None,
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

/// The experimental rules, the port's own (not in the beta), under the headers of their groups; the art is the
/// arcade's hard card background.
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
        title: own(text::EXPERIMENTAL_TITLE),
        rows,
        headers: vec![
            (0, text::SECTION_MATCH),
            (defense, text::SECTION_DEFENSE),
            (wheel - 1, text::MUTATOR),
            (wheel, text::CHAOS_WHEEL),
        ],
        art: Some("GameMode_AXHard_BG"),
    }
}

/// The Lab's experimental rules: as a custom lobby's, its Match group KO Zoom alone (the Lab has no stocks, KO cam
/// or play of the match), On there zooming on every predicted ring-out (the Lab has no match end).
pub fn lab_experimental_page() -> SettingsPage {
    let mut rows = vec![on_off_row(OptionKey::KoZoom, text::KO_ZOOM)];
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
        ..experimental_page()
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
fn ticked_ids(set: MutatorSet) -> Vec<String> {
    if set.is_empty() {
        return vec![option_text(OptionValue::Set(set))];
    }
    set.indexes().map(|n| option_text(OptionValue::Set(MutatorSet::default().with(n, true)))).collect()
}

/// What the modal reads of the lobby (`Lobby.amILeader()`, `teamStyle`, `options`).
#[derive(Clone, Copy, Debug)]
pub struct LobbyView {
    pub leader: bool,
    /// (the port's own) An online lobby: Winner Stays On's row is offered (a local lobby has one human).
    pub online: bool,
    /// The mode art's ETeamStyle (0 1v1, 1 Teams, 2 Free For All).
    pub team_style: u8,
    pub options: LobbyOptions,
}

/// The leader's request of a row (the lobby's `setOption`).
pub type OptionRequest = (OptionKey, OptionValue);

const LONG_LIST: usize = 8;
/// The scroll box's height (the page's units): the room the beta's page has for its rows above Done.
const SCROLL_H: f64 = 620.0;
/// A group header's colour: the drop menu rows' border (CHECK_BOX).
const HEADER: crate::bundle::Rgba = super::controls::buttons::CHECK_BOX;
const BUILD_ROWS: [&str; 4] = ["UI_DropMenu_TeamStyle", "UI_DropMenu_Ringouts", "UI_DropMenu_Time", "Toggle_Hazards"];

const H_DONE: u32 = 1;
const H_CLOSE: u32 = 2;
/// The right stick (the manager's on_scroll) on a page that scrolls.
const H_SCROLL: u32 = 3;
/// The pad's first focus (the manager's navigation_start).
const H_NAV: u32 = 4;
const H_RULE: u32 = 5;
/// Row `i`'s drop menu click is `H_ROW + i`.
const H_ROW: u32 = 16;

/// A row's drop menu.
#[derive(Debug)]
struct MenuRow {
    key: OptionKey,
    menu: WidgetId,
    values: Vec<Pick>,
    multi: bool,
    when: Option<fn(&LobbyOptions) -> bool>,
}

#[derive(Debug)]
pub struct CustomGameSettings {
    base: ModalBase,
    view: Option<LobbyView>,
    page: SettingsPage,
    menus: Vec<MenuRow>,
    /// The rows' scroll box, on a page with headers.
    scroll: Option<WidgetId>,
    /// (the port's own) the leader's change of an option, for the lobby screen.
    pub on_option: Event<OptionRequest>,
    pub(super) rules: rules::RuleMenu,
}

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

fn option_text(v: OptionValue) -> String {
    match v {
        OptionValue::Bool(b) => b.to_string(),
        OptionValue::Set(m) => m.0.to_string(),
        OptionValue::Count(n) => n.to_string(),
        // (a wheel or dodge row's entries are `Pick::Wheel` / `Pick::Dodge`, each with its own id)
        OptionValue::Wheel(_) | OptionValue::Dodge(_) => String::new(),
    }
}

impl CustomGameSettings {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(CustomGameSettings {
            base: ModalBase::default(),
            view: None,
            page: room_page(),
            menus: Vec::new(),
            scroll: None,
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

    fn interactors(cx: &Cx<'_>) -> Vec<WidgetId> {
        let t = cx.view.tree();
        vec![
            find(cx, "contextInteractor"),
            t.find_in(find(cx, "buttonDone"), "UI_Interactor"),
            t.find_in(find(cx, "buttonClose"), "UI_Interactor"),
        ]
    }

    /// The page's rows, made once (`bind`).
    fn make_rows(&mut self, cx: &mut Cx<'_>) {
        let like = find(cx, "UI_DropMenu_TeamStyle");
        let Some(mut parent) = cx.view.tree().widget(like).parent else { return };
        let done = find(cx, "buttonDone");
        let mut at = cx.view.tree().widget(parent).children.iter().position(|c| *c == done);
        let ctx = self.base.context.clone();
        if !self.page.headers.is_empty() {
            // the rows in a scroll box of a fixed height, the panel's room above Done
            let size = plain(cx, "SizeBox", "SettingsScrollSize", json!({}), json!({}), "VerticalBoxSlot");
            wd(cx, size).h_override = SCROLL_H;
            let scroll = plain(cx, "ScrollBox", "SettingsScroll", json!({}), json!({}), "SizeBoxSlot");
            cx.view.tree_mut().add(size, scroll);
            let list = plain(
                cx,
                "VerticalBox",
                "SettingsRows",
                json!({}),
                json!({ "Padding": { "Right": 24 } }),
                "ScrollBoxSlot",
            );
            cx.view.tree_mut().add(scroll, list);
            cx.view.tree_mut().insert(parent, size, at);
            cx.view.manager.register_scrollbox(scroll);
            self.scroll = Some(scroll);
            // (the port's own) the right stick scrolls the page, as it does the Move List and the replays
            let me = cx.w;
            cx.view.manager.on_scroll.add(Handler { owner: me, id: H_SCROLL });
            parent = list;
            at = None;
        }
        self.rules.build(cx, like, parent, &ctx);
        let headers = self.page.headers.clone();
        for (i, r) in self.page.rows.clone().into_iter().enumerate() {
            if let Some(&(_, h)) = headers.iter().find(|(at_row, _)| *at_row == i) {
                Self::add_header(cx, parent, h, i == 0 && self.rules.menu.is_none(), &mut at);
            }
            let items: Vec<Value> = r
                .values
                .iter()
                .map(|(v, t)| json!({ P_LABEL: { "CultureInvariantString": Self::words(cx, t) }, P_ID: pick_id(*v) }))
                .collect();
            let n = items.len();
            let label = Self::words(cx, &r.label);
            let Some(w) = drop_menu_like(cx, like, &format!("Option_{:?}", r.key), &label, items) else { return };
            // a long list (the mutators) scrolls past LONG_LIST rows, by the drop menu's own scroll bar properties
            if n > LONG_LIST {
                cx.view.tree_mut().set_prop(w, "EnableScrollBar", Value::Bool(true));
                cx.view.tree_mut().set_prop(w, "ShowScrollBarAfterCount", json!(LONG_LIST));
            }
            crate::menu::view::MenuView::add_child(cx, parent, w, at);
            at = at.map(|a| a + 1);
            cx.visit::<DropMenu, _>(w, |m, cx| m.initialize(cx));
            let me = cx.w;
            let row = self.menus.len() as u32;
            cx.visit::<DropMenu, _>(w, |m, _| m.on_click.add(Handler { owner: me, id: H_ROW + row }));
            self.menus.push(MenuRow {
                key: r.key,
                menu: w,
                values: r.values.iter().map(|(v, _)| *v).collect(),
                multi: r.multi,
                when: r.when,
            });
            cx.visit_dyn(w, |_, cx| DropMenu::update_context(cx, &ctx, Some(0)));
        }
        if let Some(sb) = self.scroll {
            // (a row the pad's focus reaches is scrolled into view)
            let list: Vec<WidgetId> = self
                .rules
                .menu
                .into_iter()
                .chain(self.menus.iter().map(|m| m.menu))
                .map(|w| cx.view.tree().find_in(w, "mainInteractor"))
                .collect();
            batch_set_scroll_box(cx, &list, sb);
        }
    }

    /// A group's header over its rows: the title's face, smaller.
    fn add_header(cx: &mut Cx<'_>, parent: WidgetId, label: &str, first: bool, at: &mut Option<usize>) {
        let top = if first { 0.0 } else { 28.0 };
        let h = plain(
            cx,
            "TextBlock",
            &format!("Header_{}", label.replace(' ', "")),
            json!({
                "Text": { "CultureInvariantString": label },
                "Font": { "FontObject": "PFG", "TypefaceFontName": "NormsCond-ExtraBoldItalic", "Size": 26 },
            }),
            json!({ "Padding": { "Left": 20, "Top": top, "Bottom": 6 } }),
            "VerticalBoxSlot",
        );
        {
            let w = wd(cx, h);
            w.upper = true;
            w.color = HEADER;
        }
        cx.view.tree_mut().insert(parent, h, *at);
        *at = at.map(|a| a + 1);
    }

    /// The lobby whose settings these are, and the page of them shown.
    pub fn bind(&mut self, cx: &mut Cx<'_>, view: LobbyView, page: SettingsPage) {
        self.view = Some(view);
        if self.menus.is_empty() {
            self.page = page;
            let title = find(cx, "TextBlock_37");
            let t = Self::words(cx, &self.page.title);
            wd(cx, title).text = t;
            self.make_rows(cx);
            // a page's own art is no tree's texture: held while the modal is up
            if let Some(art) = self.page.art {
                cx.view.hold_pictures(&self.base.modal_id, [art]);
            }
        }
        self.refresh(cx, Some(view));
    }

    /// The rows again from the lobby's options; interactable for its leader alone.
    pub fn refresh(&mut self, cx: &mut Cx<'_>, view: Option<LobbyView>) {
        if view.is_some() {
            self.view = view;
        }
        let Some(v) = self.view else { return };
        self.rules.refresh(cx, v.leader);
        for m in &self.menus {
            let shown = m.when.is_none_or(|f| f(&v.options)) && (m.key != OptionKey::Rotation || v.online);
            wd(cx, m.menu).vis = if shown { Vis::SelfHitTestInvisible } else { Vis::Collapsed };
            let value = v.options.get(m.key);
            let main = cx.view.tree().find_in(m.menu, "mainInteractor");
            match (value, m.values.first()) {
                (OptionValue::Wheel(o), _) if m.multi => {
                    let (ticked, label) = (pool_ticked(o), pool_label(o));
                    cx.visit::<DropMenu, _>(m.menu, |d, cx| d.set_checked(cx, ticked, &label));
                }
                (OptionValue::Wheel(o), Some(&Pick::Wheel(kind))) => {
                    let key = wheel_id(wheel_now(kind, o));
                    cx.visit::<DropMenu, _>(m.menu, |d, cx| d.set_active_by_id(cx, &key));
                }
                (OptionValue::Dodge(o), Some(&Pick::Dodge(kind))) => {
                    let key = dodge_id(dodge_now(kind, o));
                    cx.visit::<DropMenu, _>(m.menu, |d, cx| d.set_active_by_id(cx, &key));
                }
                (OptionValue::Set(set), _) if m.multi => {
                    let (ticked, label) = (ticked_ids(set), mutators_label(set));
                    cx.visit::<DropMenu, _>(m.menu, |d, cx| d.set_checked(cx, ticked, &label));
                }
                _ => {
                    let key = option_text(value);
                    cx.visit::<DropMenu, _>(m.menu, |d, cx| d.set_active_by_id(cx, &key));
                }
            }
            interactor::set_interactable(cx, main, v.leader);
            if !v.leader {
                cx.visit::<DropMenu, _>(m.menu, |d, cx| d.close(cx));
            }
        }
        let style = usize::from(v.team_style).min(3);
        let art = self.page.art;
        let (bg, fg) = (find(cx, "TeamStyle_BG"), find(cx, "TeamStyle_FG"));
        wd(cx, bg).tex = art.or(MODE_BG[style]).map(str::to_string);
        // (an image with no texture draws white: a page's own art hides the mode's colour blend)
        let f = wd(cx, fg);
        f.vis = if art.is_some() { Vis::Hidden } else { Vis::SelfHitTestInvisible };
        if art.is_none() {
            f.tex = MODE_FG[style].map(str::to_string);
        }
    }

    pub fn update_context(&mut self, cx: &mut Cx<'_>, ctx: &str) {
        self.base.context = ctx.to_string();
        let list = Self::interactors(cx);
        batch_set_context(cx, &list, ctx);
        if let Some(w) = self.rules.menu {
            cx.visit_dyn(w, |_, cx| DropMenu::update_context(cx, ctx, Some(0)));
        }
        for m in &self.menus {
            cx.visit_dyn(m.menu, |_, cx| DropMenu::update_context(cx, ctx, Some(0)));
        }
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
        let title = find(cx, "TextBlock_37");
        let t = Self::words(cx, &self.page.title);
        wd(cx, title).text = t;
        let me = cx.w;
        cx.view.play(me, "EnterAnim", false, 1.0);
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
        self.base.request_dismiss(cx, reason, from_cancel);
    }

    fn get_modal_context(&self) -> String {
        self.base.get_modal_context()
    }
}

impl Controller for CustomGameSettings {
    /// Port: the 2560 x 1440 SizeBox_0 under the ScaleBox is widened or heightened to the page's aspect (fill_page,
    /// as the other full-screen menus), so the blur, the dimmer and the art reach the page's edges.
    fn construct(&mut self, cx: &mut Cx<'_>) {
        let b = find(cx, "SizeBox_0");
        fill_page(cx, b);
    }

    fn tick(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        let b = find(cx, "SizeBox_0");
        fill_page(cx, b);
    }

    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        for n in BUILD_ROWS {
            let w = find(cx, n);
            wd(cx, w).vis = Vis::Collapsed;
        }
        let me = cx.w;
        let done = find(cx, "buttonDone");
        cx.visit::<ButtonMain, _>(done, |b, _| b.on_click.add(Handler { owner: me, id: H_DONE }));
        let close = find(cx, "buttonClose");
        cx.visit::<IconButton, _>(close, |b, _| b.on_click.add(Handler { owner: me, id: H_CLOSE }));
    }

    fn destruct(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        if let Some(sb) = self.scroll {
            cx.view.manager.unregister_scrollbox(sb);
            cx.view.manager.on_scroll.remove(Handler { owner: me, id: H_SCROLL });
        }
        let m = &mut cx.view.manager;
        if m.navigation_start.get(&self.base.context).is_some_and(|h| h.owner == me) {
            m.navigation_start.remove(&self.base.context);
        }
        if self.page.art.is_some() {
            cx.view.release_pictures(&self.base.modal_id);
        }
    }

    fn navigation_start(&mut self, cx: &mut Cx<'_>, _id: u32) -> Option<WidgetId> {
        let v = self.view?;
        if let Some(w) = self.rules.menu {
            return Some(cx.view.tree().find_in(w, "mainInteractor"));
        }
        let first = self.menus.iter().find(|m| m.when.is_none_or(|f| f(&v.options)))?;
        Some(cx.view.tree().find_in(first.menu, "mainInteractor"))
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        match id {
            H_DONE | H_CLOSE => self.request_dismiss(cx, "", false),
            H_RULE => {
                if self.view.is_some_and(|v| v.leader)
                    && let Some((i, _)) = arg.downcast_ref::<(i32, String)>()
                    && let Ok(index) = usize::try_from(*i)
                    && let Some(next) = self.rules.pick(cx, index)
                {
                    cx.emit(self, |c| &c.rules.changed, &next);
                }
            }
            H_SCROLL => {
                let Some((p, _, amount)) = arg.downcast_ref::<(i32, i32, f64)>() else { return };
                if cx.view.manager.get_current_context(*p) != self.base.context {
                    return;
                }
                if let Some(sb) = self.scroll {
                    crate::menu::scroll::scroll_list(cx.view.tree_mut(), sb, *amount);
                }
            }
            id if id >= H_ROW => {
                let Some(row) = self.menus.get((id - H_ROW) as usize) else { return };
                let Some((i, _)) = arg.downcast_ref::<(i32, String)>() else { return };
                let i = *i;
                let leader = self.view.is_some_and(|v| v.leader);
                if leader
                    && i >= 0
                    && let Some(&value) = row.values.get(i as usize)
                {
                    let key = row.key;
                    let value = match (value, self.view.map(|v| v.options.get(key))) {
                        (Pick::Value(OptionValue::Set(click)), Some(OptionValue::Set(now))) if row.multi => {
                            OptionValue::Set(toggled(now, click))
                        }
                        (Pick::Wheel(p), Some(OptionValue::Wheel(now))) => {
                            let Some(o) = wheel_after(now, p) else { return };
                            OptionValue::Wheel(o)
                        }
                        (Pick::Dodge(p), Some(OptionValue::Dodge(now))) => OptionValue::Dodge(dodge_after(now, p)),
                        (Pick::Value(v), _) => v,
                        (Pick::Wheel(_) | Pick::Dodge(_), _) => return,
                    };
                    // (the page's copy takes the change at once: a second click before the lobby's answer toggles
                    // from it)
                    if let Some(v) = &mut self.view {
                        v.options.set(key, value);
                    }
                    // (a switch shows or hides its rows at once)
                    self.refresh(cx, None);
                    cx.emit(self, |c| &c.on_option, &(key, value));
                }
            }
            _ => {}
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
        assert_eq!(p.art, Some("GameMode_AXHard_BG"));
        let room: Vec<OptionKey> = room_page().rows.iter().map(|r| r.key).collect();
        assert_eq!(room, [OptionKey::Public, OptionKey::InvitedOnly]);
        let lab = lab_experimental_page();
        assert_eq!(
            lab.rows.iter().map(|r| r.key).take(9).collect::<Vec<_>>(),
            [
                OptionKey::KoZoom,
                OptionKey::Parry,
                OptionKey::Dodge,
                OptionKey::Dodge,
                OptionKey::Dodge,
                OptionKey::Dodge,
                OptionKey::Dodge,
                OptionKey::Mutators,
                OptionKey::Wheel
            ]
        );
        assert!(lab.rows[7].multi);
        assert_eq!(lab.rows[0].values.len(), 2, "the Lab's KO Zoom is Off / On");
        assert_eq!(
            lab.headers,
            [(0, text::SECTION_MATCH), (1, text::SECTION_DEFENSE), (7, text::MUTATOR), (8, text::CHAOS_WHEEL)]
        );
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
