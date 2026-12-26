//! The fighters enabled for Quick Play, a lobby's roster and the changes needed to join.
//! Names and creator pages come from other players. Show plain text, never rich text or automatic links.

use std::any::Any;

use mvs_protocol::fighters::{FighterRow, LobbyFighter};
use serde_json::json;

use super::common::{ModalBase, fill_page};
use super::controls::buttons::{ButtonMain, ButtonSecondary, IconButton};
use super::controls::interactor::{self, batch_set_context};
use super::controls::{find, wd};
use super::input_binding_modal::CapturePlayersFocus;
use super::lobby_chat::plain;
use super::quick_match_settings::{MODE_BG, MODE_FG};
use crate::bundle::Rgba;
use crate::menu::controller::{Controller, Cx, Handler};
use crate::menu::custom_text as text;
use crate::menu::list_look::{BODY_FACE, CREAM, CREAM_DIM, TITLE_FACE};
use crate::menu::manager::{Manager, MenuKey, Modal, menu_key};
use crate::menu::online::FighterPool;
use crate::menu::view::MenuView;
use crate::slate::{Vis, WidgetId};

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
        m.bind(cx, FightersView::pool(&pool), 0);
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Ready,
    Enable,
    Update,
    Disable,
}

/// Once admitted everyone has the same gameplay. On rejection show only changes this player can make.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FightersView {
    rows: Vec<(FighterRow, Action)>,
    pool_info: Option<(String, String)>,
}

impl FightersView {
    fn pool(pool: &FighterPool) -> Self {
        let (rows, hint) = match pool {
            FighterPool::Checking => (Vec::new(), String::new()),
            FighterPool::Invalid(why) => {
                (Vec::new(), format!("{} {}", text::fighter_problem(why), text::RESTORE_ORIGINAL))
            }
            FighterPool::Ready(list) if list.is_empty() => (Vec::new(), text::ORIGINAL_SEARCH.into()),
            FighterPool::Ready(list) => (
                list.iter().map(|r| (r.clone(), Action::Ready)).collect(),
                format!("{} {}", text::CUSTOM_SEARCH, text::RESTORE_ORIGINAL),
            ),
        };
        Self { rows, pool_info: Some((pool_label(pool), hint)) }
    }

    pub fn ready(list: &[LobbyFighter]) -> Self {
        Self { rows: list.iter().map(|r| (r.fighter.clone(), Action::Ready)).collect(), pool_info: None }
    }

    pub fn changes(list: &[LobbyFighter], enabled: &[FighterRow]) -> Option<Self> {
        let mut rows = Vec::new();
        for row in list {
            let required = &row.fighter;
            let action = match enabled.iter().find(|f| f.id == required.id) {
                None => Action::Enable,
                Some(local) if local.play != required.play => Action::Update,
                Some(_) => continue,
            };
            rows.push((required.clone(), action));
        }
        for f in enabled {
            if !list.iter().any(|r| r.fighter.id == f.id) {
                rows.push((f.clone(), Action::Disable));
            }
        }
        (!rows.is_empty()).then_some(Self { rows, pool_info: None })
    }

    pub fn matches(&self, list: &[LobbyFighter]) -> bool {
        self.rows.iter().map(|(f, _)| f).eq(list.iter().map(|r| &r.fighter))
    }
}

#[derive(Debug, Default)]
pub struct LobbyFighters {
    base: ModalBase,
    count: Option<WidgetId>,
    scroll: Option<WidgetId>,
    list: Option<WidgetId>,
    pool: Option<FighterPool>,
}

