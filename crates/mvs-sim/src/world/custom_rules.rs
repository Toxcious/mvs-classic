//! A custom game's selected rules. A mode owns its two teams' score. A mutator can only queue
//! a warning and its falling hazard. All guests see the same post-movement, pre-effect tick.
use super::{World, flow, own_rules};
use crate::state::{StateHash, StateHasher};
use crate::{Event, Real, State, math, real};
use mvs_script::{Budget, Fault, Interface, WorldCommand, WorldProgram, WorldView};
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// One entry in a mutator's table of falling hazards. Times in ticks, distance in stage units.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Effect {
    pub warning: u32,
    pub fall: u32,
    pub radius: u32,
    pub damage: u32,
    pub knockback: u32,
}

#[derive(Debug)]
pub enum Kind {
    /// Without a guest, drop at a player's current column every `interval` ticks.
    Mutator { interval: Option<u32>, effects: Vec<Effect> },
    /// Without a guest, award a point for each `hold` uncontested ticks in `zone`.
    Mode { zone: Option<String>, hold: Option<u32>, target: u32 },
}

pub struct Definition {
    id: String,
    name: String,
    revision: String,
    settings: [i32; 8],
    kind: Kind,
    program: Option<Arc<dyn WorldProgram>>,
}

impl std::fmt::Debug for Definition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Definition").field("id", &self.id).field("revision", &self.revision).finish_non_exhaustive()
    }
}

impl Definition {
    /// Compile once. The caller hashes the very bytes read for the manifest and the guest.
    pub fn compile(
        id: &str,
        name: &str,
        revision: &str,
        settings: &[i32],
        kind: Kind,
        script: Option<&[u8]>,
    ) -> Result<Arc<Self>, String> {
        if settings.len() > 8 || (!settings.is_empty() && script.is_none()) {
            return Err("settings requires a script and holds up to eight integers".into());
        }
        let interface = match &kind {
            Kind::Mutator { interval, effects } => {
                if effects.is_empty() || effects.len() > 8 {
                    return Err("a mutator needs 1 to 8 effects".into());
                }
                for (i, e) in effects.iter().enumerate() {
                    if !(30..=300).contains(&e.warning)
                        || !(12..=120).contains(&e.fall)
                        || !(10..=180).contains(&e.radius)
                        || !(1..=25).contains(&e.damage)
                        || !(100..=3500).contains(&e.knockback)
                    {
                        return Err(format!(
                            "effect {i} needs warning 30..300, fall 12..120, radius 10..180, damage 1..25 and knockback 100..3500"
                        ));
                    }
                }
                if script.is_none() != interval.is_some() || interval.is_some_and(|t| !(60..=3600).contains(&t)) {
                    return Err("choose a script or interval 60..3600".into());
                }
                Interface::Mutator
            }
            Kind::Mode { zone, hold, target } => {
                if !(1..=10).contains(target) {
                    return Err("a mode needs a target of 1 to 10 points".into());
                }
                if script.is_none() != hold.is_some()
                    || hold.is_some_and(|t| zone.is_none() || !(1..=3600).contains(&t))
                {
                    return Err("choose a script or a zone and hold 1..3600".into());
                }
                Interface::Mode
            }
        };
        let program = script.map(|bytes| mvs_script::compile_world(bytes, interface)).transpose()?;
        let mut values = [0; 8];
        values[..settings.len()].copy_from_slice(settings);
        Ok(Arc::new(Self {
            id: id.into(),
            name: name.into(),
            revision: revision.into(),
            settings: values,
            kind,
            program,
        }))
    }
}

/// One warning, then a swept fall. A player can be hit just once per fall.
#[derive(State, Debug)]
struct Fall {
    x: Real,
    y: Real,
    index: usize,
    age: u32,
    struck: u32,
}

impl Fall {
    fn height(&self, e: Effect, age: u32) -> Real {
        self.y + 600.0 * (1.0 - real(age.saturating_sub(e.warning)) / real(e.fall))
    }
}

