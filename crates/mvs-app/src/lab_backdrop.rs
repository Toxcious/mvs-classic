//! (the port's own) The stage select screen's live backdrop in the Lab: the picker opened from the Lab's paused menu
//! asks for its stages as the menus' does, and the backdrop draws them in the match's place. The backdrop takes the
//! renderer's stage slot from the match, so once it has drawn the match's level is gone: the picker's close resumes
//! the Lab into a map load, the picked map or the Lab's own (the fighters back at their starts, the Lab's settings
//! and tools kept), and the last stage drawn stays up under the load's cover until then.

use mvs_render::Renderer;
use mvs_render::gpu::Texture;
use mvs_ui::menu::MenuView;
use mvs_ui::menu::scene::SceneCmd;

use crate::app::Shell;
use crate::backdrop::{Ask, BackdropHost, map_stage};

/// The Lab's backdrop: the host and whether it has taken the match's level.
#[derive(Debug, Default)]
pub struct LabBackdrop {
    host: BackdropHost,
    /// The backdrop has drawn: the match's stage, scenery and weather are gone from the renderer.
    taken: bool,
    /// The picker closed after the level was taken: the Lab resumes into its map load.
    closed: bool,
}

/// What a frame of the Lab's backdrop leaves for the match.
#[derive(Debug, Default)]
pub struct LabBackdropOut {
    /// The level was taken this frame (the Lab's unpause is a map load from now on).
    pub took: bool,
    /// The picker closed on a taken level: resume the Lab.
    pub resume: bool,
}

impl LabBackdrop {
    /// The frame's work: the Lab screen's backdrop asks taken from `view`, the load polled and the stage stepped, the
    /// screen told what is drawn. `now` is the Lab menu's clock.
    pub fn frame(&mut self, sh: &mut Shell, view: &mut MenuView, now: f64, dt: f64) -> LabBackdropOut {
        let mut out = LabBackdropOut::default();
        // (the Lab's screen sends no other scene call: the match draws its own level)
        for cmd in view.take_scene_cmds() {
            match cmd {
                // (the last stage stays drawn under the map load's cover)
                SceneCmd::BackdropClosed if self.taken => {
                    if !self.closed {
                        self.closed = true;
                        out.resume = true;
                    }
                }
                SceneCmd::BackdropClosed => self.host.want(None, now),
                // (the Random card once the level is taken: the last stage stays drawn, the match's is gone)
                SceneCmd::Backdrop(None) if self.taken => {}
                SceneCmd::Backdrop(b) => self.host.want(b, now),
                _ => {}
            }
        }
        let waits = sh.waits_loads();
        let effects = sh.settings.weather.effects;
        let [w, h] = sh.swap.size;
        let aspect = f64::from(w.max(1)) / f64::from(h.max(1));
        let Shell { renderer, scenery_open, .. } = sh;
        let Some(r) = renderer.as_mut() else { return out };
        let was_open = *scenery_open;
        let ask = Ask { now, dt, waits, blocked: false, effects, aspect, scenery_open };
        self.host.frame(r, ask, |m| map_stage(view, m));
        view.backdrop = self.host.state();
        // (the level is gone once the backdrop ended the match's scenery, though its own install then failed)
        let ended = was_open && !*scenery_open;
        if (self.host.drawing() || ended) && !self.taken {
            self.taken = true;
            out.took = true;
        }
        out
    }

    /// The backdrop has taken the match's level: the match's frame is drawn no more.
    pub fn taken(&self) -> bool {
        self.taken
    }

    /// The backdrop is drawn this frame in the match's place.
    pub fn drawing(&self) -> bool {
        self.host.drawing()
    }

    /// The frame's draw of the backdrop's stage to `out`.
    pub fn draw(&mut self, r: &mut Renderer, out: &Texture, aspect: f64) -> crate::Result<mvs_render::FrameTimes> {
        self.host.draw(r, out, aspect)
    }

    /// The match ends: the backdrop's scenery, effects and weather with it, before the next match sets its stage.
    pub fn leave(&mut self, r: &mut Renderer) {
        self.host.leave(r);
    }

    /// The drawn stage failed at a draw (logged by the caller).
    pub fn lost(&mut self, r: &mut Renderer) {
        self.host.lost(r);
    }
}
