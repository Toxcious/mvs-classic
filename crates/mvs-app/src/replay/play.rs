//! (the port's own) A replay played: each tick its recorded inputs, its bots thinking again as they did (a recorded
//! bot's input taking the place of its thought), its tick events before their step, and its state hashes compared as
//! the World reaches them; a World that is not the one recorded (a replay of other match code) plays on, noted. A
//! seek goes back to the World kept at the last CHECK_EVERY ticks before its spot (or on from where the playback is)
//! and steps it there headless, its hashes compared as on any tick.

use std::path::Path;

use mvs_sim::InputState;
use mvs_sim::ai::bt::BtBot;
use mvs_sim::world::World;

use super::file::{ReplayFile, TickEvent};

/// No input (a slot nobody drives).
const NO_INPUT: InputState = mvs_sim::input::NO_INPUT;

/// The bots' inputs of the tick: a bot's slot's controller thinks before the step. `online`: as an online session's
/// bots, on the slot's own fighter; else on the fighter the slot drives (under the Chaos Wheel's Body Swap its
/// opponent's).
pub fn think(world: &mut World, bots: &mut [Option<BtBot>], inputs: &mut [InputState], online: bool) {
    for (slot, bot) in bots.iter_mut().enumerate() {
        if let Some(bot) = bot {
            let me = if online { world.players[slot] } else { mvs_sim::world::wheel_events::controlled(world, slot) };
            inputs[slot] = bot.think(world, me);
        }
    }
}

/// A recorded input's place in its stream.
#[derive(Clone, Copy, Debug, Default)]
struct At {
    run: usize,
    used: u32,
}

/// Every this many ticks (10 s of the match) the World is kept, so a seek back steps at most this many headless.
pub const CHECK_EVERY: u32 = 600;

/// Where a playback is in its file.
#[derive(Clone, Debug, Default)]
struct Cursor {
    /// The ticks stepped.
    next: u32,
    at: Vec<At>,
    event: usize,
    hash: usize,
    /// The hashes compared.
    checked: usize,
}

/// The World and the bots as they were at a tick, and where the file was.
#[derive(Clone, Debug)]
struct Kept {
    cur: Cursor,
    world: World,
    bots: Vec<Option<BtBot>>,
}

/// A seek under way: the tick it goes to and the one its headless steps began at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seek {
    pub to: u32,
    pub from: u32,
}

/// A replay playing.
#[derive(Debug)]
pub struct Playback {
    pub file: ReplayFile,
    cur: Cursor,
    /// The first tick whose World was not the one recorded: the replay plays on from it as this game plays it.
    pub drifted: Option<u32>,
    /// The kept Worlds, by tick (every CHECK_EVERY from 0, as far as it has played).
    kept: Vec<Kept>,
    /// The seek under way.
    pub seek: Option<Seek>,
}

/// What a tick of the playback did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Played {
    /// The World stepped.
    Stepped,
    /// The replay is over, played the same to its end.
    End,
}

impl Playback {
    pub fn new(file: ReplayFile) -> Playback {
        let at = vec![At::default(); file.streams.len()];
        let cur = Cursor { at, ..Cursor::default() };
        Playback { file, cur, drifted: None, kept: Vec::new(), seek: None }
    }

    /// (the port's own) A playback of `file` from tick `tick` (the ticks stepped) on, `world` and `bots` the match's
    /// as they were there (the KO cam's kept state, `crate::highlight`): each stream at its input of that tick, the
    /// tick events and hashes before it passed (one of that tick still applied and compared), the state kept as the
    /// playback's first, so a seek goes back no further. The caller's World and bots go on from where they are.
    pub fn at(file: ReplayFile, tick: u32, world: &World, bots: &[Option<BtBot>]) -> Playback {
        let at = file
            .streams
            .iter()
            .map(|s| {
                let mut left = tick;
                for (run, r) in s.runs.iter().enumerate() {
                    if left < r.ticks {
                        return At { run, used: left };
                    }
                    left -= r.ticks;
                }
                At { run: s.runs.len(), used: 0 }
            })
            .collect();
        let event = file.events.iter().take_while(|e| e.0 < tick).count();
        let hash = file.hashes.iter().take_while(|h| h.0 < tick).count();
        let cur = Cursor { next: tick, at, event, hash, checked: 0 };
        let mut world = world.clone();
        world.events.clear();
        let kept = vec![Kept { cur: cur.clone(), world, bots: bots.to_vec() }];
        Playback { file, cur, drifted: None, kept, seek: None }
    }

    /// The hashes compared.
    pub fn checked(&self) -> usize {
        self.cur.checked
    }