#[derive(State, Debug, Default)]
struct Progress {
    words: Vec<i32>,
    falls: Vec<Fall>,
    held: [u32; 2],
    signal: i32,
    fault: Option<&'static str>,
}

#[derive(State, Debug)]
struct Round {
    #[state(skip)]
    def: Arc<Definition>,
    state: Progress,
}

/// Empty unless explicitly selected in a custom game.
#[derive(Debug, Default)]
pub struct ActiveRules {
    rounds: Vec<Round>,
    seed: u32,
}

impl Clone for ActiveRules {
    fn clone(&self) -> Self {
        Self { rounds: self.rounds.clone(), seed: self.seed }
    }
    fn clone_from(&mut self, other: &Self) {
        self.rounds.clone_from(&other.rounds);
        self.seed = other.seed;
    }
}

impl StateHash for ActiveRules {
    fn hash_state(&self, h: &mut StateHasher) {
        if self.is_active() {
            self.seed.hash_state(h);
            self.rounds.len().hash_state(h);
            for r in &self.rounds {
                r.def.id.hash_state(h);
                r.def.revision.hash_state(h);
                r.def.settings.hash_state(h);
                r.state.hash_state(h);
            }
        }
    }
}

impl ActiveRules {
    pub fn new(defs: Vec<Arc<Definition>>) -> Result<Self, String> {
        if defs.len() > 4 || defs.windows(2).any(|p| p[0].id >= p[1].id) {
            return Err("select up to four distinct rules in ID order".into());
        }
        if defs.iter().filter(|d| matches!(d.kind, Kind::Mode { .. })).count() > 1 {
            return Err("only one mode can score a match".into());
        }
        let rounds = defs.into_iter().map(|def| Round { def, state: Progress::default() }).collect();
        let mut out = Self { rounds, seed: 0 };
        out.reset();
        Ok(out)
    }

    pub(super) fn reset(&mut self) {
        for r in &mut self.rounds {
            r.state = Progress::default();
            if r.def.program.is_some() {
                r.state.words.resize(1024, 0);
            }
        }
    }

    pub fn is_active(&self) -> bool {
        !self.rounds.is_empty()
    }

    /// The recorder identifies the exact approved definitions by their shared allocation.
    /// The order is the order in which the match runs them, also kept across rollback.
    pub fn definitions(&self) -> impl Iterator<Item = &Arc<Definition>> {
        self.rounds.iter().map(|r| &r.def)
    }

    /// The mode's title and target for the scoreboard and countdown.
    pub fn mode(&self) -> Option<(&str, i32)> {
        self.rounds.iter().find_map(|r| match r.def.kind {
            Kind::Mode { target, .. } => Some((r.def.name.as_str(), target.cast_signed())),
            _ => None,
        })
    }

    pub fn faults(&self) -> impl Iterator<Item = &str> {
        self.rounds.iter().filter(|r| r.state.fault.is_some()).map(|r| r.def.name.as_str())
    }

    /// A creator can correlate the first rejected callback with the manifest ID.
    pub fn diagnostics(&self) -> impl Iterator<Item = (&str, &'static str)> {
        self.rounds.iter().filter_map(|r| r.state.fault.map(|why| (r.def.id.as_str(), why)))
    }

    pub fn markers(&self) -> impl Iterator<Item = Marker> + '_ {
        self.rounds.iter().flat_map(|r| {
            r.state.falls.iter().filter_map(|fall| {
                let Kind::Mutator { effects, .. } = &r.def.kind else { return None };
                let e = effects[fall.index];
                let age = fall.age.saturating_sub(1);
                Some(Marker {
                    x: fall.x,
                    floor: fall.y,
                    radius: real(e.radius),
                    warning: real(e.warning.saturating_sub(age)) / real(e.warning),
                    height: (age >= e.warning).then(|| fall.height(e, age)),
                })
            })
        })
    }
}

