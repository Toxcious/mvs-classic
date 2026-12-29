//! Ten local Lab Tools presets with one undo of the last load.
mod checkpoint;
mod file;
#[cfg(test)]
mod tests;

use super::history::{self, History};
use crate::run::MatchLoop;
use checkpoint::{Checkpoint, Edit, MAX_EDITS, MAX_STEPS};
use file::{FORMAT, Requirements, Scenario, read, save, title};
use mvs_protocol::match_wire::WireInput;
use mvs_sim::{
    InputState, World,
    sandbox::{self, Command, Spawn, Target},
    state::hash_of,
};
use mvs_ui::menu::{
    custom_text::sandbox::files as words,
    screens::sandbox::{Preset, SandboxMenu},
};
use std::path::{Path, PathBuf};

type Tracks = Vec<Vec<WireInput>>;

struct Undo {
    previous: Box<history::Undo>,
    checkpoint: Option<Checkpoint>,
}

#[derive(Default)]
pub(super) struct Presets {
    folder: PathBuf,
    players: usize,
    root: u64,
    checkpoint: Option<Checkpoint>,
    undo: Option<Undo>,
}

impl Presets {
    pub(super) fn begin(&mut self, m: &MatchLoop, data: &Path, menu: &mut SandboxMenu) {
        self.folder = data.join("Sandbox");
        self.players = m.world.players.len();
        self.root = hash_of(&m.world);
        self.reset();
        menu.presets = std::array::from_fn(|i| title(&self.slot(i)));
    }

    fn slot(&self, index: usize) -> PathBuf {
        self.folder.join(format!("slot-{:02}.json", index + 1))
    }

    pub(super) fn reset(&mut self) {
        self.checkpoint = Some(Checkpoint::new(self.root));
        self.undo = None;
    }

    pub(super) fn branched(&mut self) {
        // The new line can contain an edit at the same tick from an entirely different attempt.
        self.checkpoint = None;
    }

    pub(super) fn command(&mut self, command: &Command) {
        let Some(c) = &mut self.checkpoint else { return };
        let too_large = if let Command::Build(room) = command {
            let previous: usize = c
                .edits
                .iter()
                .map(|edit| match &edit.command {
                    Command::Build(blocks) => blocks.len(),
                    _ => 0,
                })
                .sum();
            previous.saturating_add(room.len()) > file::BLOCK_BUDGET
        } else {
            false
        };
        if self.players == 0 || c.edits.len() == MAX_EDITS || too_large {
            self.branched();
        } else {
            // Even two layout edits on the same paused frame can release a rider between them.
            // Keep each confirmed edit in exact playback. Only the portable setup collapses them.
            c.edits.push(Edit { tick: c.steps.len() / self.players, command: command.clone() });
        }
    }

    pub(super) fn step(&mut self, inputs: &[InputState]) {
        let Some(c) = &mut self.checkpoint else { return };
        if inputs.len() != self.players || c.steps.len() >= self.players * MAX_STEPS {
            self.branched();
        } else {
            c.steps.extend(inputs.iter().map(mvs_net::codec::encode));
        }
    }

    fn capture(
        &self,
        m: &MatchLoop,
        history: &History,
        menu: &SandboxMenu,
        fallback: String,
    ) -> Result<Scenario, String> {
        let name = if menu.name.is_empty() { fallback } else { menu.name.clone() };
        if sandbox::build::blocks(&m.world).len() > file::BLOCK_BUDGET {
            return Err(words::LARGE.into());
        }
        let portable = setup(&m.world)?;
        let checkpoint = if menu.settings_only {
            checkpoint::apply_setup(&mut history.root_snapshot(), &portable)?;
            None
        } else {
            let mut c = self.checkpoint.clone().ok_or(words::HISTORY)?;
            if c.steps.len() != history.ticks() as usize * self.players {
                return Err(words::HISTORY.into());
            }
            c.end = hash_of(&m.world);
            // Possession can make a sequence unreproducible from base-slot inputs alone.
            // Verify on a throwaway fork before replacing a usable save.
            let restored = c.play(history.root_snapshot(), self.players)?;
            if setup(&restored.world)? != portable {
                return Err(words::MISMATCH.into());
            }
            Some(c)
        };
        Ok(Scenario {
            name,
            icon: menu.preset_icon,
            format: FORMAT,
            game: mvs_version::VERSION.into(),
            needs: Requirements::capture(m)?,
            seed: m.seed,
            setup: portable,
            tracks: if menu.include_tracks { history.tracks() } else { Vec::new() },
            checkpoint,
        })
    }

