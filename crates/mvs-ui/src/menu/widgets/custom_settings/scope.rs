//! The Fighters tab's audience and the player drop-down, above the scrolling rows.
use super::*;
use mvs_protocol::lobby_rules::{LobbyRules, LobbyStyle};
use std::hash::{DefaultHasher, Hash, Hasher};

pub(super) const BASE: u32 = H_ROW + 3 * 4096;
const PLAYER: u8 = 5;
const MENU: u32 = 0x101528;
const SELECTED: u32 = 0x96edeb;

/// Player numbers follow match order, which interleaves players from different columns.
/// Keep a short display name on the copyable view so a player can identify their slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::menu::widgets) struct PlayerSlot {
    identity: u64,
    team: u8,
    name: [u8; 32],
}

pub(in crate::menu::widgets) fn players(rules: &LobbyRules) -> [Option<PlayerSlot>; 8] {
    let ordered = rules.match_order();
    std::array::from_fn(|i| {
        let &(p, match_team) = ordered.get(i)?;
        let team = if rules.team_style == LobbyStyle::FreeForAll {
            0
        } else {
            rules.match_team(u8::try_from(match_team).ok()?) + 1
        };
        let mut name = [0; 32];
        let text = &p.username;
        let end = text.floor_char_boundary(name.len().min(text.len()));
        name[..end].copy_from_slice(&text.as_bytes()[..end]);
        let mut id = DefaultHasher::new();
        p.account_id.hash(&mut id);
        Some(PlayerSlot { identity: id.finish(), team, name })
    })
}

#[derive(Clone, Copy, Debug, Default)]
pub(in crate::menu::widgets::custom_settings) struct Selection {
    pub(in crate::menu::widgets::custom_settings) scope: u8,
    pub(in crate::menu::widgets::custom_settings) open: bool,
    last_player: u8,
}

impl Selection {
    pub(in crate::menu::widgets::custom_settings) fn name(scope: u8) -> String {
        match scope {
            0 => words::EVERYONE.into(),
            1..=4 => words::team(scope),
            _ => words::player(scope - 4),
        }
    }

    pub(super) fn reset_label(self) -> String {
        if self.scope == 0 { words::RESET.into() } else { words::reset_scope(&Self::name(self.scope)) }
    }

    pub(in crate::menu::widgets::custom_settings) fn team(v: &LobbyView, scope: u8) -> u8 {
        if scope < PLAYER {
            return 0;
        }
        v.players[usize::from(scope - PLAYER)].map_or(0, |p| p.team)
    }

    pub(in crate::menu::widgets::custom_settings) fn available(v: &LobbyView, scope: u8) -> bool {
        match scope {
            0 => true,
            1..=4 => v.team_style != 2 && scope <= v.options.teams,
            _ => v.players[usize::from(scope - PLAYER)].is_some() || v.options.physics.has_scope(scope),
        }
    }

    pub(in crate::menu::widgets::custom_settings) fn select(&mut self, scope: u8) {
        self.open = false;
        self.scope = scope;
        if scope >= PLAYER {
            self.last_player = scope;
        }
    }

    /// A player joining or switching teams can renumber the slots while this tab is open.
    pub(in crate::menu::widgets::custom_settings) fn follow(&mut self, old: &LobbyView, next: &LobbyView) {
        if self.last_player < PLAYER || old.players == next.players {
            return;
        }
        let prior = old.players[usize::from(self.last_player - PLAYER)];
        let slot = (PLAYER..=12).find(|&slot| {
            let new = next.players[usize::from(slot - PLAYER)];
            prior.zip(new).is_some_and(|(a, b)| a.identity == b.identity)
        });
        self.last_player = slot.unwrap_or_default();
        if self.scope >= PLAYER {
            self.select(self.last_player);
        }
    }

    pub(in crate::menu::widgets::custom_settings) fn sync(&mut self, v: &LobbyView) {
        if !Self::available(v, self.scope) {
            self.select(0);
        }
        if self.last_player < PLAYER || !Self::available(v, self.last_player) {
            self.last_player = (PLAYER..=12).find(|&s| Self::available(v, s)).unwrap_or(0);
            if self.last_player == 0 {
                self.open = false;
            }
        }
    }
}

#[derive(Debug)]
pub(in crate::menu::widgets::custom_settings) struct Picker {
    pub(super) pane: Pane,
    open: bool,
}

impl Picker {
    pub(super) fn new(cx: &mut Cx<'_>, parent: WidgetId) -> Self {
        Self { pane: Pane::new(cx, parent, BASE), open: false }
    }

    pub(in crate::menu::widgets::custom_settings) fn first(&self) -> Option<WidgetId> {
        self.pane.hits[..self.pane.used]
            .iter()
            .find(|h| matches!(h.action, Action::Select(n) if n >= PLAYER))
            .map(|h| h.hit)
    }

