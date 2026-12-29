//! One gallery of local presets. Saving picks a name, an imported icon and a destination slot.
use super::{
    Action, Control, Edit, Preset, Row, SandboxMenu,
    controls::Grid,
    words::{self, files, sections},
};

impl From<Preset> for Edit {
    fn from(preset: Preset) -> Self {
        Self::App(Action::Preset(preset))
    }
}

impl SandboxMenu {
    pub(super) fn select_preset_tile(&mut self) {
        if self.saving_preset {
            self.preset_icon = self.index;
        } else {
            self.draft.featured = self.index;
        }
    }

    // Only filled slots have tiles. A player may have saved in slot 8 and left 1 through 7 empty.
    fn selected_slot(&self) -> Option<usize> {
        self.presets.iter().enumerate().filter(|(_, entry)| entry.is_some()).nth(self.draft.featured).map(|(i, _)| i)
    }

    pub(super) fn begin_save(&mut self) {
        self.set_page(6, 0);
        self.saving_preset = true;
        let slot = self.presets.iter().position(Option::is_none).or_else(|| self.selected_slot()).unwrap_or_default();
        self.draft.preset = slot;
        (self.name, self.preset_icon) = self.presets[slot].clone().unwrap_or_default();
    }

    /// Keep the editor open on write errors. Focus the new tile only once the file is on disk.
    pub fn saved_preset(&mut self, slot: usize, name: String, icon: usize) {
        let Some(entry) = self.presets.get_mut(slot) else { return };
        *entry = Some((name, icon));
        self.draft.featured = self.presets[..slot].iter().flatten().count();
        self.set_page(6, 0);
    }

    fn preset_options(&mut self) {
        self.heading(sections::OPTIONS);
        self.check(files::INCLUDE_TRACKS, self.include_tracks, Edit::IncludeTracks);
        self.check(files::SETTINGS_ONLY, self.settings_only, Edit::SettingsOnly);
    }

    fn preset_grid(&mut self, choices: Vec<(String, String)>, selected: usize) {
        let len = choices.len();
        self.row(Row::Grid(choices, selected), Control::Grid(len, Grid::Featured));
    }

    pub(super) fn preset_rows(&mut self) {
        if self.saving_preset {
            self.save_rows();
            return;
        }
        let choices: Vec<_> = self
            .presets
            .iter()
            .flatten()
            .map(|(name, i)| {
                let (_, icon) = files::ICONS.get(*i).unwrap_or(&files::ICONS[0]);
                (name.clone(), (*icon).to_owned())
            })
            .collect();
        self.draft.featured = self.draft.featured.min(choices.len().saturating_sub(1));
        if let Some(slot) = self.selected_slot() {
            let i = self.draft.featured;
            let (name, icon) = &choices[i];
            self.row(Row::Feature(files::MY_PRESETS.into(), name.clone(), icon.clone()), Control::Passive);
            self.preset_grid(choices, i);
            self.buttons([(files::UNDO, Preset::Undo.into()), (files::LOAD, Preset::Load(slot).into())], true);
            self.buttons([(words::SAVE_PRESET, Edit::CreatePreset)], false);
            self.preset_options();
        } else {
            self.row(
                Row::Feature(files::MY_PRESETS.into(), files::FIRST.into(), files::ICONS[0].1.into()),
                Control::Passive,
            );
            self.buttons([(words::SAVE_PRESET, Edit::CreatePreset)], true);
        }
    }

    fn save_rows(&mut self) {
        let title = if self.name.is_empty() { files::slot(self.draft.preset) } else { self.name.clone() };
        self.preset_icon = self.preset_icon.min(files::ICONS.len() - 1);
        let icon = files::ICONS[self.preset_icon].1;
        self.row(Row::Feature(words::SAVE_PRESET.into(), title, icon.into()), Control::Passive);
        let name = match &self.typing {
            Some(s) => format!("{s}_"),
            None if self.name.is_empty() => files::RENAME.into(),
            None => self.name.clone(),
        };
        self.buttons([(&name, Edit::Rename)], false);
        self.heading(files::ICON);
        let icons = files::ICONS.iter().map(|&(name, icon)| (name.into(), icon.into())).collect();
        self.preset_grid(icons, self.preset_icon);
        let names = self
            .presets
            .iter()
            .enumerate()
            .map(|(i, p)| files::save_name(i, p.as_ref().map(|(name, _)| name.as_str())))
            .collect::<Vec<_>>();
        let i = self.pick(words::SLOT, &names, |d| &mut d.preset);
        let save = if self.presets[i].is_some() { files::OVERWRITE } else { words::SAVE_PRESET };
        self.buttons([(words::BACK, Edit::CancelPreset), (save, Preset::Save(i).into())], true);
        self.preset_options();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::screens::sandbox::Input;

    fn refresh(menu: &mut SandboxMenu) {
        menu.controls.clear();
        menu.rows.clear();
        menu.preset_rows();
        menu.fix_focus();
        assert!(!menu.rows.iter().any(|r| matches!(r, Row::Tabs(..))));
    }

    #[test]
    fn named_icon_save_selects_the_right_file_even_with_gaps() {
        let mut menu = SandboxMenu { open: true, ..Default::default() };
        menu.set_page(6, 0);
        refresh(&mut menu);
        menu.input(Input::Accept);
        refresh(&mut menu);
        assert!(menu.saving_preset);
        menu.input(Input::Accept);
        for c in "My drill".chars() {
            menu.input(Input::Text(c));
        }
        menu.input(Input::Accept);
        menu.input(Input::Down);
        menu.input(Input::Right);
        refresh(&mut menu);
        assert_eq!(menu.preset_icon, 1);
        menu.input(Input::Down);
        assert_eq!(menu.preset_icon, 11);
        menu.input(Input::Click([1250., 605.]));
        refresh(&mut menu);
        assert_eq!(menu.preset_icon, 49);
        menu.input(Input::Click([768., 368.]));
        refresh(&mut menu);
        assert_eq!(menu.preset_icon, 1);
        assert_eq!(menu.name, "My drill");
        menu.input(Input::Accept);
        menu.input(Input::Down);
        assert_eq!(menu.input(Input::Accept), Some(Action::Preset(Preset::Save(0))));
        menu.presets[8] = Some(("Other".into(), 5));
        menu.saved_preset(0, menu.name.clone(), menu.preset_icon);
        refresh(&mut menu);
        assert!(
            matches!(&menu.rows[0], Row::Feature(_, name, icon) if name == "My drill" && icon == files::ICONS[1].1)
        );
        menu.input(Input::Right);
        refresh(&mut menu);
        menu.input(Input::Accept);
        assert_eq!(menu.input(Input::Accept), Some(Action::Preset(Preset::Load(8))));
        menu.input(Input::Left);
        assert_eq!(menu.input(Input::Accept), Some(Action::Preset(Preset::Undo)));
        menu.begin_save();
        assert_eq!(menu.draft.preset, 1);
        menu.input(Input::Back);
        assert!(menu.open && !menu.saving_preset);
        assert_eq!(menu.selected_slot(), Some(8));
    }
}