    /// What the playback found, as the match leaves (its World's end may come with its last tick, before the loop
    /// asks for another): the end's events and hash once every tick is stepped, else how far it went.
    pub fn verdict(&mut self, world: &mut World) -> String {
        let (ticks, of) = (self.cur.next, self.file.header.ticks);
        if ticks >= of {
            self.tick(world, &mut [], &mut Vec::new());
        }
        let checked = self.cur.checked;
        let how = match self.drifted {
            None => format!("the same at its {checked} hashes"),
            Some(t) => format!("the same at {checked} hashes, then not the World recorded from tick {t} on"),
        };
        if ticks < of {
            format!("left at tick {ticks} of {of}, {how}")
        } else {
            format!("played to its end ({of} ticks), {how}")
        }
    }

    /// The ticks stepped.
    pub fn ticks(&self) -> u32 {
        self.cur.next
    }

    /// The replay's length in ticks.
    pub fn length(&self) -> u32 {
        self.file.header.ticks
    }

    /// A seek to tick `to` begun (clamped to the replay): the World and the bots put back to the last kept at or
    /// before it when it is behind, or when one kept is nearer it than where the playback is; the steps on to it are
    /// `seek_steps`'. The tick it goes to.
    pub fn seek_to(&mut self, world: &mut World, bots: &mut [Option<BtBot>], to: u32) -> u32 {
        let to = to.min(self.file.header.ticks);
        if let Some(k) = self.kept.iter().rev().find(|k| k.cur.next <= to)
            && (to < self.cur.next || k.cur.next > self.cur.next)
        {
            *world = k.world.clone();
            world.events.clear();
            for (b, kb) in bots.iter_mut().zip(&k.bots) {
                b.clone_from(kb);
            }
            self.cur.clone_from(&k.cur);
        }
        self.seek = (to != self.cur.next).then_some(Seek { to, from: self.cur.next });
        to
    }

    /// Up to `most` headless ticks of the seek under way (each as `tick`: its hashes compared, its events dropped).
    /// How far it has come (0 to 1) while it goes on; None once it is there (or there is none).
    pub fn seek_steps(
        &mut self,
        world: &mut World,
        bots: &mut [Option<BtBot>],
        inputs: &mut Vec<InputState>,
        most: u32,
    ) -> Option<f64> {
        let s = self.seek?;
        for _ in 0..most {
            if self.cur.next >= s.to {
                break;
            }
            self.tick(world, bots, inputs);
        }
        world.events.clear();
        if self.cur.next >= s.to {
            self.seek = None;
            return None;
        }
        Some(f64::from(self.cur.next - s.from) / f64::from((s.to - s.from).max(1)))
    }

    /// The World kept at a CHECK_EVERY tick the playback reaches for the first time.
    fn keep(&mut self, world: &World, bots: &[Option<BtBot>]) {
        let next = self.cur.next;
        if !next.is_multiple_of(CHECK_EVERY) || self.kept.last().is_some_and(|k| k.cur.next >= next) {
            return;
        }
        let mut world = world.clone();
        world.events.clear();
        self.kept.push(Kept { cur: self.cur.clone(), world, bots: bots.to_vec() });
    }

    /// The recording's own bots thought as it did: an online match's on the slot's fighter.
    pub fn online(&self) -> bool {
        self.file.header.kind.online()
    }

    /// The tick's events (those recorded before the step of tick `next`), applied.
    fn events(&mut self, world: &mut World) {
        while let Some(&(t, e)) = self.file.events.get(self.cur.event)
            && t <= self.cur.next
        {
            match e {
                TickEvent::WinLoss { team } => {
                    if !world.flow.match_over {
                        mvs_sim::world::flow::handle_win_loss(world, team);
                    }
                }
            }
            self.cur.event += 1;
        }
    }

    /// The hash recorded at `next` ticks compared with the World's: the first that differs noted (`drifted`), none
    /// compared after it.
    fn compare(&mut self, world: &World) {
        while let Some(&(t, h)) = self.file.hashes.get(self.cur.hash)
            && t <= self.cur.next
        {
            self.cur.hash += 1;
            if t < self.cur.next || self.drifted.is_some() {
                continue;
            }
            let ours = super::record::hash(world);
            if ours != h {
                eprintln!("mvs: replay: the World at tick {t} is not the one recorded ({ours:08x}, recorded {h:08x})");
                self.drifted = Some(t);
                continue;
            }
            self.cur.checked += 1;
        }
    }

    /// One tick: the hash recorded before it compared, its events applied, its inputs (the bots' thought, the
    /// recorded ones) in `inputs`, the World stepped. At the end the last events and hash.
    pub fn tick(&mut self, world: &mut World, bots: &mut [Option<BtBot>], inputs: &mut Vec<InputState>) -> Played {
        if self.cur.next >= self.file.header.ticks {
            self.events(world);
            self.compare(world);
            return Played::End;
        }
        self.keep(world, bots);
        self.compare(world);
        world.events.clear();
        self.events(world);
        inputs.clear();
        inputs.resize(self.file.header.inputs, NO_INPUT);
        // (every bot thinks, as its thinking writes to the World; a local match's recorded bot input takes the place
        // of its thought. An online line's bot slots are the session's, not the bot's input: the thought stands.)
        if self.online() {
            self.inputs(inputs);
            think(world, bots, inputs, true);
        } else {
            think(world, bots, inputs, false);
            self.inputs(inputs);
        }
        world.step(inputs);
        self.cur.next += 1;
        Played::Stepped
    }

