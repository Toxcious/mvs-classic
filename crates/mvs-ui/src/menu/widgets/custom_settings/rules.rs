//! The lobby leader's downloaded rules. Keep selections by exact reference across the match,
//! independently of the built-in mutator checklist and the order of local installations.
use mvs_protocol::agreement::{MAX_RULES, RuleRef};
use mvs_protocol::lobby_rules::{LobbyRules, LobbyStyle};

use super::{Cx, DropMenu, Event, Handler, LONG_LIST, WidgetId, drop_menu_like, interactor, json, text};
use crate::menu::widgets::controls::drop_menu::own_item;

#[derive(Clone, Debug)]
pub struct RuleChoice {
    pub reference: RuleRef,
    pub name: String,
    pub mode: bool,
    pub zone: Option<String>,
}

pub struct RuleLibrary {
    pub choices: Vec<RuleChoice>,
    /// Ask the installed catalog about required zones on a map, including hazard restrictions.
    pub supports: fn(&[RuleRef], &str) -> bool,
}

impl Default for RuleLibrary {
    fn default() -> Self {
        Self { choices: Vec::new(), supports: |rules, _| rules.is_empty() }
    }
}

impl RuleLibrary {
    fn find(&self, r: &RuleRef) -> Option<&RuleChoice> {
        self.choices.iter().find(|c| &c.reference == r)
    }

    pub fn blocker(&self, selected: &[RuleRef], lobby: &LobbyRules) -> Option<&'static str> {
        if selected.is_empty() {
            return None;
        }
        if selected.iter().any(|r| self.find(r).is_some_and(|c| c.mode))
            && (lobby.team_style != LobbyStyle::Versus
                || lobby.options.teams != 2
                || lobby.options.stocks
                || lobby.match_duration == 0)
        {
            return Some(text::RULE_MODE_REQUIRES);
        }
        if lobby.enabled_maps.iter().any(|map| !(self.supports)(selected, map)) {
            return Some(text::RULE_MAP_REQUIRES);
        }
        None
    }

    /// Selecting a different mode replaces only the previous mode. A fifth simultaneous rule is refused.
    fn after(&self, selected: &[RuleRef], index: usize) -> Option<Vec<RuleRef>> {
        if index == 0 {
            return Some(Vec::new());
        }
        let picked = self.choices.get(index - 1)?;
        let mut next = selected.to_vec();
        if let Some(at) = selected.iter().position(|r| r == &picked.reference) {
            next.remove(at);
        } else {
            next.retain(|r| r.id != picked.reference.id && !(picked.mode && self.find(r).is_some_and(|c| c.mode)));
            if next.len() >= MAX_RULES {
                return None;
            }
            next.push(picked.reference.clone());
            next.sort_by(|a, b| a.id.cmp(&b.id));
        }
        Some(next)
    }
}

#[derive(Debug, Default)]
pub(in crate::menu::widgets) struct RuleMenu {
    pub menu: Option<WidgetId>,
    pub selected: Vec<RuleRef>,
    pub changed: Event<Vec<RuleRef>>,
}

impl RuleMenu {
    pub fn build(&mut self, cx: &mut Cx<'_>, like: WidgetId, parent: WidgetId, ctx: &str) {
        let choices = &cx.view.rule_library.choices;
        if self.changed.handlers().is_empty() || (choices.is_empty() && self.selected.is_empty()) {
            return;
        }
        // A colon cannot occur in a package ID. A rule named "clear" remains selectable.
        let mut items = vec![own_item(text::RULE_CLEAR, ":clear")];
        for r in choices {
            let label = text::rule_choice(&r.name, r.mode, r.zone.as_deref());
            items.push(own_item(&label, &r.reference.id));
        }
        let n = items.len();
        let Some(w) = drop_menu_like(cx, like, "Option_CustomRules", text::RULE_PICK, items) else { return };
        super::CustomGameSettings::add_header(cx, parent, text::RULE_SECTION, true, &mut None);
        if n > LONG_LIST {
            cx.view.tree_mut().set_prop(w, "EnableScrollBar", true.into());
            cx.view.tree_mut().set_prop(w, "ShowScrollBarAfterCount", json!(LONG_LIST));
        }
        crate::menu::view::MenuView::add_child(cx, parent, w, None);
        let owner = cx.w;
        cx.visit::<DropMenu, _>(w, |m, cx| {
            m.initialize(cx);
            m.on_click.add(Handler { owner, id: super::H_RULE });
            DropMenu::update_context(cx, ctx, Some(0));
        });
        self.menu = Some(w);
    }

    pub fn refresh(&self, cx: &mut Cx<'_>, leader: bool) {
        let Some(w) = self.menu else { return };
        let choices = &cx.view.rule_library;
        let ids: Vec<_> = self.selected.iter().filter_map(|r| choices.find(r).map(|_| r.id.clone())).collect();
        let label = match self.selected.as_slice() {
            [] => text::OFF.to_string(),
            _ if ids.len() != self.selected.len() => text::RULE_UNAVAILABLE.to_string(),
            [only] => choices.find(only).map_or_else(|| only.id.clone(), |r| r.name.clone()),
            many => text::rule_count(many.len()),
        };
        let main = cx.view.tree().find_in(w, "mainInteractor");
        interactor::set_interactable(cx, main, leader);
        cx.visit::<DropMenu, _>(w, |m, cx| {
            m.set_checked(cx, ids, &label);
            if !leader {
                m.close(cx);
            }
        });
    }

    pub fn pick(&mut self, cx: &mut Cx<'_>, index: usize) -> Option<Vec<RuleRef>> {
        let Some(next) = cx.view.rule_library.after(&self.selected, index) else {
            crate::menu::manager::Manager::show_notification(
                cx,
                crate::menu::manager::NotificationParams { title: text::RULE_LIMIT.into(), ..Default::default() },
            );
            return None;
        };
        self.selected.clone_from(&next);
        self.refresh(cx, true);
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> RuleLibrary {
        let choices = ["snow", "acid", "fire", "earth", "west", "east"]
            .into_iter()
            .enumerate()
            .map(|(i, id)| RuleChoice {
                name: id.into(),
                reference: RuleRef {
                    id: id.into(),
                    revision: "a".repeat(64),
                    settings: vec![i32::try_from(i).unwrap()],
                },
                mode: i >= 4,
                zone: None,
            })
            .collect();
        RuleLibrary { choices, supports: |_, map| map == "supported" }
    }

    #[test]
    fn swapping_modes_preserves_sorted_mutators_and_their_settings() {
        let lib = catalog();
        let mut picks = vec![];
        for i in [1, 5, 2, 4, 6] {
            picks = lib.after(&picks, i).unwrap();
        }
        assert_eq!(picks.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["acid", "earth", "east", "snow"]);
        assert_eq!(picks[2].settings, [5]);
        assert!(lib.after(&picks, 3).is_none());
        assert_eq!(lib.after(&picks, 2).unwrap().len(), 3);
        assert!(lib.after(&picks, 0).unwrap().is_empty());
        let mut lobby = LobbyRules::new();
        lobby.enabled_maps = vec!["supported".into()];
        assert_eq!(lib.blocker(&picks, &lobby), None);
        lobby.options.stocks = true;
        assert_eq!(lib.blocker(&picks, &lobby), Some(text::RULE_MODE_REQUIRES));
        lobby.options.stocks = false;
        lobby.enabled_maps.push("no-zone".into());
        assert_eq!(lib.blocker(&picks, &lobby), Some(text::RULE_MAP_REQUIRES));
    }
}
