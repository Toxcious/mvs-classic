//! The loading screen before a match: the screen drawn
//! each frame while the match's World, views, warm-up, sound scopes and HUD bundle load on the loader's threads
//! (`crate::prepare`), then the match, which installs them.
//!
//! The screen is the build's SLoadingScreen (`mvs_ui::menu::screens::loading`): a random background image, the tip
//! bar and the throbber, which turns as the frames go.

use std::time::Instant;

use mvs_ui::menu::screens::loading::LoadingScreen;
use mvs_ui::menu::widgets::spectate_pre_match::Reveal;

use crate::app::{Frame, Go, MatchKind, MatchStart, MenuReturn, Shell};
use crate::lab_host::LabAhead;
use crate::prepare::{Pending, PrepareJob};
use crate::{Error, Result};

/// A match loading behind the loading screen.
#[derive(Debug)]
pub struct Loading {
    start: Option<MatchStart>,
    /// Resolve a recording's selected packages before preparing anything from them.
    replay: Option<mvs_load::Ticket<std::result::Result<crate::replay::play::Watch, String>>>,
    /// The match's load on the loader (None: prerequisites, a trace, no store, or taken).
    pending: Option<Pending>,
    /// (the port's own) The online match is still checking the enabled fighters: the match's load begins after them.
    #[cfg(feature = "custom-fighters")]
    fighters_due: bool,
    /// When the first frame was drawn (None before it).
    shown: Option<Instant>,
    /// The screen's settings (None: no UI, or no loading entry in the store; the frame is black).
    screen: Option<LoadingScreen>,
    /// The spectator's last lineup, shown only while this match loads.
    reveal: Option<Box<Reveal>>,
    /// A new Lab's menu is to be built on the next frame, while the loader works (`LabAhead`).
    lab_due: bool,
    lab_ahead: Option<Box<LabAhead>>,
}

