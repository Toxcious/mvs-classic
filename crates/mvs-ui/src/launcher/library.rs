//! Keyboard navigation uses the same controls and checks as clicks in either launcher layout.
use super::{Action, Canvas, LibraryAction, ModTab, Model, PageState, Pointer, draw::GOLD};

pub(super) const TABS: &[ModTab] = &[
    #[cfg(feature = "custom-fighters")]
    ModTab::Fighters,
    ModTab::Cosmetics,
    ModTab::Stages,
    ModTab::Rules,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Key {
    #[default]
    None,
    Toggle,
    Remove,
    Confirm,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Cursor {
    /// Master switch at zero, then the rows in their visible order.
    pub at: Option<usize>,
    pub key: Key,
    reveal: bool,
    pub adjust: f32,
}

impl Cursor {
    pub fn reveal(&mut self, index: usize) {
        self.at = Some(index);
        self.reveal = true;
    }

    pub fn hit(&self, index: usize, key: Key) -> bool {
        self.at == Some(index) && self.key == key
    }

    pub fn mark(&mut self, c: &mut Canvas, index: usize, x: f32, y: f32, h: f32) {
        if self.at != Some(index) {
            return;
        }
        c.solid([x - 4., y + 3., 3., h - 6.], GOLD, 1.);
        if std::mem::take(&mut self.reveal) {
            let [_, top, _, bottom] = c.p.clip;
            let top = top / c.s;
            let bottom = bottom / c.s;
            self.adjust = if y < top || h >= bottom - top { y - top } else { (y + h - bottom).max(0.) };
        }
    }
}

impl PageState {
    /// Installation can finish while another tab is open or the player is at the foot of a long list.
    pub fn review_changed(&mut self, m: &Model) -> bool {
        let waiting = TABS.iter().find_map(|&tab| {
            let swap = match tab {
                #[cfg(feature = "custom-fighters")]
                ModTab::Fighters => m.fighters.replace.as_ref(),
                ModTab::Stages => m.stages.replace.as_ref(),
                ModTab::Rules => m.rules.replace.as_ref(),
                _ => None,
            };
            swap.map(|value| (tab, value))
        });
        let Some((tab, swap)) = waiting else {
            self.mod_review = None;
            return false;
        };
        if self.mod_review.as_ref().is_some_and(|(t, s)| *t == tab && s == swap) {
            return false;
        }
        self.mod_review = Some((tab, swap.clone()));
        self.select_mod_tab(tab);
        true
    }

    pub fn select_mod_tab(&mut self, tab: ModTab) {
        self.mod_tab = if TABS.contains(&tab) { tab } else { ModTab::Cosmetics };
        self.mods_scroll = 0.;
        self.remove_mod = None;
        self.drag = None;
        self.bar = None;
        self.copied_at = None;
        self.mod_cursor = Cursor::default();
    }

    pub fn mod_keys(&mut self, m: &Model, keys: &[&str], pointer: Pointer, out: &mut Vec<Action>) {
        if !TABS.contains(&self.mod_tab) {
            self.select_mod_tab(ModTab::Cosmetics);
        }
        self.mod_cursor.key = Key::None;
        if pointer.click || pointer.down || pointer.wheel != 0. {
            self.mod_cursor = Cursor::default();
        }
        let (rows, cancel) = match self.mod_tab {
            #[cfg(feature = "custom-fighters")]
            ModTab::Fighters => (
                m.fighters.rows.len(),
                m.fighters.replace.as_ref().map(|_| Action::Fighters(super::FighterAction::Cancel)),
            ),
            ModTab::Stages => {
                (m.stages.rows.len(), m.stages.replace.as_ref().map(|_| Action::Stages(LibraryAction::Cancel)))
            }
            ModTab::Rules => {
                (m.rules.rows.len(), m.rules.replace.as_ref().map(|_| Action::Rules(LibraryAction::Cancel)))
            }
            _ => (m.mods.rows.len(), None),
        };
        if keys.contains(&"Escape") {
            if let Some(action) = cancel {
                out.push(action);
            } else {
                self.escape(super::tree_fort_enabled());
            }
            return;
        }
        if pointer.click || pointer.down || self.drag.is_some() {
            return;
        }
        let shift = keys.contains(&"LeftShift") || keys.contains(&"RightShift");
        if keys.contains(&"Left") || keys.contains(&"Right") || keys.contains(&"Tab") {
            let at = TABS.iter().position(|tab| *tab == self.mod_tab).unwrap_or_default();
            let back = keys.contains(&"Left") || (shift && keys.contains(&"Tab"));
            self.select_mod_tab(TABS[(at + if back { TABS.len() - 1 } else { 1 }) % TABS.len()]);
            self.mod_cursor.at = Some(0);
            return;
        }
        if keys.contains(&"O") {
            out.push(Action::OpenModsFolder);
            return;
        }
        if m.archive.is_some() && self.mod_review.is_none() && (keys.contains(&"I") || keys.contains(&"S")) {
            out.push(Action::InstallArchive(keys.contains(&"I")));
            return;
        }
        if self.remove_mod.is_some() || cancel.is_some() {
            if shift && keys.contains(&"Enter") {
                self.mod_cursor.key = Key::Confirm;
            }
            return;
        }
        let cursor = &mut self.mod_cursor;
        let current = cursor.at.unwrap_or(0).min(rows);
        if self.mod_tab == ModTab::Cosmetics
            && current > 0
            && (keys.contains(&"LeftControl") || keys.contains(&"RightControl"))
            && (keys.contains(&"Up") || keys.contains(&"Down"))
        {
            let from = current - 1;
            let to = if keys.contains(&"Up") { from.saturating_sub(1) } else { (from + 1).min(rows - 1) };
            if from != to {
                out.push(Action::MoveMod(m.mods.rows[from].file.clone(), to));
                cursor.reveal(to + 1);
            }
            return;
        }
        let at = if keys.contains(&"Down") {
            (current + 1).min(rows)
        } else if keys.contains(&"Up") {
            current.saturating_sub(1)
        } else if keys.contains(&"Home") {
            0
        } else if keys.contains(&"End") {
            rows
        } else if keys.contains(&"Delete") {
            cursor.key = Key::Remove;
            current
        } else if !shift && (keys.contains(&"Enter") || keys.contains(&"SpaceBar")) {
            cursor.key = Key::Toggle;
            current
        } else {
            return;
        };
        cursor.reveal(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launcher::{FighterName, FighterSwap, LibraryRow};

    #[test]
    fn tab_changes_clear_selection_and_confirmation_is_deliberate() {
        let mut st = PageState { mods: true, ..Default::default() };
        let mut m = Model::default();
        m.stages.rows.push(LibraryRow::default());
        let mut out = Vec::new();
        st.select_mod_tab(ModTab::Cosmetics);
        st.remove_mod = Some("old.pak".into());
        st.mods_scroll = 300.;
        st.mod_keys(&m, &["Right"], Pointer::default(), &mut out);
        assert_eq!(st.mod_tab, ModTab::Stages);
        assert_eq!(st.mods_scroll, 0.);
        assert!(st.remove_mod.is_none());
        st.mod_keys(&m, &["Down"], Pointer::default(), &mut out);
        st.mod_keys(&m, &["C"], Pointer::default(), &mut out);
        assert!(st.mod_cursor.hit(1, Key::None));
        assert!(out.is_empty());
        st.mod_keys(&m, &["Enter"], Pointer::default(), &mut out);
        assert!(st.mod_cursor.hit(1, Key::Toggle));
        m.stages.replace = Some(FighterSwap { old: FighterName::default(), new: FighterName::default() });
        st.select_mod_tab(ModTab::Rules);
        assert!(st.review_changed(&m));
        assert_eq!(st.mod_tab, ModTab::Stages);
        assert!(!st.review_changed(&m));
        st.mod_keys(&m, &["Enter"], Pointer::default(), &mut out);
        assert_eq!(st.mod_cursor.key, Key::None);
        st.mod_keys(&m, &["LeftShift", "Enter"], Pointer::default(), &mut out);
        assert_eq!(st.mod_cursor.key, Key::Confirm);
        st.mod_keys(&m, &["Escape"], Pointer::default(), &mut out);
        assert!(st.mods);
        assert_eq!(out, [Action::Stages(LibraryAction::Cancel)]);
    }

    #[test]
    fn keyboard_mod_order_tracks_the_moved_file() {
        let mut st = PageState::default();
        st.select_mod_tab(ModTab::Cosmetics);
        let mut m = Model::default();
        for file in ["front.pak", "last.pak"] {
            m.mods.rows.push(crate::launcher::mods::ModRow { file: file.into(), ..Default::default() });
        }
        let mut out = Vec::new();
        st.mod_keys(&m, &["Down"], Pointer::default(), &mut out);
        st.mod_keys(&m, &["LeftControl", "Down"], Pointer::default(), &mut out);
        assert_eq!(out, [Action::MoveMod("front.pak".into(), 1)]);
        assert_eq!(st.mod_cursor.at, Some(2));
    }
}