    pub(super) fn action(
        &mut self,
        action: Preset,
        m: &mut MatchLoop,
        menu: &mut SandboxMenu,
        history: &mut History,
    ) -> Result<Option<String>, String> {
        match action {
            Preset::Undo => {
                let undo = self.undo.take().ok_or(words::EMPTY)?;
                history.undo_preset(m, *undo.previous);
                self.checkpoint = undo.checkpoint;
                Ok(Some(words::UNDONE.into()))
            }
            Preset::Save(i) => {
                if i >= menu.presets.len() {
                    return Err(words::INVALID.into());
                }
                let file = self.capture(m, history, menu, words::slot(i))?;
                save(&self.slot(i), &file)?;
                menu.saved_preset(i, file.name, file.icon);
                menu.notice = words::SAVED.into();
                Ok(None)
            }
            Preset::Load(i) => {
                if i >= menu.presets.len() {
                    return Err(words::INVALID.into());
                }
                let mut file = read(&self.slot(i))?;
                file.needs.check(m)?;
                let (state, checkpoint, result) = if !menu.settings_only
                    && let Some(c) = file.checkpoint.take()
                {
                    if file.seed != m.seed || c.root != self.root {
                        return Err(words::ROOT.into());
                    }
                    let restored = c.play(history.root_snapshot(), self.players)?;
                    // Lab Tools sliders do not contribute to the network state hash.
                    // Check them too so that a checkpoint cannot silently replace the stored setup.
                    if setup(&restored.world)? != file.setup {
                        return Err(words::MISMATCH.into());
                    }
                    (restored, Some(c), words::RESTORED)
                } else {
                    let mut state = history.root_snapshot();
                    checkpoint::apply_setup(&mut state, &file.setup)?;
                    let c = Checkpoint::from_setup(self.root, file.setup);
                    (state, c, words::SETUP)
                };
                let tracks = (menu.include_tracks && !file.tracks.is_empty()).then_some(file.tracks);
                let previous = history.save_preset(m);
                history.apply_preset(m, state, tracks)?;
                self.undo = Some(Undo { previous, checkpoint: std::mem::replace(&mut self.checkpoint, checkpoint) });
                menu.target = Target::Me;
                Ok(Some(result.into()))
            }
        }
    }
}

pub(super) fn roster_setup(w: &World) -> Result<Vec<Command>, String> {
    let mut setup = setup(w)?;
    // Hits can take a living fighter past the maximum editable value.
    // Preserve the rest of the lineup when returning through the normal editor.
    for command in &mut setup {
        match command {
            Command::Damage(_, damage) | Command::Spawn(Spawn { damage, .. }) => {
                *damage = damage.clamp(0., 9999.);
            }
            _ => {}
        }
    }
    Ok(setup)
}

pub(super) fn apply_roster(state: &mut crate::highlight::keep::Kept, cmds: &[Command]) -> Result<(), String> {
    checkpoint::apply_setup(state, cmds)
}

/// Restore only the values an opening effect would change again. Other draws
/// need the original order. Underdog, for example, reads damage to pick a fighter.
/// A queued draw has yet to run. Never reorder exact input history.
fn restore_order(setup: &mut [Command]) {
    let mut damage = false;
    let mut position = false;
    let mut end = 0;
    for (i, cmd) in setup.iter().enumerate() {
        let keys = match cmd {
            Command::Spin(keys) if !keys.starts_with("next:") => keys,
            Command::UnderdogDraw(_, keys) => keys,
            Command::Mutator(key, true) => key,
            _ => continue,
        };
        for key in keys.split('#') {
            match key {
                "Chaos_DamageSwap" | "Chaos_FreshStart" | "Chaos_BuyNowPayLater" => damage = true,
                "Chaos_Shuffle" => position = true,
                _ => continue,
            }
            end = i + 1;
        }
    }
    setup[..end].sort_by_key(|cmd| {
        (damage && matches!(cmd, Command::Damage(..))) || (position && matches!(cmd, Command::Launch { .. }))
    });
}

/// A portable setup never refers to a slot before creating it. Replay commands are stored separately.
fn setup(w: &World) -> Result<Vec<Command>, String> {
    let s = w.sandbox.as_ref().ok_or(words::INVALID)?;
    let mut setup = vec![Command::World(s.environment)];
    let blast = w.stage.blast;
    for (index, &id) in w.players.iter().enumerate() {
        let f = w.fighter(id);
        let target = Target::One(index);
        let y = mvs_sim::fighter::actor_y(w, id);
        if f.life.dead == 0.0
            && (blast.left..=blast.right).contains(&f.body.x)
            && (blast.bottom..=blast.top).contains(&y)
        {
            setup.push(Command::Launch { target, position: Some([f.body.x, y]), velocity: None });
        }
        // saved() writes each locked value alongside the setting that owns it.
        if !sandbox::settings(w, id).lock_damage {
            setup.push(Command::Damage(target, f.stats.damage));
        }
    }
    for id in sandbox::crowd::extras(w) {
        setup.push(Command::Spawn(sandbox::crowd::describe(w, id).ok_or(words::INVALID)?));
    }
    setup.extend(sandbox::saved(w));
    for (index, id) in sandbox::fighters(w).into_iter().enumerate() {
        let target = Target::One(index);
        setup.extend(sandbox::combat::saved(w, id, target));
        setup.extend(sandbox::powers::saved(w, id, target));
        setup.extend(sandbox::effects::saved(w, id, target));
    }
    setup.extend(sandbox::mutators::commands(w));
    restore_order(&mut setup);
    setup.extend(sandbox::stream::saved_stream(w));
    // Validate the entire room against the final positions and sizes of all fighters on load.
    // The entry fork has no blocks, so a clear uses the same representation as an older preset.
    let layout = sandbox::build::blocks(w);
    if !layout.is_empty() {
        setup.push(Command::Build(layout.to_vec()));
    }
    Ok(setup)
}