    /// The recorded inputs of tick `next` in their slots of `inputs`.
    fn inputs(&mut self, inputs: &mut [InputState]) {
        for ((s, at), &slot) in self.file.streams.iter().zip(&mut self.cur.at).zip(&self.file.header.humans) {
            let Some(run) = s.runs.get(at.run) else { continue };
            inputs[slot] = mvs_net::codec::decode(&run.input);
            at.used += 1;
            if at.used >= run.ticks {
                *at = At { run: at.run + 1, used: 0 };
            }
        }
    }
}

/// A replay played to its end on `world` (made of its set-up and seed) with `bots` (its set-up's): the hashes it
/// compared, or the tick whose World was not the one recorded.
pub fn play_through(file: ReplayFile, world: &mut World, bots: &mut [Option<BtBot>]) -> Result<usize, String> {
    let mut p = Playback::new(file);
    let mut inputs = Vec::new();
    while p.tick(world, bots, &mut inputs) == Played::Stepped {}
    match p.drifted {
        None => Ok(p.cur.checked),
        Some(t) => Err(format!("the World at tick {t} is not the one recorded")),
    }
}

/// The match a replay file plays (`--play-replay`). Other match code or data earns a warning.
/// A retired map or a missing mod cannot play.
pub fn start_of(path: &Path, content: &str) -> Result<crate::app::MatchStart, String> {
    start_of_in(path, content, &mvs_settings::data_dir(None))
}

/// The trusted profile comes from the game launch, even for a replay outside the profile.
pub fn start_of_in(path: &Path, content: &str, data: &Path) -> Result<crate::app::MatchStart, String> {
    load(path, content, data).map(Watch::start).map_err(|e| format!("{}: {e}", path.display()))
}

/// Send only the recording and approved packages from the loader. MatchStart itself
/// can hold live menu and networking state that belongs on the frame thread.
#[derive(Debug)]
pub(crate) struct Watch {
    file: ReplayFile,
    setup: mvs_sim::MatchSetup,
    layout: Option<std::sync::Arc<mvs_stage::Layout>>,
    mods: super::deps::Restored,
}

impl Watch {
    pub(crate) fn start(self) -> crate::app::MatchStart {
        let h = &self.file.header;
        let mut start = crate::app::MatchStart::new(self.setup, crate::app::MatchKind::Playback { file: None }, h.seed);
        start.layout = self.layout;
        start.custom_rules = self.mods.rules;
        #[cfg(feature = "custom-fighters")]
        {
            start.fighters = self.mods.fighters;
        }
        start.stage.clone_from(&h.stage);
        start.map.clone_from(&h.map);
        start.agreed_stage = h.stage_package.as_ref().map(|p| p.digest.clone());
        start.me = h.me;
        start.usernames.clone_from(&h.names);
        start.weather = h.weather;
        start.kind = crate::app::MatchKind::Playback { file: Some(Box::new(self.file)) };
        start
    }
}

/// Keep file diagnostics in the log while giving the player the remedy in the replay list.
pub(crate) fn for_menu(path: &Path, content: &str, data: &Path) -> Result<Watch, String> {
    load(path, content, data).map_err(|e| {
        eprintln!("mvs: replay: {}: {e}", path.display());
        match e {
            WatchError::Mod(why) => why,
            WatchError::File(_) => mvs_ui::menu::custom_text::REPLAY_UNREADABLE.to_owned(),
        }
    })
}

#[derive(Debug, thiserror::Error)]
enum WatchError {
    #[error("{0}")]
    File(String),
    #[error("{0}")]
    Mod(String),
}

