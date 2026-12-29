//! The lobby leader's downloaded rules. Keep selections by exact reference across the match,
//! independently of the built-in mutator checklist and the order of local installations.
use mvs_protocol::agreement::{MAX_RULES, RuleRef};
use mvs_protocol::lobby_rules::{LobbyRules, LobbyStyle};

use super::{Cx, Event, text};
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
    pub selected: Vec<RuleRef>,
    active: Vec<Option<bool>>,
    pub changed: Event<Vec<RuleRef>>,
}

impl RuleMenu {
    pub fn sync(&mut self, lobby: &crate::menu::lobby::Lobby) {
        self.selected = lobby.selected_rules().to_vec();
        self.active = self.selected.iter().map(|r| lobby.net().map_or(Some(true), |n| n.rule_active(&r.id))).collect();
    }
    pub fn status(&self, id: &str) -> &'static str {
        match self.selected.iter().position(|r| r.id == id).and_then(|i| self.active.get(i).copied()).flatten() {
            Some(true) => text::ON,
            Some(false) => text::room::SKIPPED,
            None => text::room::CHECKING,
        }
    }

    pub fn pick(&mut self, cx: &mut Cx<'_>, index: usize) -> Option<Vec<RuleRef>> {
        let Some(next) = cx.view.rule_library.after(&self.selected, index) else {
            crate::menu::manager::Manager::show_notification(
                cx,
                crate::menu::manager::NotificationParams { title: text::RULE_LIMIT.into(), ..Default::default() },
            );
            return None;
        };
        self.active.clear();
        self.selected.clone_from(&next);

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
