//! A Lab roster or stage change rebuilds the ordinary match. Only portable edits and input
//! frames follow it. Pawns, checkpoints and controllers belong to one world.
use super::{Command, MatchLoop, Session, Target, guarded, history, presets, remap, sim, words};
use crate::lab_setup::lab_slots;
use mvs_ui::menu::screens::sandbox::Display;
use mvs_ui::menu::training_config::LabConfig;

pub(crate) struct Resume {
    setup: Vec<Command>,
    prior: LabConfig,
    tracks: history::Tracks,
    target: Target,
    camera: Option<Target>,
    speed: f32,
    frozen: bool,
    display: Display,
}

impl std::fmt::Debug for Resume {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Resume").field("edits", &self.setup.len()).finish_non_exhaustive()
    }
}

impl Session {
    pub(super) fn roster(&mut self, w: &mvs_sim::World) -> Box<Resume> {
        let setup = guarded(|| presets::roster_setup(w)).and_then(Result::ok).unwrap_or_default();
        Box::new(Resume {
            setup,
            prior: self.parked.config.clone(),
            tracks: self.history.take_tracks(),
            target: self.menu.target,
            camera: self.menu.camera,
            speed: self.menu.speed,
            frozen: self.menu.frozen,
            display: self.menu.display,
        })
    }

    pub(super) fn restore_roster(&mut self, m: &mut MatchLoop, mut resume: Resume) {
        self.history.restore_tracks(resume.tracks);
        self.menu.speed = resume.speed;
        self.menu.frozen = resume.frozen;
        self.menu.display = resume.display;
        if let Some(lab) = &mut m.lab {
            lab.menu.session.toggles = resume.display.combos;
        }
        // The package loader can reject a custom fighter and return to the last playable
        // stage and roster. Remap only once we know which world actually loaded.
        let prior = &resume.prior;
        let next = &self.parked.config;
        let old = lab_slots(prior);
        let new = lab_slots(next);
        let changed: Vec<_> = old
            .iter()
            .copied()
            .filter(|&i| {
                let Some(replacement) = next.players.get(i) else { return true };
                let current = &prior.players[i];
                current.character != replacement.character || current.character.is_none()
            })
            .collect();
        let full = remap::commands(&mut resume.setup, &old, &new, &changed);
        remap::overrides(&mut resume.setup, prior, next);
        let target = |t| remap::target(t, &old, &new);
        resume.target = target(resume.target).unwrap_or(Target::Me);
        resume.camera = resume.camera.and_then(target);
        if prior.selected_map != next.selected_map {
            let starts = m.world.stage.spawns.iter().map(|p| [p.x, p.y]).cycle();
            new_stage(&mut resume.setup, starts);
        }
        // Validate on a disposable snapshot. An unsupported rule or package setting must never
        // leave half the bots in the new world, or move another bot into a missing one's slot.
        let try_setup = |cmds: &[Command]| {
            guarded(|| {
                let mut state = self.history.root_snapshot();
                presets::apply_roster(&mut state, cmds).map(|()| state)
            })
            .and_then(|r| r.map_err(|why| eprintln!("mvs: Lab Tools roster: {why}")).ok())
        };
        let count = resume.setup.len();
        let room = matches!(resume.setup.last(), Some(Command::Build(_)));
        let state = replay_roster(&mut resume.setup, try_setup);
        if full || resume.setup.len() < count {
            self.menu.notice = if room && !matches!(resume.setup.last(), Some(Command::Build(_))) {
                words::ROOM_SKIPPED
            } else if full {
                words::ROSTER_FULL
            } else {
                words::ROSTER_PARTIAL
            }
            .into();
            self.menu.notice_pulse = 1.;
        }
        if let Some(state) = state
            && self.history.apply_preset(m, state, None).is_ok()
        {
            for command in &resume.setup {
                self.presets.command(command);
            }
            self.menu.target = resume.target;
            self.menu.camera = Some(resume.camera.unwrap_or(Target::All));
        } else {
            self.menu.notice = words::ROSTER_FAILED.into();
            self.menu.notice_pulse = 1.;
        }
        // A removed player may also have been the last member of the selected team.
        if sim::targets(&m.world, self.menu.target).is_empty() {
            self.menu.target = Target::Me;
        }
    }
}

