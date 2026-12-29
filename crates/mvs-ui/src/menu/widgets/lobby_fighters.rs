//! The fighters enabled for Quick Play, or the gameplay mods in a custom lobby.
//! Names and creator pages come from other players. Show plain text, never rich text or automatic links.

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Arc;

use mvs_protocol::fighters::{FighterRow, LobbyMod, ModKey, ModKind, mod_disabled};
use serde_json::json;

use super::common::{ModalBase, fill_page};
use super::controls::buttons::{ButtonMain, ButtonSecondary, IconButton};
use super::controls::interactor::{self, batch_set_context};
use super::controls::{find, wd};
use super::input_binding_modal::CapturePlayersFocus;
use super::lobby_chat::plain;
use super::quick_match_settings::{MODE_BG, MODE_FG};
use crate::bundle::Rgba;
use crate::menu::controller::{Controller, Cx, Event, Handler};
use crate::menu::custom_text as text;
use crate::menu::list_look::{self, BODY_FACE, CREAM, CREAM_DIM, TITLE_FACE};
use crate::menu::lobby::net::NetLobby;
use crate::menu::manager::{Manager, MenuKey, Modal, menu_key};
use crate::menu::online::{FighterPool, SessionView};
use crate::menu::view::MenuView;
use crate::slate::{Vis, WidgetId};

mod board;
mod players;
mod toggles;

pub const CLASS: &str = "LobbyFighters";
pub const MODAL: &str = "lobbyFighters";

fn pool_label(pool: &FighterPool) -> String {
    match pool {
        FighterPool::Checking => text::FIGHTERS_CHECKING.into(),
        FighterPool::Invalid(_) => text::FIGHTERS_INVALID.into(),
        FighterPool::Ready(rows) => text::fighter_pool(rows.len()),
    }
}

/// Both Quick Play and its fighter pick show the same check, including a party member who skipped mode select.
pub fn update_pool_button(cx: &mut Cx<'_>, button: WidgetId) {
    let label = pool_label(&cx.view.session.online.fighter_pool);
    let tree = cx.view.tree();
    if tree.widget(tree.find_in(button, "label")).text != label {
        cx.visit::<ButtonSecondary, _>(button, |b, cx| {
            b.init(cx, &label);
            b.set_label(cx, &label);
            b.set_icon(cx, None);
        });
    }
}

pub fn show_pool(cx: &mut Cx<'_>) {
    let Some(w) = Manager::show_modal(cx, CLASS, MODAL, "", "") else { return };
    cx.visit::<LobbyFighters, _>(w, |m, cx| {
        let pool = cx.view.session.online.fighter_pool.clone();
        m.bind_pool(cx);
        m.set_view(cx, FightersView::pool(&pool));
        m.pool = Some(pool);
    });
}

/// The scroll box's height (the page's units): the settings page's room, less the count's line.
const SCROLL_H: f64 = 560.0;
/// What an arrow key scrolls (`scroll_list`'s units, a stick's amount).
const KEY_STEP: f64 = 12.0;
const BUILD_ROWS: [&str; 4] = ["UI_DropMenu_TeamStyle", "UI_DropMenu_Ringouts", "UI_DropMenu_Time", "Toggle_Hazards"];

const H_DONE: u32 = 1;
const H_CLOSE: u32 = 2;
const H_SCROLL: u32 = 3;
const H_NAV: u32 = 4;
const H_KEY: u32 = 5;

/// Quick Play uses the same scrollable page, with the local fighter details.
struct FightersView {
    rows: Vec<FighterRow>,
    pool_info: (String, String),
}

impl FightersView {
    fn pool(pool: &FighterPool) -> Self {
        let (rows, hint) = match pool {
            FighterPool::Checking => (Vec::new(), String::new()),
            FighterPool::Invalid(why) => (Vec::new(), text::fighter_problem(why)),
            FighterPool::Ready(list) => (list.clone(), text::SHARED_SEARCH.into()),
        };
        Self { rows, pool_info: (pool_label(pool), hint) }
    }
}

/// Keep the scroll position while the same report is open. Names or selected settings may
/// change independently of the files that players have enabled.
#[derive(Debug)]
struct ModsView {
    rows: Arc<[LobbyMod]>,
    more: bool,
    players: Vec<(String, String)>,
    rules: BTreeMap<String, Option<bool>>,
    stages: BTreeMap<String, Option<bool>>,
    editable: bool,
    disabled: Vec<ModKey>,
    at_limit: bool,
}