/// Screen-independent state for one warning marker and its falling hazard.
#[derive(Debug)]
pub struct Marker {
    pub x: Real,
    pub floor: Real,
    pub radius: Real,
    pub warning: Real,
    pub height: Option<Real>,
}

impl World {
    /// Bind on the new world after stage setup, before rollback captures its first snapshot.
    pub fn activate_rules(&mut self, mut rules: ActiveRules) -> Result<(), String> {
        let s = &self.setup;
        if !rules.is_active() {
            return Ok(());
        }
        if self.flow.tick != 0 || !s.flow || s.local_play || s.mode.is_some() || s.arcade.is_some() || s.rules.is_none()
        {
            return Err("rules can only start with a custom game".into());
        }
        if rules.mode().is_some()
            && (crate::setup::team_slots(s) != 2 || s.rules.is_some_and(|r| r.stocks || r.duration <= 0.0))
        {
            return Err("a custom mode needs two teams, points and a time limit".into());
        }
        for r in &rules.rounds {
            if let Kind::Mode { zone: Some(zone), .. } = &r.def.kind
                && self.stage_zone(zone).is_none()
            {
                return Err(format!("{} needs the stage zone {zone}", r.def.name));
            }
        }
        // Keep the world's stream untouched. The initial state is derived from the match seed.
        rules.seed = self.rng.s.cast_unsigned();
        self.custom_rules = rules;
        Ok(())
    }

    pub fn objective_zone(&self) -> Option<[i32; 4]> {
        self.custom_rules.rounds.iter().find_map(|r| match &r.def.kind {
            Kind::Mode { zone: Some(zone), .. } => self.stage_zone(zone),
            _ => None,
        })
    }

    /// The sole team in control and, for timed objectives, its progress toward the next point.
    pub fn objective_control(&self) -> Option<(usize, Option<Real>)> {
        let team = owner(self, self.objective_zone()?)?;
        let fraction = self.custom_rules.rounds.iter().find_map(|r| match r.def.kind {
            Kind::Mode { hold: Some(ticks), .. } => Some(real(r.state.held[team]) / real(ticks)),
            _ => None,
        });
        Some((team, fraction))
    }
}

/// Players use their capsule centres. Multiple allies do not speed up the clock.
fn owner(w: &World, zone: [i32; 4]) -> Option<usize> {
    let [l, b, r, t] = zone.map(real);
    let mut team = None;
    for &id in &w.players {
        let f = w.fighter(id);
        if f.life.dead == 0.0 && (l..=r).contains(&f.body.x) && (b..=t).contains(&f.body.y) {
            let current = usize::try_from(f.team.team).ok()?;
            if current >= 2 || team.is_some_and(|other| other != current) {
                return None;
            }
            team = Some(current);
        }
    }
    team
}

/// Events are from this step only. Previous presentation buffers can differ between peers.
fn view(w: &World, tick: u32, event_start: usize) -> WorldView {
    let int = math::to_int32;
    let players = w
        .players
        .iter()
        .map(|&id| {
            let f = w.fighter(id);
            [
                f.id,
                f.team.team,
                int(f.body.x),
                int(f.body.y),
                i32::from(f.life.dead == 0.0),
                int(f.stats.damage),
                f.stats.kos,
                f.stats.ring_outs,
            ]
        })
        .collect();
    let events = w
        .events
        .iter()
        .skip(event_start)
        // A pawn's queued hits move to the world at the very end of the frame.
        .chain(w.players.iter().flat_map(|&f| &w.fighter(f).events))
        .filter_map(|e| match e {
            Event::Hit { attacker, victim, damage, x, y, .. } => {
                Some([1, *attacker, *victim, int(*damage), int(*x), int(*y), 0, 0])
            }
            Event::Ko { fighter } => Some([2, *fighter, 0, 0, 0, 0, 0, 0]),
            _ => None,
        })
        .take(256)
        .collect();
    WorldView { tick, seed: w.custom_rules.seed, hazards: w.setup.allow_hazards, players, events, ..Default::default() }
}

