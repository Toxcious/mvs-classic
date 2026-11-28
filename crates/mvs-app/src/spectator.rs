//! A spectator's match: the one label over it (UI_Spectator_Hotkeys: the leave key) on a screen of its own, taking
//! the window's keys while the match runs. The match has no pause menu for a spectator (UI_Game makes none, and the
//! online match has none).

use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::screens::spectator_hotkeys::{SpectatorLabel, add_spectator_hotkeys, remove_spectator_hotkeys};
use mvs_ui::menu::{MenuExit, MenuScreen, MenuView};

use crate::app::Shell;
use crate::menu_audio::MenuAudio;
use crate::pause::{menu_frame, menu_input, with_widget};
use crate::{Error, Result};

/// The leave label's screen over a spectator's match.
pub struct SpectatorHost {
    screen: MenuScreen,
    label: SpectatorLabel,
    /// The label was removed (the match ended).
    removed: bool,
}

impl std::fmt::Debug for SpectatorHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpectatorHost").field("removed", &self.removed).finish_non_exhaustive()
    }
}

impl SpectatorHost {
    /// UI_Game's UI_Spectator_Hotkeys, added to a screen of its own and up.
    pub fn new(sh: &mut Shell) -> Result<SpectatorHost> {
        let size = sh.swap.size;
        let Shell { ui, settings, audio, music, window, .. } = sh;
        let u = ui.as_mut().ok_or_else(|| Error::Match("a spectator's match runs with the UI".into()))?;
        let mut view = MenuView::new(u.menu.clone(), u.text.clone(), size);
        crate::menus::give_parts(&mut view, u);
        let mut sink =
            MenuAudio { audio, tick: music.tick, window: Some(crate::apply::window_info(window)), equip: None };
        let mut run = MenuRun {
            fonts: &mut u.menu_fonts,
            prefs: settings,
            bindings: &mut u.bindings,
            sink: &mut sink,
            pointer: &mut u.pointer,
            lab: None,
            pause: None,
            tutorial: None,
        };
        // Unverified: the game's cursor stays off over a spectated match (the build's UI_Game has no cursor of its
        // own there); the OS cursor shows.
        let mut screen = MenuScreen::without_cursor(view);
        let label = add_spectator_hotkeys(&mut screen, &mut run);
        screen.set_active(&mut run, true);
        Ok(SpectatorHost { screen, label, removed: false })
    }

    /// One frame at the program's clock `now`, painted into the shell's element list: the window's menu input to the
    /// label. True once the label's timer ran out and its transition faded out: the level is left.
    pub fn frame(&mut self, sh: &mut Shell, now: f64) -> bool {
        let input = menu_input(sh, !self.removed);
        let exit = menu_frame(sh, &mut self.screen, None, None, &input, now);
        matches!(exit, Some(MenuExit::OpenLevel { .. }))
    }

    /// The label removed: the match ended.
    pub fn remove(&mut self, sh: &mut Shell) {
        if self.removed {
            return;
        }
        self.removed = true;
        let label = self.label;
        with_widget(sh, &mut self.screen, None, None, |cx| remove_spectator_hotkeys(cx, label));
    }
}