/// Positions on the old map can be underground or outside the new blast zones. Keep
/// the regular starts, spread extras over the new stage's spawns and let streams follow
/// their owners. A Build room stays intact until validated against the new stage.
fn new_stage(commands: &mut Vec<Command>, mut starts: impl Iterator<Item = [f32; 2]>) {
    commands.retain_mut(|command| {
        match command {
            Command::Launch { .. } => return false,
            Command::Spawn(spawn) => spawn.position = starts.next(),
            Command::Stream(spawn, ..) => spawn.position = None,
            _ => {}
        }
        true
    });
}

/// An incoming fighter can overlap a previously legal room. Retry the same lineup without any
/// blocks before giving up other edits. Keep the command log identical to the fork we install.
fn replay_roster<T>(commands: &mut Vec<Command>, attempt: impl Fn(&[Command]) -> Option<T>) -> Option<T> {
    let replay = |cmds: &mut Vec<Command>| {
        if let Some(state) = attempt(cmds) {
            return Some(state);
        }
        let (Command::Build(_), lineup) = cmds.split_last()? else { return None };
        let state = attempt(lineup)?;
        cmds.pop();
        Some(state)
    };
    if let Some(state) = replay(commands) {
        return Some(state);
    }
    // A package-specific edit failed. Try the bots and room together on a clean fork.
    let count = commands.len();
    commands.retain(|cmd| matches!(cmd, Command::Spawn(_) | Command::Build(_)));
    if commands.len() == count {
        return None;
    }
    replay(commands)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_sim::sandbox::build::{Block, UNIT};

    #[test]
    fn a_stage_change_discards_old_coordinates_but_keeps_bots_streams_and_the_room() {
        let spawn = sim::Spawn { position: Some([123., 456.]), ..Default::default() };
        let damage = Command::Damage(Target::One(0), 83.);
        let room = Command::Build(vec![Block { turns: 0, kind: Default::default(), x: 0., y: UNIT, w: UNIT, h: UNIT }]);
        let mut cmds = vec![
            Command::Launch { target: Target::One(0), position: Some([0., -10_000.]), velocity: None },
            damage.clone(),
            Command::Spawn(spawn.clone()),
            Command::Spawn(spawn.clone()),
            Command::Stream(spawn.clone(), 15, 2),
            room.clone(),
        ];
        let starts = [[-50., 10.], [50., 20.]];
        new_stage(&mut cmds, starts.into_iter().cycle());
        assert_eq!(
            cmds,
            [
                damage,
                Command::Spawn(sim::Spawn { position: Some(starts[0]), ..spawn.clone() }),
                Command::Spawn(sim::Spawn { position: Some(starts[1]), ..spawn.clone() }),
                Command::Stream(sim::Spawn { position: None, ..spawn }, 15, 2),
                room,
            ]
        );
    }

    #[test]
    fn roster_recovery_records_exactly_the_layout_and_edits_it_applied() {
        let block = Block { turns: 0, kind: Default::default(), x: 0., y: UNIT, w: UNIT, h: UNIT };
        let room = Command::Build(vec![block, Block { x: 2. * UNIT, ..block }]);
        let bot = Command::Spawn(Default::default());
        let damage = Command::Damage(Target::One(0), 83.);
        let original = vec![bot.clone(), damage.clone(), room.clone()];
        let mut cmds = original.clone();
        let state = replay_roster(&mut cmds, |plan| (!plan.contains(&room)).then(|| plan.to_vec())).unwrap();
        assert_eq!(state, [bot.clone(), damage.clone()]);
        assert_eq!(cmds, state);
        let mut cmds = original;
        let state = replay_roster(&mut cmds, |plan| (!plan.contains(&damage)).then(|| plan.to_vec())).unwrap();
        assert_eq!(state, [bot, room]);
        assert_eq!(cmds, state);
    }
}
