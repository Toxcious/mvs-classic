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
    Confirm,
}

/// Keep the footer distinct from a list whose length can change between frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Row(usize),
    Master,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Cursor {
    pub at: Option<Target>,
    pub key: Key,
    reveal: bool,
    pub adjust: f32,
}

impl Cursor {
    fn reveal(&mut self, target: Target) {
        self.at = Some(target);
        self.reveal = true;
    }

    pub fn toggled(&self, index: usize) -> bool {
        self.at == Some(Target::Row(index)) && self.key == Key::Toggle
    }

    pub fn mark(&mut self, c: &mut Canvas, index: usize, x: f32, y: f32, h: f32) {
        if self.at != Some(Target::Row(index)) {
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

impl Model {
    pub(super) fn tab_active(&self, tab: ModTab) -> bool {
        match tab {
            #[cfg(feature = "custom-fighters")]
            ModTab::Fighters => self.fighters.on,
            ModTab::Stages => self.stages.on,
            ModTab::Rules => self.rules.on,
            _ => self.mods.use_mods,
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
                _ => m.mods.replace.as_ref(),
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
            _ => (m.mods.rows.len(), m.mods.replace.as_ref().map(|_| Action::ReplaceCosmetic(false))),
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
            self.mod_cursor.at = Some(if m.tab_active(self.mod_tab) { Target::Row(0) } else { Target::Master });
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
        if cancel.is_some() {
            if shift && keys.contains(&"Enter") {
                self.mod_cursor.key = Key::Confirm;
            }
            return;
        }
        use Target::{Master, Row};
        let cursor = &mut self.mod_cursor;
        if rows == 0 {
            cursor.at = None;
            return;
        }
        // While paused, the footer is the only switch we can change.
        if !m.tab_active(self.mod_tab) {
            if keys.iter().any(|key| matches!(*key, "Up" | "Down" | "Home" | "End")) {
                cursor.at = Some(Master);
            } else if cursor.at == Some(Master) && !shift && (keys.contains(&"Enter") || keys.contains(&"SpaceBar")) {
                cursor.key = Key::Toggle;
            }
            return;
        }
        let last = rows - 1;
        if let Some(Row(from)) = cursor.at
            && from < rows
            && self.mod_tab == ModTab::Cosmetics
            && (keys.contains(&"LeftControl") || keys.contains(&"RightControl"))
            && (keys.contains(&"Up") || keys.contains(&"Down"))
        {
            let to = if keys.contains(&"Up") { from.saturating_sub(1) } else { (from + 1).min(last) };
            if from != to {
                out.push(Action::MoveMod(m.mods.rows[from].file.clone(), to));
                cursor.reveal(Row(to));
            }
            return;
        }
        let at = if keys.contains(&"Down") {
            match cursor.at {
                None => Row(0),
                Some(Row(i)) if i < last => Row(i + 1),
                Some(_) => Master,
            }
        } else if keys.contains(&"Up") {
            match cursor.at {
                Some(Master) => Row(last),
                Some(Row(i)) => Row(i.saturating_sub(1).min(last)),
                None => Row(0),
            }
        } else if keys.contains(&"Home") {
            Row(0)
        } else if keys.contains(&"End") {
            Master
        } else if !shift && (keys.contains(&"Enter") || keys.contains(&"SpaceBar")) {
            cursor.key = Key::Toggle;
            cursor.at.unwrap_or(Row(0))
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
        m.stages.on = true;
        m.stages.rows.push(LibraryRow::default());
        let mut out = Vec::new();
        st.select_mod_tab(ModTab::Cosmetics);
        st.mod_cursor.at = Some(Target::Master);
        st.mods_scroll = 300.;
        st.mod_keys(&m, &["Right"], Pointer::default(), &mut out);
        assert_eq!(st.mod_tab, ModTab::Stages);
        assert_eq!(st.mods_scroll, 0.);
        assert_eq!(st.mod_cursor.at, Some(Target::Row(0)));
        st.mod_keys(&m, &["C"], Pointer::default(), &mut out);
        assert_eq!(st.mod_cursor.key, Key::None);
        assert!(out.is_empty());
        st.mod_keys(&m, &["Enter"], Pointer::default(), &mut out);
        assert!(st.mod_cursor.toggled(0));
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

        out.clear();
        m.mods.replace = m.stages.replace.take();
        assert!(st.review_changed(&m));
        assert_eq!(st.mod_tab, ModTab::Cosmetics);
        st.mod_keys(&m, &["Enter"], Pointer::default(), &mut out);
        assert_eq!(st.mod_cursor.key, Key::None);
        st.mod_keys(&m, &["RightShift", "Enter"], Pointer::default(), &mut out);
        assert_eq!(st.mod_cursor.key, Key::Confirm);
        st.mod_keys(&m, &["Escape"], Pointer::default(), &mut out);
        assert_eq!(out, [Action::ReplaceCosmetic(false)]);
    }

    #[test]
    fn keyboard_mod_order_tracks_the_moved_file() {
        let mut st = PageState::default();
        st.select_mod_tab(ModTab::Cosmetics);
        let mut m = Model::default();
        m.mods.use_mods = true;
        for file in ["front.pak", "last.pak"] {
            m.mods.rows.push(crate::launcher::mods::ModRow { file: file.into(), ..Default::default() });
        }
        let mut out = Vec::new();
        st.mod_keys(&m, &["Down"], Pointer::default(), &mut out);
        st.mod_keys(&m, &["LeftControl", "Down"], Pointer::default(), &mut out);
        assert_eq!(out, [Action::MoveMod("front.pak".into(), 1)]);
        assert_eq!(st.mod_cursor.at, Some(Target::Row(1)));
        m.mods.use_mods = false;
        st.mod_keys(&m, &["Down"], Pointer::default(), &mut out);
        assert_eq!(st.mod_cursor.at, Some(Target::Master));
        st.mod_keys(&m, &["Enter"], Pointer::default(), &mut out);
        assert_eq!(st.mod_cursor.key, Key::Toggle);
        assert!(!st.mod_cursor.toggled(1));
    }
}