pub(super) fn tick(w: &mut World, event_start: usize) {
    if !w.custom_rules.is_active() || !w.flow.match_started || w.flow.match_over {
        return;
    }
    let elapsed = (w.flow.tick - w.flow.match_start_tick).cast_unsigned();
    let mut guest = w
        .custom_rules
        .rounds
        .iter()
        .any(|r| r.def.program.is_some() && r.state.fault.is_none())
        .then(|| view(w, elapsed, event_start));
    let mut scores = [0u32; 2];
    let mut finish = None;
    for i in 0..w.custom_rules.rounds.len() {
        let def = w.custom_rules.rounds[i].def.clone();
        let zone = match &def.kind {
            Kind::Mode { zone: Some(z), .. } => w.stage_zone(z),
            _ => None,
        };
        let team = zone.and_then(|z| owner(w, z));
        if let Some(program) = &def.program {
            let Some(v) = &mut guest else { continue };
            let s = &mut w.custom_rules.rounds[i].state;
            if s.fault.is_some() {
                continue;
            }
            v.settings = def.settings;
            v.phase = s.signal;
            v.objects.clear();
            let [l, b, r, t] = zone.unwrap_or_default();
            v.objects.push([
                l,
                b,
                r,
                t,
                team.map_or(-1, |t| i32::try_from(t).expect("a team")),
                i32::from(zone.is_some()),
                0,
                0,
            ]);
            let mut board = [0; 8];
            for (dst, &src) in board.iter_mut().zip(&w.flow.team_knockouts) {
                *dst = math::to_int32(src);
            }
            v.objects.push(board);
            let mut words = [0; 1024];
            words.copy_from_slice(&s.words);
            let commands = match program.tick(v, &mut words, &mut Budget::default()) {
                Ok(commands) => commands,
                Err(fault) => {
                    s.fault = Some(match fault {
                        Fault::Unavailable => {
                            // Peers may have completed their callback. Match the fighter and stage failure path.
                            w.script_failed.store(true, std::sync::atomic::Ordering::Relaxed);
                            "runtime unavailable"
                        }
                        Fault::Overrun => "script budget exceeded",
                        Fault::Trap => "script trapped",
                        Fault::Invalid(why) => why,
                    });
                    continue;
                }
            };
            if apply(&def.kind, s, commands, &board, &mut scores, &mut finish) {
                s.words.copy_from_slice(&words);
            } else {
                // Refuse the whole callback. A mode with a bad script can still time out.
                s.fault = Some("invalid rule commands");
            }
        } else {
            match &def.kind {
                Kind::Mode { hold: Some(hold), .. } => {
                    if let Some(t) = team {
                        let time = &mut w.custom_rules.rounds[i].state.held[t];
                        *time += 1;
                        if *time == *hold {
                            *time = 0;
                            scores[t] = 1;
                        }
                    }
                }
                Kind::Mutator { interval: Some(interval), effects }
                    if elapsed > 0 && elapsed.is_multiple_of(*interval) && !w.players.is_empty() =>
                {
                    let pick =
                        usize::try_from((elapsed / *interval).wrapping_add(w.custom_rules.seed)).expect("u32 fits");
                    let player = w.players[pick % w.players.len()];
                    let x = w.fighter(player).body.x;
                    // Keep the landing height at the time of the warning even if the platform moves.
                    let ground =
                        if own_rules::parked(w) { crate::ai::support::nearest(w, player) } else { w.stage.ground };
                    let y = math::narrow(ground.top);
                    let index = pick % effects.len();
                    w.custom_rules.rounds[i].state.falls.push(Fall { x, y, index, age: 0, struck: 0 });
                }
                _ => {}
            }
        }
    }
    for i in 0..w.custom_rules.rounds.len() {
        let def = w.custom_rules.rounds[i].def.clone();
        if let Kind::Mutator { effects, .. } = &def.kind {
            let mut falls = std::mem::take(&mut w.custom_rules.rounds[i].state.falls);
            falls.retain_mut(|f| advance(w, f, effects[f.index]));
            w.custom_rules.rounds[i].state.falls = falls;
        }
    }
    if let Some((_, target)) = w.custom_rules.mode() {
        for (t, points) in scores.into_iter().enumerate() {
            if points != 0 {
                let team = i32::try_from(t).expect("two teams");
                flow::update_team_score(w, team, real(points));
                if w.flow.team_knockouts[t] >= real(target) && finish.is_none() {
                    finish = Some(team);
                }
            }
        }
        if let Some(team) = finish {
            flow::handle_win_loss(w, team);
            flow::result_vo(w, team);
        }
    }
}