fn load(path: &Path, content: &str, data: &Path) -> Result<Watch, WatchError> {
    let file = ReplayFile::read(path).map_err(|e| WatchError::File(e.to_string()))?;
    if let Some(e) = file.other_build(content) {
        eprintln!("mvs: replay: {}: {e}", path.display());
    }
    let h = &file.header;
    if super::stage::retired(h) {
        return Err(WatchError::Mod(format!(
            "{} ({})",
            mvs_ui::menu::custom_text::REPLAY_MAP_GONE,
            h.map.as_deref().unwrap_or_default()
        )));
    }
    super::deps::validate(h).map_err(WatchError::Mod)?;
    let setup = super::file::setup_of(h).map_err(WatchError::File)?;
    let layout = super::stage::check(h, true, Some(data)).map_err(WatchError::Mod)?;
    let mods = super::deps::restore(&h.dependencies, data, &setup).map_err(WatchError::Mod)?;
    Ok(Watch { file, setup, layout, mods })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mvs_data::GameData;
    use mvs_net::link::{MatchLink, SimNet, Way, Ways};
    use mvs_net::session::{Session, SessionConfig, SlotKind};
    use mvs_protocol::match_wire::TICK_MS;
    use mvs_protocol::weather::Weather;
    use mvs_sim::setup::{MatchPlayer, MatchSetup};

    use super::super::file::{ReplayError, ReplayKind, TickEvent};
    use super::super::record::{Begin, Recorder, record_line};
    use super::*;

    /// A device that moves, jumps and attacks, the same for a slot each run.
    fn device(slot: usize, frame: u32) -> InputState {
        use mvs_sim::input::{AttackBtn, Btn, Order};
        // Put both directions and their releases across the first replay hash, in each slot's press order.
        if frame == 599 {
            let mut keys = [Some(Btn::Attack), Some(Btn::Special), None, None, None];
            if slot == 1 {
                keys.swap(0, 1);
            }
            let mut i = InputState {
                x: 1.,
                attack: true,
                special: true,
                order: Some(Order { len: 2, btns: keys, ..Order::default() }),
                ..NO_INPUT
            };
            i.set_press_dir(AttackBtn::Attack, 0, true);
            i.set_press_dir(AttackBtn::Special, 3, false);
            return i;
        }
        if frame == 600 {
            let mut i = NO_INPUT;
            i.release(AttackBtn::Attack);
            i.release(AttackBtn::Special);
            return i;
        }
        let slot = u32::try_from(slot).unwrap();
        let phase = (frame / 20 + slot) % 3;
        InputState {
            x: mvs_sim::math::real(f64::from(phase) - 1.0),
            attack: frame % 7 == slot,
            special: frame % 53 == slot,
            jump: frame.is_multiple_of(45),
            ..InputState::default()
        }
    }

    /// The store's data for `setup` on the trace stage; None (said) with no store.
    fn data_for(setup: &MatchSetup) -> Option<Arc<GameData>> {
        let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
            eprintln!("note: no store; nothing checked");
            return None;
        };
        let keys = mvs_sim_trace::keys_of(setup);
        let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        Some(Arc::new(GameData::load(&store, &refs, mvs_sim_trace::TRACE_STAGE).expect("the gamedata kind")))
    }

    fn begin(kind: ReplayKind, setup: &MatchSetup, seed: i32, me: usize) -> Begin {
        Begin {
            kind,
            setup: setup.clone(),
            seed,
            stage: mvs_sim_trace::TRACE_STAGE.to_owned(),
            map: None,
            weather: Weather::DEFAULT,
            me,
            names: vec!["a".into(), "b".into(), String::new()],
            content: "test".to_owned(),
            data: std::env::temp_dir(),
        }
    }

    /// A human's scripted inputs and a bot's thinking, recorded tick by tick for three minutes with a tick event,
    /// play back from the file's bytes to the same World at every hash, and so does the file without the bot's input
    /// (an earlier version's, its bot thinking again); a changed input plays on, not the World recorded.
    #[test]
    fn a_local_match_plays_back_the_same() {
        let mut setup = crate::run::default_setup();
        setup.rules = Some(mvs_sim::setup::Rules { knockouts_to_win: 3.0, duration: 180.0, stocks: false });
        setup.players[1].bot = true;
        setup.players[1].difficulty = Some(3.0);
        let Some(data) = data_for(&setup) else { return };
        let seed = 77;
        let mut world = World::new(data.clone(), seed, &setup).expect("binds");
        let mut bots = crate::run::match_bots(&mut world);
        let is_bot: Vec<bool> = bots.iter().map(Option::is_some).collect();
        assert_eq!(is_bot, [false, true]);
        let mut rec = Recorder::new(begin(ReplayKind::Versus, &setup, seed, 0), &world).expect("recorded");
        const TICKS: u32 = 180 * 60;
        let mut inputs = vec![NO_INPUT; 2];
        for k in 0..TICKS {
            world.events.clear();
            if k == TICKS - 30 && !world.flow.match_over {
                mvs_sim::world::flow::handle_win_loss(&mut world, 0);
                rec.event(TickEvent::WinLoss { team: 0 });
            }
            inputs.fill(NO_INPUT);
            inputs[0] = device(0, k);
            think(&mut world, &mut bots, &mut inputs, false);
            world.step(&inputs);
            rec.push(&inputs, &world);
        }
        let file = rec.finish(&world, None).expect("a replay");
        assert_eq!(file.header.ticks, TICKS);
        assert_eq!(file.header.humans, [0, 1], "the bot's input recorded too");
        assert_eq!(file.hashes.len(), (TICKS / super::super::file::HASH_EVERY) as usize, "the end is the last 600th");
        let bytes = file.to_bytes();
        eprintln!("a three-minute match of one human: {} bytes, {} runs", bytes.len(), file.streams[0].runs.len());
        let read = ReplayFile::from_bytes(&bytes).expect("reads");
        let mut again = World::new(data.clone(), seed, &super::super::file::setup_of(&read.header).unwrap()).unwrap();
        let mut bots = crate::run::match_bots(&mut again);
        assert_eq!(play_through(read.clone(), &mut again, &mut bots), Ok(file.hashes.len()));
        assert_eq!(super::super::record::hash(&again), super::super::record::hash(&world));
        // (an earlier version's file: the human's input alone)
        let mut old = read.clone();
        old.header.humans = vec![0];
        old.streams.truncate(1);
        let old = ReplayFile::from_bytes(&old.to_bytes()).expect("reads");
        let mut again = World::new(data.clone(), seed, &setup).unwrap();
        let mut bots = crate::run::match_bots(&mut again);
        assert_eq!(play_through(old, &mut again, &mut bots), Ok(file.hashes.len()), "the bot thinks again");
        // (the human's input from about tick 400 on made a jump: the hash at 600 is not the one recorded)
        let mut bad = read;
        let s = &mut bad.streams[0];
        let mut at = 0;
        let i = s.runs.iter().position(|r| {
            at += r.ticks;
            at > 400
        });
        for r in &mut s.runs[i.unwrap()..] {
            let mut v = mvs_net::codec::decode(&r.input);
            v.jump = true;
            v.x = mvs_sim::math::real(1.0);
            r.input = mvs_net::codec::encode(&v);
        }
        let mut again = World::new(data, seed, &setup).unwrap();
        let mut bots = crate::run::match_bots(&mut again);
        let e = play_through(bad, &mut again, &mut bots).expect_err("not the same");
        assert!(e.contains("tick 600"), "{e}");
        assert!(again.flow.match_over, "played on to its end");
    }

    /// Two players and a bot over a lossy, late network, and a watcher: each game's recording of the confirmed line
    /// (its ruled inputs, its state hashes) plays back from its file to every hash.
    #[test]
    fn an_online_match_plays_back_from_each_games_file() {
        let setup = MatchSetup {
            players: vec![
                MatchPlayer::default(),
                MatchPlayer::default(),
                MatchPlayer { bot: true, difficulty: Some(2.0), ..MatchPlayer::default() },
            ],
            team_style: mvs_sim::setup::TeamStyle::FreeForAll,
            allow_hazards: true,
            ..MatchSetup::default()
        };
        let Some(data) = data_for(&setup) else { return };
        let seed = 9;
        let world = || World::new(data.clone(), seed, &setup).expect("binds");
        let kinds = |me: usize| -> Vec<SlotKind> {
            (0..3)
                .map(|i| {
                    if i == 2 {
                        SlotKind::Bot
                    } else if i == me {
                        SlotKind::Local
                    } else {
                        SlotKind::Remote
                    }
                })
                .collect()
        };
        let way = Way { latency: 3.0 * TICK_MS, jitter: TICK_MS, loss: 0.03, cut: false };
        let mut net = SimNet::new(3, &[0, 1], Ways { up: way, down: way }, 0.0, 11);
        assert!(net.add_watcher(0, Ways { up: way, down: way }, 0.0));
        struct Game {
            w: World,
            s: Session,
            bots: Vec<Option<BtBot>>,
            line: super::super::record::LineHooks,
            rec: Recorder,
        }
        let mut games: Vec<Game> = (0..3)
            .map(|me| {
                let mut w = world();
                let bots = crate::run::match_bots(&mut w);
                let mut cfg = SessionConfig::new(kinds(me));
                if me == 2 {
                    cfg.watcher = 0;
                }
                let mut s = Session::new(&w, cfg, 0.0).expect("a session");
                let line = record_line(&mut s, 3);
                let kind = if me == 2 { ReplayKind::Watch } else { ReplayKind::Online };
                let rec = Recorder::new(begin(kind, &setup, seed, if me == 2 { 3 } else { me }), &w).expect("recorded");
                Game { w, s, bots, line, rec }
            })
            .collect();
        assert!(games[2].s.watching());
        const TICKS: u32 = 1900;
        for frame in 0..TICKS {
            let now = f64::from(frame) * TICK_MS;
            net.deliver_pumped(now);
            net.pump(now);
            for (slot, g) in games.iter_mut().enumerate() {
                let mut link = if slot == 2 { net.watch_link(0) } else { net.link(slot) };
                while let Some(b) = link.recv(now) {
                    g.s.receive(&b, now);
                }
                let _ = g.s.advance(&mut g.w, &mut g.bots, device(slot, frame), now);
                let out: Vec<Vec<u8>> = g.s.packets().collect();
                for p in out {
                    link.send(&p, now);
                }
            }
        }
        for (slot, g) in games.into_iter().enumerate() {
            let line = g.line.line();
            let file = g.rec.finish(&g.w, Some(line)).expect("a replay");
            assert!(file.header.ticks > 1700, "{slot}: {} ticks confirmed", file.header.ticks);
            assert_eq!(file.header.humans, [0, 1, 2], "every slot of an online match");
            let read = ReplayFile::from_bytes(&file.to_bytes()).expect("reads");
            let mut again = world();
            let mut bots = crate::run::match_bots(&mut again);
            let checked = play_through(read, &mut again, &mut bots).unwrap_or_else(|e| panic!("{slot}: {e}"));
            assert_eq!(checked, file.hashes.len(), "{slot}");
            assert!(checked >= 3, "{slot}: {checked} hashes");
        }
    }

    /// A match of `setup` recorded for `ticks` ticks: the human slots' scripted inputs, the bots thinking.
    fn recorded(data: &Arc<GameData>, setup: &MatchSetup, seed: i32, ticks: u32) -> ReplayFile {
        let mut world = World::new(data.clone(), seed, setup).expect("binds");
        let mut bots = crate::run::match_bots(&mut world);
        let is_bot: Vec<bool> = bots.iter().map(Option::is_some).collect();
        let mut rec = Recorder::new(begin(ReplayKind::Versus, setup, seed, 0), &world).expect("recorded");
        let mut inputs = vec![NO_INPUT; setup.players.len()];
        for k in 0..ticks {
            world.events.clear();
            inputs.fill(NO_INPUT);
            for (slot, bot) in is_bot.iter().enumerate() {
                if !bot {
                    inputs[slot] = device(slot, k);
                }
            }
            think(&mut world, &mut bots, &mut inputs, false);
            world.step(&inputs);
            rec.push(&inputs, &world);
        }
        rec.finish(&world, None).expect("a replay")
    }

    /// A playback of `file` on a new World of its set-up, and the bots it thinks with.
    fn playback(data: &Arc<GameData>, file: &ReplayFile) -> (Playback, World, Vec<Option<BtBot>>) {
        let setup = super::super::file::setup_of(&file.header).unwrap();
        let mut world = World::new(data.clone(), file.header.seed, &setup).unwrap();
        let bots = crate::run::match_bots(&mut world);
        (Playback::new(file.clone()), world, bots)
    }

    /// A seek's steps to their end.
    fn seek(p: &mut Playback, w: &mut World, bots: &mut [Option<BtBot>], to: u32) {
        assert_eq!(p.seek_to(w, bots, to), to);
        let mut inputs = Vec::new();
        while p.seek_steps(w, bots, &mut inputs, 50).is_some() {}
        assert_eq!(p.drifted, None, "the same World");
        assert_eq!(p.ticks(), to);
        assert!(w.events.is_empty(), "the headless ticks' events are dropped");
    }

    #[test]
    fn seek_across_a_ko_hold_keeps_the_match_clock() {
        let mut setup = crate::run::default_setup();
        setup.ko_zoom = mvs_sim::setup::KoZoomRule::FinalKo;
        setup.rules.as_mut().unwrap().knockouts_to_win = 1.0;
        setup.players[0].character = Some("batman".to_owned());
        setup.players[0].starting_damage = Some(320.0);
        setup.players[1].starting_damage = Some(320.0);
        setup.players[1].bot = true;
        setup.players[1].difficulty = Some(8.0);
        let Some(data) = data_for(&setup) else { return };
        let mut world = World::new(data.clone(), 1, &setup).unwrap();
        let mut bots = crate::run::match_bots(&mut world);
        let mut rec = Recorder::new(begin(ReplayKind::Versus, &setup, 1, 0), &world).unwrap();
        let mut held = None;
        for k in 1..=800 {
            world.events.clear();
            let mut input = [NO_INPUT; 2];
            think(&mut world, &mut bots, &mut input, false);
            world.step(&input);
            rec.push(&input, &world);
            if world.holding() && held.is_none() {
                held = Some((k, mvs_sim::state::hash_of(&world)));
            }
            if world.flow.match_over {
                break;
            }
        }
        let (step, hash) = held.expect("a winning hit");
        let file = rec.finish(&world, None).unwrap();
        let (mut p, mut w, mut bots) = playback(&data, &file);
        seek(&mut p, &mut w, &mut bots, step + 3);
        assert!(w.holding());
        let tick = w.flow.tick;
        seek(&mut p, &mut w, &mut bots, step);
        assert_eq!(mvs_sim::state::hash_of(&w), hash);
        assert_eq!(w.flow.tick, tick);
        seek(&mut p, &mut w, &mut bots, step + 71);
        assert!(w.ko_zoom().is_none());
        assert!(w.flow.tick > tick);
    }

    /// A seek back (to a kept World and on from it) and forward (from where it is, or from a kept World nearer its
    /// spot) lands on the World of straight play at that tick, its bots thinking on as they did: the state hashes
    /// agree there and at every recorded hash after it.
    #[test]
    fn a_seek_lands_on_the_world_of_straight_play() {
        let mut setup = crate::run::default_setup();
        setup.rules = Some(mvs_sim::setup::Rules { knockouts_to_win: 3.0, duration: 180.0, stocks: false });
        setup.players[1].bot = true;
        setup.players[1].difficulty = Some(3.0);
        let Some(data) = data_for(&setup) else { return };
        const TICKS: u32 = 3000;
        let file = recorded(&data, &setup, 41, TICKS);
        // (straight play's hashes at the spots the seeks land on)
        let spots = [1000, 1500, 2500, 700, 2950];
        let (mut p, mut w, mut bots) = playback(&data, &file);
        let mut inputs = Vec::new();
        let mut straight = Vec::new();
        for k in 0..TICKS {
            if spots.contains(&k) {
                straight.push((k, mvs_sim::state::hash_of(&w)));
            }
            assert_eq!(p.tick(&mut w, &mut bots, &mut inputs), Played::Stepped, "tick {k}");
        }
        let at = |k: u32| straight.iter().find(|s| s.0 == k).unwrap().1;
        let (mut p, mut w, mut bots) = playback(&data, &file);
        // (forward from the start, with nothing kept past it)
        seek(&mut p, &mut w, &mut bots, 1000);
        assert_eq!(mvs_sim::state::hash_of(&w), at(1000), "forward from the start");
        while p.ticks() < 2000 {
            p.tick(&mut w, &mut bots, &mut inputs);
        }
        // (back to the World kept at 1200, and on from it)
        seek(&mut p, &mut w, &mut bots, 1500);
        assert_eq!(mvs_sim::state::hash_of(&w), at(1500), "back");
        // (forward from the World kept at 1800, nearer than 1500)
        seek(&mut p, &mut w, &mut bots, 2500);
        assert_eq!(mvs_sim::state::hash_of(&w), at(2500), "forward from a kept World");
        seek(&mut p, &mut w, &mut bots, 700);
        assert_eq!(mvs_sim::state::hash_of(&w), at(700), "back to the second kept World");
        // (forward from 2400's, kept on the way to 2500)
        seek(&mut p, &mut w, &mut bots, 2950);
        assert_eq!(mvs_sim::state::hash_of(&w), at(2950), "forward past where it had played");
        // (and on to its end, every hash the same)
        while p.tick(&mut w, &mut bots, &mut inputs) == Played::Stepped {}
        assert_eq!(p.checked(), file.hashes.len(), "every hash, the kept Worlds' count put back with them");
        assert_eq!(p.drifted, None);
    }

    /// A burst of skips (each a new seek begun while the last is under way, as a held key's repeat makes them) lands
    /// on the World one seek to its last spot lands on.
    #[test]
    fn a_burst_of_seeks_lands_where_one_seek_does() {
        let mut setup = crate::run::default_setup();
        setup.rules = Some(mvs_sim::setup::Rules { knockouts_to_win: 3.0, duration: 180.0, stocks: false });
        setup.players[1].bot = true;
        setup.players[1].difficulty = Some(3.0);
        let Some(data) = data_for(&setup) else { return };
        let file = recorded(&data, &setup, 43, 2400);
        let (mut p, mut w, mut bots) = playback(&data, &file);
        seek(&mut p, &mut w, &mut bots, 2100);
        let once = mvs_sim::state::hash_of(&w);
        let (mut p, mut w, mut bots) = playback(&data, &file);
        let mut inputs = Vec::new();
        // (on 5 s at a time, a few steps between, then back and on again)
        let mut to = 0;
        for d in [300, 300, 300, 300, 300, 300, 300, -300, 300] {
            to = u32::try_from(i64::from(to) + d).unwrap();
            p.seek_to(&mut w, &mut bots, to);
            p.seek_steps(&mut w, &mut bots, &mut inputs, 40);
        }
        assert_eq!(to, 2100);
        while p.seek_steps(&mut w, &mut bots, &mut inputs, 50).is_some() {}
        assert_eq!((p.ticks(), p.drifted), (2100, None));
        assert_eq!(mvs_sim::state::hash_of(&w), once);
    }

    /// A playback started at a tick from the World and bots straight play had there plays on to the same hashes,
    /// its events and inputs taken up where they were (a tick event before the start, one at it, one after).
    #[test]
    fn a_playback_at_a_kept_tick_plays_the_same() {
        let mut setup = crate::run::default_setup();
        setup.rules = Some(mvs_sim::setup::Rules { knockouts_to_win: 3.0, duration: 180.0, stocks: false });
        setup.players[1].bot = true;
        setup.players[1].difficulty = Some(3.0);
        let Some(data) = data_for(&setup) else { return };
        let mut file = recorded(&data, &setup, 23, 2400);
        // (tick events the playback applies: none changes the World once the first has ended the match)
        file.events = vec![(1500, TickEvent::WinLoss { team: 1 }), (1700, TickEvent::WinLoss { team: 0 })];
        let (mut p, mut w, mut bots) = playback(&data, &file);
        let mut inputs = Vec::new();
        let mut at = None;
        let mut straight = Vec::new();
        while p.tick(&mut w, &mut bots, &mut inputs) == Played::Stepped {
            if p.ticks() == 1500 {
                at = Some((w.clone(), bots.clone()));
            }
            straight.push(mvs_sim::state::hash_of(&w));
        }
        assert!(p.drifted.is_some(), "the events changed the match: not the World recorded");
        let (mut w, mut bots) = at.unwrap();
        let mut p = Playback::at(file.clone(), 1500, &w, &bots);
        assert_eq!(p.ticks(), 1500);
        while p.tick(&mut w, &mut bots, &mut inputs) == Played::Stepped {
            assert_eq!(mvs_sim::state::hash_of(&w), straight[p.ticks() as usize - 1], "tick {}", p.ticks());
        }
        assert!(w.flow.match_over, "the event at its start applied");
        assert_eq!(w.flow.winning_team, 1);
    }

    /// (run by hand: `--ignored`) What a seek back costs at most: CHECK_EVERY - 1 headless ticks from a kept World, a
    /// 1v1 with a bot and eight players (a human and seven bots, Free For All), each two minutes in.
    #[test]
    #[ignore = "a measure, not a check"]
    fn seek_cost() {
        let one = {
            let mut s = crate::run::default_setup();
            s.players[1].bot = true;
            s.players[1].difficulty = Some(3.0);
            s
        };
        let eight = MatchSetup {
            players: (0..8)
                .map(|i| MatchPlayer { bot: i > 0, difficulty: (i > 0).then_some(3.0), ..MatchPlayer::default() })
                .collect(),
            team_style: mvs_sim::setup::TeamStyle::FreeForAll,
            ..MatchSetup::default()
        };
        for mut setup in [one, eight] {
            // (no end inside the measure)
            setup.rules = Some(mvs_sim::setup::Rules { knockouts_to_win: 99.0, duration: 600.0, stocks: false });
            let Some(data) = data_for(&setup) else { return };
            let file = recorded(&data, &setup, 5, 2 * 60 * 60 + CHECK_EVERY);
            let (mut p, mut w, mut bots) = playback(&data, &file);
            let mut inputs = Vec::new();
            while p.ticks() < file.header.ticks {
                p.tick(&mut w, &mut bots, &mut inputs);
            }
            let to = file.header.ticks - 1;
            let t = std::time::Instant::now();
            seek(&mut p, &mut w, &mut bots, to);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            eprintln!(
                "{} players: a seek back of {} ticks headless in {ms:.0} ms",
                setup.players.len(),
                CHECK_EVERY - 1
            );
        }
    }

    /// A file of another version or other match code starts; one cut short, or on a map the game no longer ships, does
    /// not.
    #[test]
    fn a_replay_of_another_build_starts() {
        let setup = crate::run::default_setup();
        let wire = super::super::file::wire_of(&setup).unwrap();
        let mut file = ReplayFile {
            header: super::super::file::Header {
                format: 2,
                protocol: mvs_protocol::version::PROTOCOL,
                version: "0.0.0".into(),
                content: "test".into(),
                setup: wire,
                spare_opponents: false,
                seed: 1,
                stage: mvs_sim_trace::TRACE_STAGE.into(),
                map: None,
                stage_package: None,
                dependencies: Default::default(),
                weather: Weather::DEFAULT,
                kind: ReplayKind::Versus,
                me: 0,
                inputs: 2,
                humans: vec![],
                names: vec![],
                date: String::new(),
                ticks: 0,
                ended: false,
                winners: vec![],
            },
            streams: vec![],
            events: vec![],
            hashes: vec![],
        };
        let dir = std::env::temp_dir().join(format!("mvs-replay-start-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("old.mvsreplay");
        std::fs::write(&path, file.to_bytes()).unwrap();
        assert!(start_of(&path, "test").is_ok(), "another version");
        assert!(start_of(&path, "other").is_ok(), "other match code");
        std::fs::write(&path, &file.to_bytes()[..10]).unwrap();
        assert!(start_of(&path, "test").unwrap_err().contains(&ReplayError::Cut.to_string()));
        file.header.map = Some("map_custom_rising".into());
        std::fs::write(&path, file.to_bytes()).unwrap();
        assert!(start_of(&path, "test").unwrap_err().contains("map_custom_rising"));
        let row = super::super::list::row_of(&path, &file.header);
        assert!(row.map_gone && !row.playable);
        file.header.map = Some("map_custom_moonbridge".into());
        file.header.stage = "m011".into();
        let row = super::super::list::row_of(&path, &file.header);
        assert!(!row.map_gone && row.playable);
        std::fs::write(&path, file.to_bytes()).unwrap();
        let historical = start_of(&path, "other").unwrap();
        assert_eq!(historical.map, file.header.map);
        assert_eq!(historical.stage, "m011");
        // A map alone cannot identify the copy of a downloaded stage.
        file.header.map = Some("map_stage_landing".into());
        std::fs::write(&path, file.to_bytes()).unwrap();
        assert!(start_of(&path, "test").is_err());
        assert!(!super::super::list::row_of(&path, &file.header).playable);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
