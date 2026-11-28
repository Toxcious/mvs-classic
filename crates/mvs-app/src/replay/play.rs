//! (the port's own) A replay played: each tick its recorded inputs, its bots thinking again as they did, its tick
//! events before their step, and its state hashes compared as the World reaches them.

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

/// A replay playing.
#[derive(Debug)]
pub struct Playback {
    pub file: ReplayFile,
    /// The ticks stepped.
    next: u32,
    at: Vec<At>,
    event: usize,
    hash: usize,
    /// The hashes compared.
    pub checked: usize,
    /// Why it stopped: the World is not the one recorded.
    pub failed: Option<String>,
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
        Playback { file, next: 0, at, event: 0, hash: 0, checked: 0, failed: None }
    }

    /// What the playback found, as the match leaves (its World's end may come with its last tick, before the loop
    /// asks for another): the end's events and hash once every tick is stepped, else how far it went.
    pub fn verdict(&mut self, world: &mut World) -> String {
        if let Some(e) = self.failed.take() {
            return e;
        }
        let (ticks, of) = (self.next, self.file.header.ticks);
        if ticks < of {
            return format!("left at tick {ticks} of {of}, the same at its {} hashes so far", self.checked);
        }
        match self.tick(world, &mut [], &mut Vec::new()) {
            Ok(_) => format!("played the same to its end ({of} ticks, {} hashes)", self.checked),
            Err(e) => e,
        }
    }

    /// The ticks stepped.
    pub fn ticks(&self) -> u32 {
        self.next
    }

    /// The recording's own bots thought as it did: an online match's on the slot's fighter.
    pub fn online(&self) -> bool {
        self.file.header.kind.online()
    }

    /// The tick's events (those recorded before the step of tick `next`), applied.
    fn events(&mut self, world: &mut World) {
        while let Some(&(t, e)) = self.file.events.get(self.event)
            && t <= self.next
        {
            match e {
                TickEvent::WinLoss { team } => {
                    if !world.flow.match_over {
                        mvs_sim::world::flow::handle_win_loss(world, team);
                    }
                }
            }
            self.event += 1;
        }
    }

    /// The hash recorded at `next` ticks compared with the World's: Err when they differ.
    fn compare(&mut self, world: &World) -> Result<(), String> {
        while let Some(&(t, h)) = self.file.hashes.get(self.hash)
            && t <= self.next
        {
            self.hash += 1;
            if t < self.next {
                continue;
            }
            let ours = super::record::hash(world);
            if ours != h {
                return Err(format!(
                    "this replay no longer plays the same: the World at tick {t} is not the one recorded ({ours:08x}, \
                     recorded {h:08x})"
                ));
            }
            self.checked += 1;
        }
        Ok(())
    }

    /// One tick: the hash recorded before it compared, its events applied, its inputs (the recorded ones, the bots'
    /// thought) in `inputs`, the World stepped. At the end the last events and hash. Err: the World is not the one
    /// recorded.
    pub fn tick(
        &mut self,
        world: &mut World,
        bots: &mut [Option<BtBot>],
        inputs: &mut Vec<InputState>,
    ) -> Result<Played, String> {
        if self.next >= self.file.header.ticks {
            self.events(world);
            self.compare(world)?;
            return Ok(Played::End);
        }
        self.compare(world)?;
        world.events.clear();
        self.events(world);
        self.inputs(inputs);
        think(world, bots, inputs, self.online());
        world.step(inputs);
        self.next += 1;
        Ok(Played::Stepped)
    }

    /// The recorded inputs of tick `next` (NO_INPUT for a bot's slot, which thinks).
    fn inputs(&mut self, inputs: &mut Vec<InputState>) {
        inputs.clear();
        inputs.resize(self.file.header.inputs, NO_INPUT);
        for ((s, at), &slot) in self.file.streams.iter().zip(&mut self.at).zip(&self.file.header.humans) {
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
/// compared, or why it does not play the same.
pub fn play_through(file: ReplayFile, world: &mut World, bots: &mut [Option<BtBot>]) -> Result<usize, String> {
    let mut p = Playback::new(file);
    let mut inputs = Vec::new();
    while p.tick(world, bots, &mut inputs)? == Played::Stepped {}
    Ok(p.checked)
}

/// The match a replay file plays (`--play-replay`): its set-up, seed, stage and players, driven by the file. Err: the
/// file does not read, or was made on another version (`content` the open store's compatibility id).
pub fn start_of(path: &std::path::Path, content: &str) -> Result<crate::app::MatchStart, String> {
    let what = |e: String| format!("{}: {e}", path.display());
    let file = ReplayFile::read(path).map_err(|e| what(e.to_string()))?;
    if let Some(e) = file.other_build(content) {
        return Err(what(e));
    }
    let h = &file.header;
    let setup = super::file::setup_of(h).map_err(what)?;
    let mut start = crate::app::MatchStart::new(setup, crate::app::MatchKind::Playback { file: None }, h.seed);
    start.stage.clone_from(&h.stage);
    start.map.clone_from(&h.map);
    start.me = h.me;
    start.usernames.clone_from(&h.names);
    start.weather = h.weather;
    start.kind = crate::app::MatchKind::Playback { file: Some(Box::new(file)) };
    Ok(start)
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
            weather: Weather::Default,
            me,
            names: vec!["a".into(), "b".into(), String::new()],
            content: "test".to_owned(),
            data: std::env::temp_dir(),
        }
    }

    /// A human's scripted inputs and a bot's thinking, recorded tick by tick for three minutes with a tick event,
    /// play back from the file's bytes to the same World at every hash; a changed input does not.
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
        let mut rec = Recorder::new(begin(ReplayKind::Versus, &setup, seed, 0), &world, &is_bot).expect("recorded");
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
        assert_eq!(file.header.humans, [0]);
        assert_eq!(file.hashes.len(), (TICKS / super::super::file::HASH_EVERY) as usize, "the end is the last 600th");
        let bytes = file.to_bytes();
        eprintln!("a three-minute match of one human: {} bytes, {} runs", bytes.len(), file.streams[0].runs.len());
        let read = ReplayFile::from_bytes(&bytes).expect("reads");
        let mut again = World::new(data.clone(), seed, &super::super::file::setup_of(&read.header).unwrap()).unwrap();
        let mut bots = crate::run::match_bots(&mut again);
        assert_eq!(play_through(read.clone(), &mut again, &mut bots), Ok(file.hashes.len()));
        assert_eq!(super::super::record::hash(&again), super::super::record::hash(&world));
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
                let is_bot: Vec<bool> = bots.iter().map(Option::is_some).collect();
                let rec = Recorder::new(begin(kind, &setup, seed, if me == 2 { 3 } else { me }), &w, &is_bot)
                    .expect("recorded");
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

    /// A file of another version is refused before it plays.
    #[test]
    fn a_replay_of_another_build_does_not_start() {
        let setup = crate::run::default_setup();
        let (wire, ..) = super::super::file::wire_of(&setup).unwrap();
        let file = ReplayFile {
            header: super::super::file::Header {
                format: super::super::file::FORMAT,
                protocol: mvs_protocol::version::PROTOCOL,
                version: "0.0.0".into(),
                content: "test".into(),
                setup: wire,
                arcade: None,
                waves: None,
                spare_opponents: false,
                seed: 1,
                stage: mvs_sim_trace::TRACE_STAGE.into(),
                map: None,
                weather: Weather::Default,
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
        let e = start_of(&path, "test").expect_err("another version");
        assert!(e.contains("another version"), "{e}");
        let mut f = file;
        f.header.version = mvs_release::VERSION.into();
        std::fs::write(&path, f.to_bytes()).unwrap();
        assert!(start_of(&path, "test").is_ok());
        std::fs::write(&path, &f.to_bytes()[..10]).unwrap();
        assert!(start_of(&path, "test").unwrap_err().contains(&ReplayError::Cut.to_string()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
