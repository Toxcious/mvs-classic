//! Spectator controls have their own input and paint pass. The original exit label owns
//! the leave timer, including when a click in the camera controls starts it.

use mvs_sim::World;
use mvs_ui::hud::catch_up::Cover;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::screens::spectator_hotkeys::{self as dock, SpectatorLabel};
use mvs_ui::menu::{MenuExit, MenuScreen, MenuView};
use mvs_ui::spectator::Controls;
use mvs_ui::spectator::stats::WatchPlayer;

use crate::app::Shell;
use crate::menu_audio::MenuAudio;
use crate::pause::{menu_frame, menu_input, with_widget};
use crate::{Error, Result};

pub struct SpectatorHost {
    screen: MenuScreen,
    label: SpectatorLabel,
    pub controls: Controls,
    pub players: Vec<WatchPlayer>,
    map: Option<String>,
    cover: Cover,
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
    pub(crate) fn new(
        sh: &mut Shell,
        map: Option<String>,
        #[cfg(feature = "custom-fighters")] packages: &crate::packages::Plan,
    ) -> Result<SpectatorHost> {
        let size = sh.swap.size;
        let Shell { ui, settings, audio, music, window, .. } = sh;
        let u = ui.as_mut().ok_or_else(|| Error::Match("a spectator's match runs with the UI".into()))?;
        let mut view = MenuView::new(u.menu.clone(), u.text.clone(), size);
        crate::menus::give_parts(&mut view, u);
        #[cfg(feature = "custom-fighters")]
        if packages.active() {
            packages.fill_menu_rows(u, &mut view);
        }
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
        let controls = Controls::new(u.watch, run.pointer);
        let mut screen = MenuScreen::without_cursor(view);
        // The menu still tracks the active device for the original label. Only Controls
        // handles presses, so assigning a shortcut cannot also start the exit timer.
        screen.pointer_only();
        let label = dock::add_spectator_hotkeys(&mut screen, &mut run);
        screen.set_active(&mut run, true);
        Ok(SpectatorHost { screen, label, controls, players: Vec::new(), map, cover: Cover::default(), removed: false })
    }

    pub fn active(&self) -> bool {
        !self.removed
    }

    /// The chat owns input while typing. The leave timer still advances.
    pub fn frame(
        &mut self,
        sh: &mut Shell,
        now: f64,
        chat: bool,
        progress: Option<f64>,
        world: &World,
        names: &[String],
    ) -> bool {
        let active = !self.removed && !chat;
        let input = match &mut sh.script {
            Some(s) => s.screen_input(),
            None => menu_input(sh, active),
        };
        let size = sh.swap.size;
        let bottom = sh.settings.ui.hud_position_bottom;
        let catching_up = progress.is_some();
        let contact = world.ko_zoom().is_some_and(|zoom| zoom.age < mvs_sim::world::KoZoom::CONTACT);
        let exit = if active {
            let count = if catching_up || contact { 0 } else { self.players.len() };
            self.controls.frame(&input, now, count, |c, at| dock::hit(c, &self.players, size, bottom, at))
        } else {
            self.controls.suspend();
            false
        };
        let leaving = with_widget(sh, &mut self.screen, None, None, |cx| {
            self.cover.update(cx, progress, world, names, self.map.as_deref());
            dock::update_spectator_label(cx, self.label, catching_up, exit)
        })
        .unwrap_or(false);
        let exit = menu_frame(sh, &mut self.screen, None, None, &input, now);
        sh.window.set_cursor_hidden(!active || contact || catching_up || !self.controls.show_cursor());
        if let Some(u) = &mut sh.ui {
            u.watch = self.controls.preferences();
            if active && (leaving || !catching_up) {
                let frame = dock::WatchFrame {
                    controls: &self.controls,
                    players: &self.players,
                    size,
                    bottom,
                    menu: &u.menu,
                    text: &u.text,
                    leaving,
                };
                dock::draw(&frame, &mut u.menu_fonts, &mut u.list);
            }
        }
        matches!(exit, Some(MenuExit::OpenLevel { .. }))
    }

    /// The label removed: the match ended.
    pub fn remove(&mut self, sh: &mut Shell) {
        if self.removed {
            return;
        }
        self.removed = true;
        let label = self.label;
        with_widget(sh, &mut self.screen, None, None, |cx| dock::remove_spectator_hotkeys(cx, label));
    }
}