impl ModsView {
    fn seats(lobby: &NetLobby) -> impl Iterator<Item = (&str, &str)> {
        lobby.rules().teams.iter().flatten().filter(|p| !p.is_bot).map(|p| (p.account_id.as_str(), p.username.as_str()))
    }

    fn new(session: &SessionView, lobby: &NetLobby) -> Self {
        let players = Self::seats(lobby).map(|(id, name)| (id.to_owned(), name.to_owned())).collect();
        let rules = lobby.selected_rules().iter().map(|r| (r.id.clone(), lobby.rule_active(&r.id))).collect();
        Self {
            rows: session.mods.clone(),
            more: session.more_mods,
            players,
            rules,
            stages: lobby.rules().enabled_maps.iter().map(|id| (id.clone(), lobby.stage_active(id))).collect(),
            editable: lobby.am_i_leader() && !lobby.busy,
            disabled: lobby.disabled_mods().to_vec(),
            at_limit: lobby.mod_limit_reached(),
        }
    }

    fn matches(&self, session: &SessionView, lobby: &NetLobby) -> bool {
        Arc::ptr_eq(&self.rows, &session.mods)
            && self.more == session.more_mods
            && self.editable == (lobby.am_i_leader() && !lobby.busy)
            && self.disabled == lobby.disabled_mods()
            && Self::seats(lobby).eq(self.players.iter().map(|(id, name)| (id.as_str(), name.as_str())))
            && self.stages.len() == lobby.rules().enabled_maps.len()
            && lobby.rules().enabled_maps.iter().all(|id| self.stages.get(id) == Some(&lobby.stage_active(id)))
            && self.rules.len() == lobby.selected_rules().len()
            && lobby.selected_rules().iter().all(|r| self.rules.get(&r.id) == Some(&lobby.rule_active(&r.id)))
    }

    /// Keep a switch for disabled mods even after their last owner leaves. A departing
    /// leader's selected rule can also outlive its last copy in the room.
    fn unlisted(&self) -> Vec<LobbyMod> {
        let mut keys = self.disabled.clone();
        for (id, active) in &self.rules {
            if active.is_some() && !mod_disabled(&keys, ModKind::Rule, id) {
                keys.push(ModKey { kind: ModKind::Rule, id: id.clone() });
            }
        }
        keys.into_iter()
            .filter(|k| !self.rows.iter().any(|r| r.kind == k.kind && r.id == k.id))
            .map(|k| LobbyMod {
                kind: k.kind,
                id: k.id,
                unconfirmed: self.players.iter().map(|p| p.0.clone()).collect(),
                ..Default::default()
            })
            .collect()
    }

    fn enabled(&self, row: &LobbyMod) -> bool {
        !mod_disabled(&self.disabled, row.kind, &row.id)
    }

    /// For selected content the lobby checks the settings too. A shared stage can still
    /// be incompatible with the current teams, weather or rules.
    fn confirmed(&self, row: &LobbyMod) -> Option<bool> {
        match row.kind {
            ModKind::Fighter => None,
            ModKind::Stage => self.stages.get(&row.id).copied().flatten(),
            ModKind::Rule => self.rules.get(&row.id).copied().flatten(),
        }
    }

