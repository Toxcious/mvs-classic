//! Stage, clock and drill controls. The app owns playback and the saved files.
use super::{
    Action, Command, Edit, Row, SandboxMenu, Train, World,
    controls::{Control, Number, Scale},
    fighters::ControlTargets,
    sim::{self, Boundary, Setting},
    spawn::BEHAVIORS,
    words::{self, sections},
};

impl SandboxMenu {
    pub(super) fn world_rows(&mut self, w: &World, roster: &[(String, String)]) {
        let Some(sandbox) = w.sandbox.as_ref() else { return };
        let env = sandbox.environment;
        let t = self.target;
        let settings = if matches!(t, sim::Target::Me | sim::Target::One(_)) {
            sim::targets(w, t).first().map(|&f| sim::settings(w, f)).unwrap_or_default()
        } else {
            sim::group_settings(w, t)
        };
        match self.tabs(&words::WORLD_TABS) {
            0 => {
                self.heading(words::STAGE);
                self.number(words::GRAVITY, env.gravity, Scale::Times(-10., 10.), Number::WorldGravity(env));
                self.number(words::PROJECTILE_SPEED, env.shot_speed, Scale::Times(0., 10.), Number::WorldShots(env));
                let boundaries = [Boundary::Normal, Boundary::Wrap, Boundary::Bounce, Boundary::Disabled];
                let i = boundaries.iter().position(|&b| b == env.boundary).unwrap_or_default();
                self.cycle(Row::Pick(words::BLAST.into(), words::BOUNDARIES[i].into()), i, words::BOUNDARIES, |j| {
                    Command::World(sim::Environment { boundary: boundaries[j], ..env }).into()
                });
                self.check(
                    words::FRIENDLY,
                    env.friendly_fire,
                    Command::World(sim::Environment { friendly_fire: !env.friendly_fire, ..env }),
                );
                if sim::physics::has_hazards(w) {
                    self.check(
                        words::HAZARDS,
                        env.hazards,
                        Command::World(sim::Environment { hazards: !env.hazards, ..env }),
                    );
                }
                self.heading(words::PROJECTILES_SECTION);
                self.check(
                    words::FREEZE_SHOTS,
                    env.freeze_shots,
                    Command::World(sim::Environment { freeze_shots: !env.freeze_shots, ..env }),
                );
                self.check(
                    words::BOUNCE_SHOTS,
                    env.bounce_shots,
                    Command::World(sim::Environment { bounce_shots: !env.bounce_shots, ..env }),
                );
                self.defense_rows(w);
            }
            1 => {
                self.heading(words::CLOCK);
                self.number(words::GAME_SPEED, self.speed, Scale::Times(0.01, 4.), Number::Speed);
                self.check(words::FREEZE, self.frozen, Edit::App(Action::Freeze));
                self.buttons([(words::STEP, Edit::App(Action::Step))], false);
                self.heading(sections::CONTROL);
                self.target_pick(w, roster, words::TARGET);
                self.check(words::FREEZE_TARGET, settings.frozen, Command::Set(t, Setting::Frozen(!settings.frozen)));
            }
            3 => self.display_rows(),
            _ => {
                self.heading(sections::CAMERA);
                self.target_pick(w, roster, words::TARGET);
                self.buttons(
                    [
                        (words::FREE_CAMERA, Edit::App(Action::Camera(None))),
                        (words::FOLLOW, Edit::App(Action::Camera(Some(t)))),
                        (words::AUTO_CAMERA, Edit::App(Action::Camera(Some(super::Target::All)))),
                    ],
                    false,
                );
                self.ko_zoom_row(w);
                self.mutator_rows(w);
            }
        }
    }