/// Validate against this rule's resources first. No command in a refused batch changes the world.
fn apply(
    kind: &Kind,
    state: &mut Progress,
    commands: Vec<WorldCommand>,
    board: &[i32; 8],
    scores: &mut [u32; 2],
    finish: &mut Option<i32>,
) -> bool {
    let mut count = state.falls.len();
    let mut points = [0u32; 2];
    let mut winner = None;
    let mut signal = None;
    for cmd in &commands {
        match (kind, cmd) {
            (Kind::Mutator { effects, .. }, WorldCommand::Effect { index, .. })
                if usize::try_from(*index).is_ok_and(|i| i < effects.len()) && count < 8 =>
            {
                count += 1
            }
            (Kind::Mode { target, .. }, WorldCommand::Score { team, points: n })
                if *team < 2 && (1..=*target).contains(n) && points[usize::try_from(*team).expect("team")] == 0 =>
            {
                points[usize::try_from(*team).expect("team")] = *n
            }
            (Kind::Mode { .. }, WorldCommand::Finish { team }) if *team < 2 && winner.is_none() => {
                winner = Some(team.cast_signed())
            }
            (_, WorldCommand::Signal(value)) if signal.is_none() => signal = Some(*value),
            _ => return false,
        }
    }
    if let Kind::Mode { target, .. } = kind {
        for (t, amount) in points.iter_mut().enumerate() {
            let remaining = target.saturating_sub(board[t].cast_unsigned());
            if *amount != 0 && *amount >= remaining {
                let team = i32::try_from(t).expect("two teams");
                if winner.is_some_and(|other| other != team) {
                    return false;
                }
                *amount = remaining;
                winner = Some(team);
            }
        }
        *scores = points;
        *finish = winner;
    }
    if let Some(value) = signal {
        state.signal = value;
    }
    for cmd in commands {
        if let WorldCommand::Effect { index, x, y } = cmd {
            state.falls.push(Fall {
                x: real(x),
                y: real(y),
                index: usize::try_from(index).expect("validated"),
                age: 0,
                struck: 0,
            });
        }
    }
    true
}

fn advance(w: &mut World, f: &mut Fall, e: Effect) -> bool {
    let age = f.age;
    if age > e.warning + e.fall {
        return false;
    }
    f.age += 1;
    if age < e.warning {
        return true;
    }
    let radius = real(e.radius);
    let top = f.height(e, age - 1) + radius;
    let bottom = f.height(e, age) - radius;
    for slot in 0..w.players.len() {
        let id = w.players[slot];
        let pawn = w.fighter(id);
        let bit = 1 << slot;
        if f.struck & bit == 0
            && (pawn.body.x - f.x).abs() <= radius
            && (bottom..=top).contains(&pawn.body.y)
            && own_rules::can_apply_effect(w, id)
        {
            f.struck |= bit;
            own_rules::rule_hit(
                w,
                id,
                crate::name!("Chaos_LavaFloor"),
                [real(e.damage), real(e.knockback), 4.0],
                crate::fighter::moves::V2 { x: 0.0, y: 1.0 },
                crate::name!("sfx_shared_combat_firewall_ignite"),
            );
        }
    }
    true
}