    fn group(&self, row: &LobbyMod) -> Group {
        if !self.enabled(row) {
            Group::Off
        } else if row.lacks.is_empty()
            && row.differs.is_empty()
            && self.confirmed(row).unwrap_or(row.unconfirmed.is_empty())
        {
            Group::Pool
        } else {
            Group::Blocked
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Pool,
    Blocked,
    Off,
}

#[derive(Debug)]
struct ModEntry {
    key: ModKey,
    toggle: Option<toggles::Toggle>,
}

#[derive(Debug, Default)]
pub struct LobbyFighters {
    pub(super) changed: Event<(ModKey, bool)>,
    entries: Vec<ModEntry>,
    board: Option<board::Board>,
    base: ModalBase,
    count: Option<WidgetId>,
    scroll: Option<WidgetId>,
    list: Option<WidgetId>,
    pool: Option<FighterPool>,
    mods: Option<ModsView>,
}

impl LobbyFighters {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<LobbyFighters>::default()
    }

    /// The list, with the mode's art of the settings page (`team_style` an ETeamStyle).
    fn bind_pool(&mut self, cx: &mut Cx<'_>) {
        let style = 0;
        let (bg, fg) = (find(cx, "TeamStyle_BG"), find(cx, "TeamStyle_FG"));
        wd(cx, bg).tex = MODE_BG[style].map(str::to_string);
        wd(cx, fg).tex = MODE_FG[style].map(str::to_string);
        self.make_list(cx);
    }

    fn clear(cx: &mut Cx<'_>, list: WidgetId) {
        for c in cx.view.tree().widget(list).children.clone() {
            MenuView::discard(cx, c);
        }
    }

    fn set_view(&mut self, cx: &mut Cx<'_>, view: FightersView) {
        let Some((count, list)) = self.count.zip(self.list) else { return };
        Self::clear(cx, list);
        let (title, hint) = view.pool_info;
        wd(cx, count).text = title;
        if !hint.is_empty() {
            let w = Self::line(cx, "FighterPoolHint", &hint, BODY_FACE, 22.0, CREAM, [2.0, 22.0]);
            cx.view.tree_mut().add(list, w);
        }
        for fighter in view.rows {
            let title = text::fighter_version(&fighter.name, fighter.version);
            let name = Self::line(cx, "FighterName", &title, TITLE_FACE, 26.0, CREAM, [0.0, 0.0]);
            let id = Self::line(cx, "FighterId", &fighter.id, BODY_FACE, 20.0, CREAM_DIM, [2.0, 0.0]);
            cx.view.tree_mut().add(list, name);
            cx.view.tree_mut().add(list, id);
            let last = if fighter.page.is_empty() {
                id
            } else {
                let page = Self::line(cx, "FighterPage", &fighter.page, BODY_FACE, 20.0, CREAM_DIM, [2.0, 0.0]);
                cx.view.tree_mut().add(list, page);
                page
            };
            wd(cx, last).pad.b = 26.0;
        }
    }

    pub(super) fn set_mods(&mut self, cx: &mut Cx<'_>, lobby: &NetLobby) {
        let Some(session) = cx.view.session.online.session.as_ref() else { return };
        if self.mods.as_ref().is_some_and(|v| v.matches(session, lobby)) {
            return;
        }
        let view = ModsView::new(session, lobby);
        if self.board.is_none() {
            let b = board::Board::make(cx);
            self.register_list(cx, b.scroll, b.list);
            self.board = Some(b);
        }
        let board = self.board.as_ref().expect("the lobby board");
        let list = board.list;
        self.build_mods(cx, list, &view);
        self.mods = Some(view);
    }

    fn build_mods(&mut self, cx: &mut Cx<'_>, list: WidgetId, view: &ModsView) {
        let focused = cx.view.manager.get_currently_focused(0);
        let old = self
            .entries
            .iter()
            .find(|e| e.toggle.as_ref().is_some_and(|t| Some(t.hit) == focused))
            .map(|e| e.key.clone());
        Self::clear(cx, list);
        self.entries.clear();
        let notice = if view.editable && view.at_limit {
            Some(text::MOD_DISABLED_LIMIT)
        } else {
            view.more.then_some(text::MOD_LIMIT_NOTICE)
        };
        if let Some(words) = notice {
            let msg = Self::line(cx, "ModLimit", words, BODY_FACE, 20.0, CREAM_DIM, [0.0, 8.0]);
            cx.view.tree_mut().add(list, msg);
        }
        let inherited = view.unlisted();
        let all = view.rows.iter().chain(&inherited);
        for group in [Group::Pool, Group::Blocked, Group::Off] {
            let rows = all.clone().filter(|row| view.group(row) == group);
            let count = rows.clone().count();
            if count == 0 {
                continue;
            }
            board::heading(cx, list, group, count);
            for (index, row) in rows.enumerate() {
                let line = board::row(cx, list, row, view, group, index);
                let toggle = view.editable.then(|| {
                    let t = toggles::Toggle::add(cx, line, self.entries.len());
                    t.set(cx, view.enabled(row), view.at_limit);
                    t
                });
                let key = ModKey { kind: row.kind, id: row.id.clone() };
                self.entries.push(ModEntry { key, toggle });
            }
        }
        if let Some(board) = &self.board {
            board.resize(cx, self.entries.len(), view.players.len(), notice.is_some());
        }
        if let Some(scroll) = self.scroll {
            let hits: Vec<_> = self.entries.iter().filter_map(|e| e.toggle.as_ref().map(|t| t.hit)).collect();
            toggles::link(cx, &self.base.context, scroll, &hits);
        }
        // Keyboard and D-pad focus follow the mod. A cursor can now be over a
        // different switch, so leave mouse hover to the next hit test.
        if !cx.view.manager.cursor_mode[0]
            && let Some(key) = old
            && let Some(toggle) = self.entries.iter().find(|e| e.key == key).and_then(|e| e.toggle.as_ref())
        {
            Manager::set_focused(cx, toggle.hit);
        }
    }

    /// The count's line and the scroll box under it, in the place of the build's rows over Done; made once.
    fn make_list(&mut self, cx: &mut Cx<'_>) {
        let done = find(cx, "buttonDone");
        let Some(parent) = cx.view.tree().widget(done).parent.filter(|_| self.list.is_none()) else { return };
        let at = cx.view.tree().widget(parent).children.iter().position(|c| *c == done);
        let count = Self::line(cx, "FightersReady", "", TITLE_FACE, 26.0, CREAM, [6.0, 14.0]);
        cx.view.tree_mut().insert(parent, count, at);
        let size = plain(cx, "SizeBox", "FightersScrollSize", json!({}), json!({}), "VerticalBoxSlot");
        wd(cx, size).h_override = SCROLL_H;
        cx.view.tree_mut().insert(parent, size, at.map(|a| a + 1));
        let scroll = plain(cx, "ScrollBox", "FightersScroll", json!({}), json!({}), "SizeBoxSlot");
        cx.view.tree_mut().add(size, scroll);
        let pad = json!({ "Padding": { "Right": 24 } });
        let list = plain(cx, "VerticalBox", "FightersList", json!({}), pad, "ScrollBoxSlot");
        cx.view.tree_mut().add(scroll, list);
        self.count = Some(count);
        self.register_list(cx, scroll, list);
    }

    fn register_list(&mut self, cx: &mut Cx<'_>, scroll: WidgetId, list: WidgetId) {
        let me = cx.w;
        let m = &mut cx.view.manager;
        m.register_scrollbox(scroll);
        m.on_scroll.add(Handler { owner: me, id: H_SCROLL });
        m.on_key_input.add(Handler { owner: me, id: H_KEY });
        (self.scroll, self.list) = (Some(scroll), Some(list));
    }

    /// A line of the page: `gap` is the space over and under it.
    fn line(cx: &mut Cx<'_>, name: &str, words: &str, face: &str, size: f64, color: Rgba, gap: [f64; 2]) -> WidgetId {
        let w = plain(
            cx,
            "TextBlock",
            name,
            json!({
                "Text": { "CultureInvariantString": words },
                "Font": { "FontObject": "PFG", "TypefaceFontName": face, "Size": size },
                "AutoWrapText": true,
            }),
            json!({ "Padding": { "Left": 20, "Top": gap[0], "Bottom": gap[1] } }),
            "VerticalBoxSlot",
        );
        let x = wd(cx, w);
        x.color = color;
        x.vis = Vis::HitTestInvisible;
        w
    }

    fn interactors(cx: &Cx<'_>) -> Vec<WidgetId> {
        let t = cx.view.tree();
        vec![
            find(cx, "contextInteractor"),
            t.find_in(find(cx, "buttonDone"), "UI_Interactor"),
            t.find_in(find(cx, "buttonClose"), "UI_Interactor"),
        ]
    }

    fn scroll(&self, cx: &mut Cx<'_>, player: i32, amount: f64) {
        if cx.view.manager.get_current_context(player) != self.base.context {
            return;
        }
        if let Some(sb) = self.scroll {
            crate::menu::scroll::scroll_list(cx.view.tree_mut(), sb, amount);
        }
    }
}

impl Modal for LobbyFighters {
    fn pre_show(&mut self, cx: &mut Cx<'_>, id: &str) {
        self.base.pre_show(cx, id);
    }