impl Loading {
    fn screen(shell: &Shell) -> Self {
        // FMath::RandRange over the images
        let pick = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| f64::from(d.subsec_nanos() % 1_000_000) / 1_000_000.0);
        let screen = match (shell.ui.as_ref(), shell.store()) {
            (Some(_), Some(store)) => match LoadingScreen::load(store, pick) {
                Ok(s) => Some(s),
                Err(e) => {
                    eprintln!("mvs: loading screen: {e}");
                    None
                }
            },
            _ => None,
        };
        Self {
            start: None,
            replay: None,
            pending: None,
            #[cfg(feature = "custom-fighters")]
            fighters_due: false,
            shown: None,
            screen,
            reveal: None,
            lab_due: false,
            lab_ahead: None,
        }
    }

    pub fn new(shell: &mut Shell, start: MatchStart) -> Self {
        let mut loading = Self::screen(shell);
        loading.reveal = shell.session.spectator_reveal.take();
        #[cfg(feature = "custom-fighters")]
        let fighters_due = start.fighters.as_ref().is_some_and(|h| !h.ready());
        #[cfg(not(feature = "custom-fighters"))]
        let fighters_due = false;
        if !fighters_due {
            loading.pending = PrepareJob::of(shell, &start, false).map(Pending::start);
        }
        #[cfg(feature = "custom-fighters")]
        {
            loading.fighters_due = fighters_due;
        }
        loading.lab_due =
            loading.pending.is_some() && shell.ui.is_some() && matches!(start.kind, MatchKind::Lab { carry: None });
        loading.start = Some(start);
        loading
    }

    pub(crate) fn watch(shell: &Shell, path: std::path::PathBuf) -> Self {
        let mut loading = Self::screen(shell);
        let data = shell.data.clone();
        let content = shell.store().map(|s| crate::online::glue::replay_id(s.manifest())).unwrap_or_default();
        loading.replay = Some(mvs_load::spawn(move || crate::replay::play::for_menu(&path, &content, &data)));
        loading
    }

    /// One frame of the screen; `Go::Match` once the match's load has ended. A scripted run waits for it on its
    /// second frame, so its frames do not depend on the load's time.
    pub fn frame(&mut self, shell: &mut Shell, _f: &Frame) -> Result<Go> {
        // (the custom maps' picture maker does not run beside a match's load: the menus start it again)
        shell.map_pictures.pause();
        let Some(shown) = self.shown else {
            self.shown = Some(Instant::now());
            self.draw(shell, 0.0)?;
            return Ok(Go::Stay);
        };
        if let Some(mut replay) = self.replay.take() {
            if !shell.waits_loads() && !replay.is_ready() {
                self.replay = Some(replay);
                self.draw(shell, shown.elapsed().as_secs_f64())?;
                return Ok(Go::Stay);
            }
            let start = match replay.wait() {
                Ok(Ok(watch)) => watch.start(),
                Ok(Err(reason)) => return Ok(watch_failed(shell, reason)),
                Err(e) => {
                    eprintln!("mvs: replay: {e}");
                    return Ok(watch_failed(shell, mvs_ui::menu::custom_text::REPLAY_UNREADABLE.into()));
                }
            };
            if let Err(why) = start.stage_pin(shell.ui.as_ref().map(|u| u.menu.as_ref())) {
                return Ok(watch_failed(shell, why));
            }
            let Some(job) = PrepareJob::of(shell, &start, false) else {
                return Ok(watch_failed(shell, mvs_ui::menu::custom_text::MATCH_NOT_LOADED.into()));
            };
            self.pending = Some(Pending::start(job));
            self.start = Some(start);
        }
        #[cfg(feature = "custom-fighters")]
        if self.fighters_due {
            let held = self.start.as_ref().and_then(|s| s.fighters.as_ref());
            if held.is_some_and(|h| !h.ready()) && !shell.waits_loads() {
                self.draw(shell, shown.elapsed().as_secs_f64())?;
                return Ok(Go::Stay);
            }
            self.fighters_due = false;
            self.pending = self.start.as_ref().and_then(|s| PrepareJob::of(shell, s, false)).map(Pending::start);
        }
        if std::mem::take(&mut self.lab_due)
            && let Some(start) = &self.start
        {
            let name = start.usernames.first().map_or("Player", String::as_str);
            // (a Lab's World starts with SameAttackPenalty on: World::new's; a match whose is not makes its menu anew)
            match LabAhead::build(shell, &start.setup, name, true) {
                Ok(a) => self.lab_ahead = Some(Box::new(a)),
                Err(e) => eprintln!("mvs: the Lab's menu ahead of its match: {e}"),
            }
        }
        let ready = if self.pending.is_none() {
            Some(Ok(None))
        } else if shell.waits_loads() {
            self.pending.take().map(Pending::wait)
        } else {
            self.pending.as_mut().and_then(Pending::take)
        };
        let Some(prepared) = ready else {
            self.draw(shell, shown.elapsed().as_secs_f64())?;
            return Ok(Go::Stay);
        };
        let mut start = self.start.take().ok_or_else(|| Error::Match("the loading screen ran twice".into()))?;
        // (a load that panicked is not loaded again on the frame thread, where it would meet the same panic)
        let prepared = match prepared {
            // A failed replay must not repeat a costly load on the frame thread.
            Err(_) | Ok(None) if matches!(start.kind, MatchKind::Playback { .. }) => {
                return Ok(watch_failed(shell, mvs_ui::menu::custom_text::MATCH_NOT_LOADED.into()));
            }
            Ok(p) => p,
            // (a scripted run fails on it: its frames would not be the run's)
            Err(p) if shell.waits_loads() => return Err(Error::Match(format!("the match's load: {p}"))),
            Err(_) => return Ok(given_up(shell, start)),
        };
        start.prepared = prepared;
        start.lab_ahead = self.lab_ahead.take();
        Ok(Go::Match(Box::new(start)))
    }

    /// The screen at `time` seconds after its first frame, presented.
    fn draw(&mut self, shell: &mut Shell, time: f64) -> Result<()> {
        let renderer = shell.renderer.as_ref().ok_or_else(|| Error::Match("no store is open".into()))?;
        let back = shell.swap.back_buffer();
        if let Some(rtv) = &back.rtv {
            // SAFETY: a render target view of the swap chain's back buffer, on this device's context.
            unsafe { renderer.gpu().ctx.ClearRenderTargetView(rtv, &[0.0, 0.0, 0.0, 1.0]) };
        }
        if let Some(u) = shell.ui.as_mut() {
            u.list.clear();
            if let Some(lineup) = self.reveal.as_mut().and_then(|r| r.frame(shell.swap.size, &u.list)) {
                u.ui.draw(renderer.gpu(), renderer.assets(), &mut u.menu_fonts, lineup, back)?;
                if let Some(s) = &self.screen {
                    s.paint_footer(shell.swap.size, time, &mut u.list);
                }
            } else if let Some(s) = &self.screen {
                let image = s.image().and_then(|p| match renderer.assets().texture(p) {
                    Ok(t) => Some([f64::from(t.desc.size[0]), f64::from(t.desc.size[1])]),
                    Err(e) => {
                        eprintln!("mvs: loading screen: image {p}: {e}");
                        None
                    }
                });
                s.paint(shell.swap.size, image, time, &mut u.list);
            }
            // `stat fps`'s line (Show Framerate) and the ping line of an online session, as on every screen
            let fps = crate::fps::line(shell.settings.graphics.show_fps, shell.perf.readout.as_ref());
            let ping = crate::fps::ping_line(shell.online.as_ref().and_then(|h| h.borrow().ping_ms()));
            let size = shell.swap.size;
            crate::fps::draw(&mut u.list, &mut u.menu_fonts, size, crate::fps::LAYER, fps.as_ref(), ping.as_ref());
            if !u.list.elements.is_empty() {
                u.ui.draw(renderer.gpu(), renderer.assets(), &mut u.menu_fonts, &u.list, back)?;
            }
            u.list.clear();
        }
        shell.script_frame(false)?;
        shell.swap.present(true)?;
        Ok(())
    }
}

fn watch_failed(shell: &mut Shell, reason: String) -> Go {
    shell.session.replays.watch_error = Some(reason);
    Go::Menu(MenuReturn::default())
}

/// A match whose load panicked, given up: back to the menu it was started from. A custom lobby's return shows no note
/// (its screen has none); the rest go as a match left with no results (`app::left_with_no_results`): its online
/// match left, the main menu's note, or the queue's pre-match screen for a Lab's queue that goes on.
fn given_up(shell: &mut Shell, start: MatchStart) -> Go {
    match start.kind {
        MatchKind::Custom { lobby } => Go::Menu(MenuReturn { lobby: Some(lobby) }),
        kind => {
            let net = match kind {
                MatchKind::Online { net } => net,
                _ => None,
            };
            let note = Some(mvs_ui::menu::custom_text::MATCH_NOT_LOADED);
            match crate::app::left_with_no_results(shell, net, note) {
                Some(pre_match) => Go::PreMatch(pre_match),
                None => Go::Menu(MenuReturn::default()),
            }
        }
    }
}