    pub(super) fn training_rows(&mut self, w: &World, roster: &[(String, String)]) {
        let t = self.target;
        match self.tabs(&words::TRAINING_TABS) {
            0 => {
                self.heading(words::CHECKPOINTS);
                let slots = self
                    .training
                    .checkpoints
                    .iter()
                    .enumerate()
                    .map(|(i, &filled)| words::slot(i, filled))
                    .collect::<Vec<_>>();
                let slot = self.training.checkpoint.min(slots.len() - 1);
                self.cycle(Row::Pick(words::SLOT.into(), slots[slot].clone()), slot, slots, |i| {
                    Train::SelectCheckpoint(i).into()
                });
                self.check(words::ON_KO, self.training.on_ko, Train::OnKo(!self.training.on_ko));
                let save = (words::SAVE, Train::Save(slot).into());
                if self.training.checkpoints[slot] {
                    self.buttons([save, (words::LOAD, Train::Load(slot).into())], true);
                } else {
                    self.buttons([save], true);
                }
                self.heading(sections::RESET);
                self.text(words::emergency(self.direct_keys[2], self.pad, self.sony));
            }
            1 => self.record_rows(w, roster),
            _ => {
                self.heading(sections::BOT);
                self.target_pick(w, roster, words::TARGET);
                if let Some(reason) = self.control_targets.blocked() {
                    self.text(reason);
                    self.control_buttons();
                    return;
                }
                let i = self.pick(words::BEHAVIOR, &words::BEHAVIORS, |d| &mut d.ai);
                self.buttons(
                    [
                        (words::PICK, Edit::Place(None, words::PICK)),
                        (words::APPLY, Command::Behavior(t, BEHAVIORS[i]).into()),
                    ],
                    true,
                );

                self.heading(words::REACTIONS);
                if let Some(active) = self.training.reactions {
                    let name = match active {
                        sim::Target::One(_) => super::fighters::target_name(w, roster, active),
                        _ => words::feedback::target(w, active),
                    };
                    self.text(words::reaction_target(&name));
                }
                self.check(words::RANDOM_DI, self.training.random_di, Train::RandomDi(t, !self.training.random_di));
                self.number(words::DODGE_AFTER, self.training.dodge as f32, Scale::Integer(0., 60.), Number::Dodge);
                let i = self.training.attack.min(words::RESPONSES.len() - 1);
                self.cycle(Row::Pick(words::COUNTER.into(), words::RESPONSES[i].into()), i, words::RESPONSES, |j| {
                    Train::Attack(t, j).into()
                });

                if self.training.recording.is_none() {
                    if self.training.tracks.iter().any(|&frames| frames > 0) {
                        self.heading(sections::PLAYBACK);
                        let track = self.track_pick();
                        let settings = (sections::TRACK_SETTINGS, Edit::Page(5, 1));
                        if self.training.tracks[track] > 0 {
                            self.number(words::DELAY, self.training.delay as f32, Scale::Frames, Number::Delay);
                            self.buttons([settings, (words::SYNC, Train::Play(track, t).into())], false);
                        } else {
                            self.buttons([settings], false);
                        }
                    }
                    if self.control_targets == ControlTargets::One {
                        self.heading(sections::CONTROL);
                        self.buttons([(words::POSSESS, Train::Possess(t).into())], false);
                    }
                }
            }
        }
    }

    fn track_pick(&mut self) -> usize {
        let tracks = std::array::from_fn::<_, 8, _>(|i| sections::track(i, self.training.tracks[i]));
        self.pick(words::TRACK, &tracks, |d| &mut d.track)
    }

    fn active_track(&mut self, slot: usize, title: &str, stop: &str) {
        self.heading(title);
        if let Some(&frames) = self.training.tracks.get(slot) {
            self.row(Row::Track(slot + 1, frames), Control::Passive);
        }
        self.buttons([(stop, Train::Stop.into())], true);
    }

    fn record_rows(&mut self, w: &World, roster: &[(String, String)]) {
        // Stop always ends a recording first, even when a bot is playing another track.
        if let Some(slot) = self.training.recording {
            self.active_track(slot, words::RECORDING, sections::STOP_RECORDING);
            self.text(if self.training.waiting { sections::WAIT_FOR_INPUT } else { sections::RESUME_RECORDING });
            return;
        }
        if let Some(slot) = self.training.playing {
            self.active_track(slot, sections::PLAYING, sections::STOP_PLAYBACK);
        }

        let saved = self.training.tracks.iter().filter(|&&frames| frames > 0).count();
        self.heading(sections::recording(saved, self.training.tracks.len()));
        let track = self.track_pick();
        let filled = self.training.tracks[track] > 0;
        let record = if filled { sections::REPLACE_TRACK } else { words::RECORD };
        self.buttons([(record, Train::Record(track).into())], !filled && self.training.playing.is_none());
        if !filled {
            self.text(sections::START_RECORDING);
        }

        let t = self.target;
        let playback = filled && self.control_targets.blocked().is_none();
        if playback {
            self.heading(sections::PLAYBACK);
            self.target_pick(w, roster, words::TARGET);
            self.check(words::ON_INPUT, self.training.on_input, Train::OnInput(!self.training.on_input));
            self.check(words::LOOP, self.training.looping, Train::Loop(!self.training.looping));
            self.check(words::MIRROR, self.training.mirror, Train::Mirror(!self.training.mirror));
            if saved > 1 || self.training.random || self.training.rotate {
                self.check(words::RANDOM_TRACK, self.training.random, Train::Random(!self.training.random));
                self.check(words::ROTATE_TRACK, self.training.rotate, Train::Rotate(!self.training.rotate));
            }
            self.number(words::DELAY, self.training.delay as f32, Scale::Frames, Number::Delay);
            let play = (words::PLAY, Train::Play(track, t).into());
            if self.control_targets == ControlTargets::One {
                self.buttons([(words::PARTNER, Train::Team(track, t).into()), play], self.training.playing.is_none());
            } else {
                self.buttons([play], self.training.playing.is_none());
            }
        }

        self.heading(sections::CONTROL);
        if !playback {
            self.target_pick(w, roster, words::TARGET);
            if let Some(reason) = self.control_targets.blocked() {
                self.text(reason);
            }
        }
        self.control_buttons();
        if saved > 0 {
            self.heading(sections::TRACK_ACTIONS);
            let save = (words::SAVE_PRESET, Edit::SaveDrill);
            if filled {
                self.buttons([(words::CLEAR_TRACK, Train::Clear(track).into()), save], false);
            } else {
                self.buttons([save], false);
            }
        }
    }
}