impl LobbyFighters {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<LobbyFighters>::default()
    }

    /// The list, with the mode's art of the settings page (`team_style` an ETeamStyle).
    pub fn bind(&mut self, cx: &mut Cx<'_>, view: FightersView, team_style: u8) {
        let style = usize::from(team_style).min(3);
        let (bg, fg) = (find(cx, "TeamStyle_BG"), find(cx, "TeamStyle_FG"));
        wd(cx, bg).tex = MODE_BG[style].map(str::to_string);
        wd(cx, fg).tex = MODE_FG[style].map(str::to_string);
        self.make_list(cx);
        self.set_view(cx, view);
    }

    pub fn set_view(&mut self, cx: &mut Cx<'_>, view: FightersView) {
        let Some((count, list)) = self.count.zip(self.list) else { return };
        for c in cx.view.tree().widget(list).children.clone() {
            MenuView::discard(cx, c);
        }
        let title = if let Some((title, hint)) = view.pool_info {
            if !hint.is_empty() {
                let w = Self::line(cx, "FighterPoolHint", &hint, BODY_FACE, 22.0, CREAM, [2.0, 22.0]);
                cx.view.tree_mut().add(list, w);
            }
            title
        } else if view.rows.iter().any(|(_, action)| *action != Action::Ready) {
            text::FIGHTER_CHANGES.to_owned()
        } else {
            text::fighters_ready(view.rows.len())
        };
        wd(cx, count).text = title;
        for (row, action) in view.rows {
            Self::add_row(cx, list, row, action);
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
        let me = cx.w;
        let m = &mut cx.view.manager;
        m.register_scrollbox(scroll);
        m.on_scroll.add(Handler { owner: me, id: H_SCROLL });
        m.on_key_input.add(Handler { owner: me, id: H_KEY });
        (self.count, self.scroll, self.list) = (Some(count), Some(scroll), Some(list));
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

    fn add_row(cx: &mut Cx<'_>, list: WidgetId, row: FighterRow, action: Action) {
        let title = text::fighter_version(&row.name, row.version);
        let mut lines = vec![("FighterName", title, TITLE_FACE, 26.0, CREAM, 0.0)];
        let words = match action {
            Action::Ready => None,
            Action::Enable => Some(text::FIGHTER_ENABLE),
            Action::Update => Some(text::FIGHTER_UPDATE),
            Action::Disable => Some(text::FIGHTER_DISABLE),
        };
        if let Some(words) = words {
            lines.push(("FighterAction", words.to_owned(), BODY_FACE, 22.0, CREAM, 2.0));
        }
        lines.push(("FighterId", row.id, BODY_FACE, 20.0, CREAM_DIM, 2.0));
        if action != Action::Disable && !row.page.is_empty() {
            lines.push(("FighterPage", row.page, BODY_FACE, 20.0, CREAM_DIM, 2.0));
        }
        let last = lines.len() - 1;
        for (i, (name, words, face, size, color, top)) in lines.into_iter().enumerate() {
            let w = Self::line(cx, name, &words, face, size, color, [top, if i == last { 26.0 } else { 0.0 }]);
            cx.view.tree_mut().add(list, w);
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
            // (the rows take no focus: the arrows and the pad's cross scroll them)
            H_KEY => {
                let Some((p, key)) = arg.downcast_ref::<(i32, String)>() else { return };
                match menu_key(key) {
                    Some(MenuKey::Up) => self.scroll(cx, *p, KEY_STEP),
                    Some(MenuKey::Down) => self.scroll(cx, *p, -KEY_STEP),
                    _ => {}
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
        assert!(FightersView::pool(&invalid).pool_info.unwrap().1.contains("Missing demo"));
        assert_eq!(pool_label(&original), text::ORIGINAL_POOL);
        let demo = FighterRow { id: "demo".into(), name: "One".into(), ..Default::default() };
        let pool = FighterPool::Ready(vec![demo.clone()]);
        assert_eq!(pool_label(&pool), text::fighter_pool(1));
        assert_eq!(FightersView::pool(&pool).rows, [(demo, Action::Ready)]);
    }

    #[test]
    fn only_gameplay_differences_need_a_change() {
        let row = |id: &str| FighterRow { id: id.into(), play: "a".repeat(64), ..Default::default() };
        let list = ["new", "updated", "same"].map(|id| LobbyFighter { fighter: row(id), ..Default::default() });
        let mut enabled = [row("same"), row("updated"), row("extra")];
        enabled[0].name = "Another name".into();
        enabled[0].version = 3;
        enabled[1].play = "b".repeat(64);
        let view = FightersView::changes(&list, &enabled).unwrap();
        let rows: Vec<_> = view.rows.iter().map(|(r, a)| (r.id.as_str(), *a)).collect();
        assert_eq!(rows, [("new", Action::Enable), ("updated", Action::Update), ("extra", Action::Disable)]);
        assert!(FightersView::changes(&list[2..], &enabled[..1]).is_none());
        assert_eq!(FightersView::changes(&[], &enabled).unwrap().rows.len(), 3);
    }
}