    fn post_show(&mut self, cx: &mut Cx<'_>, _instructions: &str, _extra_data: &str) {
        let title = find(cx, "TextBlock_37");
        wd(cx, title).text = text::CUSTOM_FIGHTERS.to_owned();
        let me = cx.w;
        cx.view.play(me, "EnterAnim", false, 1.0);
        let guid = cx.view.manager.new_guid();
        self.base.context.clone_from(&guid);
        let list = Self::interactors(cx);
        batch_set_context(cx, &list, &guid);
        let cap = find(cx, "UI_CapturePlayersFocus");
        cx.visit::<CapturePlayersFocus, _>(cap, |c, cx| {
            c.update_context(cx, &guid);
            c.focus(cx);
        });
        cx.view.manager.navigation_start.insert(guid, Handler { owner: me, id: H_NAV });
        let ctx = find(cx, "contextInteractor");
        interactor::set_focused(cx, ctx, true);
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

impl Controller for LobbyFighters {
    fn construct(&mut self, cx: &mut Cx<'_>) {
        let b = find(cx, "SizeBox_0");
        fill_page(cx, b);
    }

    fn tick(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        let b = find(cx, "SizeBox_0");
        fill_page(cx, b);
        if self.pool.as_ref().is_some_and(|p| p != &cx.view.session.online.fighter_pool) {
            let pool = cx.view.session.online.fighter_pool.clone();
            self.set_view(cx, FightersView::pool(&pool));
            self.pool = Some(pool);
        }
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
        let m = &mut cx.view.manager;
        if let Some(sb) = self.scroll {
            m.unregister_scrollbox(sb);
        }
        m.on_scroll.remove(Handler { owner: me, id: H_SCROLL });
        m.on_key_input.remove(Handler { owner: me, id: H_KEY });
        if m.navigation_start.get(&self.base.context).is_some_and(|h| h.owner == me) {
            m.navigation_start.remove(&self.base.context);
        }
    }

    fn navigation_start(&mut self, cx: &mut Cx<'_>, _id: u32) -> Option<WidgetId> {
        for entry in &self.entries {
            if let Some(t) = &entry.toggle
                && Manager::is_navigation_candidate(cx, Some(t.hit))
            {
                return Some(t.hit);
            }
        }
        Some(cx.view.tree().find_in(find(cx, "buttonDone"), "UI_Interactor"))
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        match id {
            H_DONE | H_CLOSE => self.request_dismiss(cx, "", false),
            H_SCROLL => {
                if let Some(&(p, _, amount)) = arg.downcast_ref::<(i32, i32, f64)>() {
                    self.scroll(cx, p, amount);
                }
            }
            // The read-only list uses the arrows for scrolling. Host rows use normal menu navigation.
            H_KEY if self.mods.as_ref().is_none_or(|v| !v.editable) => {
                let Some((p, key)) = arg.downcast_ref::<(i32, String)>() else { return };
                match menu_key(key) {
                    Some(MenuKey::Up) => self.scroll(cx, *p, KEY_STEP),
                    Some(MenuKey::Down) => self.scroll(cx, *p, -KEY_STEP),
                    _ => {}
                }
            }
            id if id >= toggles::FIRST => {
                let id = id - toggles::FIRST;
                let Some(entry) = self.entries.get((id / toggles::EVENTS) as usize) else { return };
                let Some(t) = &entry.toggle else { return };
                match id % toggles::EVENTS {
                    toggles::CLICK => {
                        let Some(view) = &self.mods else { return };
                        let enabled = view.disabled.contains(&entry.key);
                        if view.editable && (enabled || !view.at_limit) {
                            let request = (entry.key.clone(), enabled);
                            cx.emit(self, |m| &m.changed, &request);
                        }
                    }
                    toggles::FOCUS => t.focus(cx, true),
                    _ => t.focus(cx, false),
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
    fn only_a_checked_empty_pool_shows_the_original_roster() {
        let checking = FighterPool::Checking;
        let invalid = FighterPool::Invalid("Missing demo".into());
        let original = FighterPool::Ready(Vec::new());
        assert_eq!(pool_label(&checking), text::FIGHTERS_CHECKING);
        assert_eq!(pool_label(&invalid), text::FIGHTERS_INVALID);
        assert!(FightersView::pool(&invalid).pool_info.1.contains("Missing demo"));
        assert_eq!(pool_label(&original), text::ORIGINAL_POOL);
        let demo = mvs_protocol::fighters::FighterRow { id: "demo".into(), name: "One".into(), ..Default::default() };
        let pool = FighterPool::Ready(vec![demo.clone()]);
        assert_eq!(pool_label(&pool), text::fighter_pool(1));
        assert_eq!(FightersView::pool(&pool).rows, [demo]);
    }
}