    pub(super) fn update_focus(&self, cx: &mut Cx<'_>, focused: Option<WidgetId>) {
        // The first target of an open list only catches outside clicks.
        let outside = self.open && self.pane.hits.first().is_some_and(|h| Some(h.hit) == focused);
        self.pane.update_focus(cx, if outside { None } else { focused });
    }

    pub(super) fn paint(&mut self, cx: &mut Cx<'_>, m: &Model<'_>, ctx: &str, fixed: &Pane, body: &Pane) {
        let was_open = self.open;
        self.open = m.tab == Tab::Fighters && m.picker.open;
        let pane = &mut self.pane;
        pane.clear(cx);
        if m.tab == Tab::Fighters {
            let right = RIGHT + extra_width(cx);
            let teams = if m.view.team_style == 2 { 0 } else { m.view.options.teams };
            let player = m.picker.last_player;
            let drop_width = if player == 0 { 0. } else { 154. };
            let mut x = right - drop_width - 140. - f64::from(teams) * 112.;
            if self.open {
                // Keep the lobby sidebar clickable while shielding the settings underneath.
                let sidebar = 95.;
                pane.target(cx, [sidebar, 0., W + extra_width(cx) - sidebar, H + extra_height(cx)], Action::Players);
            }
            Pane::paint_fill(cx, pane.background, [x - 3., 221., right - x + 6., 48.], MENU);
            for scope in 0..=teams {
                let w = if scope == 0 { 140. } else { 112. };
                let rect = [x, 224., w, 42.];
                let selected = scope == m.picker.scope;
                if selected {
                    pane.fill(cx, rect, SELECTED);
                } else {
                    pane.fill(cx, rect, MENU);
                }
                pane.line(
                    cx,
                    rect,
                    &Selection::name(scope).to_uppercase(),
                    19.,
                    if selected { DARK } else { WHITE },
                    true,
                );
                if !self.open {
                    pane.target(cx, rect, Action::Select(scope));
                }
                x += w;
            }
            if player != 0 {
                let active = m.picker.scope >= PLAYER;
                let fg = if active { DARK } else { WHITE };
                let rect = [x, 224., drop_width, 42.];
                pane.fill(cx, rect, CYAN);
                pane.fill(cx, [x + 2., 226., drop_width - 4., 38.], if active { SELECTED } else { BUTTON });
                pane.line(cx, [x, 224., drop_width - 26., 42.], &Selection::name(player).to_uppercase(), 19., fg, true);
                pane.picture(cx, [right - 32., 232., 22., 22.], "ui_icons_downarrow", fg, 1.);
                if self.open {
                    Self::options(cx, pane, m, right);
                } else {
                    pane.target(cx, rect, Action::Players);
                }
            }
        }
        pane.finish(cx, ctx, None);
        if self.open {
            for list in [fixed, body] {
                for h in &list.hits[..list.used] {
                    interactor::set_interactable(cx, h.hit, false);
                }
            }
        }
        if let Some(h) = pane.hits.first()
            && let Some(s) = cx.view.manager.interactor_mut(h.hit)
        {
            s.navigable = !self.open;
        }
        if self.open != was_open && !cx.view.manager.cursor_mode[0] {
            let open = self.open;
            if let Some(h) = pane.hits[..pane.used].iter().find(|h| match h.action {
                Action::Select(n) => open && n == m.picker.last_player,
                Action::Players => !open,
                _ => false,
            }) {
                crate::menu::manager::Manager::set_focused(cx, h.hit);
            }
        }
    }

    fn options(cx: &mut Cx<'_>, pane: &mut Pane, m: &Model<'_>, right: f64) {
        let mut y = 269.;
        let left = right - 342.;
        for n in (PLAYER..=12).filter(|&n| Selection::available(&m.view, n)) {
            let area = [left, y, 342., 50.];
            let selected = m.picker.scope == n;
            pane.fill(cx, area, MENU);
            pane.fill(cx, [left + 2., y + 1., 338., 48.], if selected { SELECTED } else { BUTTON });
            pane.line(
                cx,
                [left + 16., y, 104., 50.],
                &Selection::name(n),
                20.,
                if selected { DARK } else { WHITE },
                false,
            );
            if let Some(p) = m.view.players[usize::from(n - PLAYER)] {
                let name = std::str::from_utf8(&p.name).unwrap_or_default().trim_end_matches('\0');
                pane.line(cx, [left + 128., y, 196., 50.], name, 19., if selected { DARK } else { MUTED }, false);
            }
            pane.target(cx, area, Action::Select(n));
            y += 50.;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_tracks_match_slots_but_uses_lobby_columns_for_team_rules() {
        let mut rules = LobbyRules::new();
        for team in [0, 1, 1] {
            rules.add_bot(team, "", "", 2);
        }
        let slots = players(&rules);
        assert_eq!(slots.map(|slot| slot.map(|p| p.team)), [Some(2), Some(1), Some(2), None, None, None, None, None]);
        rules.team_style = LobbyStyle::FreeForAll;
        assert!(players(&rules).iter().flatten().all(|slot| slot.team == 0));
    }
}
