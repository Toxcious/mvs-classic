//! (the port's own, dev) A match played with no window from a script, saved as a replay to film
//! (`mvs --play-replay <file> --film <film.json>`): bots, or fighters driven by a list of keys, so a clip shows the
//! move it was planned for.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use mvs_app::replay::file::{Header, ReplayKind, setup_of};
use mvs_app::replay::play::think;
use mvs_app::replay::record::{Begin, Recorder};
use mvs_sim::events::Event;
use mvs_sim::input::{Btn, InputState, NO_INPUT, Order};
use mvs_sim::world::World;
use serde::Deserialize;

const HELP: &str = "\
film-match <script.json> <out.mvsreplay>

Plays the script's match with no window and writes it as a replay the game plays (mvs --play-replay), with
<out>.moments.txt beside it: where each fighter stands at GO! (world cm, as a film places its camera and cards) and
a line per ring-out and per hit that is not a light one, by the match's tick.

The script (JSON):
  stage       the stage's key (trophyroom_largeplatform, batcave, m011, ...)
  seed        the match's seed (0 without it)
  ticks       how long it plays from GO!; without it, to the match's end and five seconds on (ten minutes at most)
  team_style  0 one against one or teams by turn, 1 two teams (slots 0, 2, .. against 1, 3, ..), 2 free for all
  players     one entry a fighter:
    character   its key (batman, shaggy, ...)
    name        the name shown over it ('' without it)
    bot         a bot's level, 0 to 4 (4 the Expert); without it the fighter does what `keys` says
    keys        [[tick, \"<keys>\"], ..]: from that tick on these keys are held, until the next entry. The keys:
                left right up down attack special jump dodge item taunt1..taunt4 (\"\" lets go of all).
                A key that was not held the tick before is a press. The ticks count from GO! (the intros and
                the countdown take no keys); the program prints the match tick GO! falls on, which a film's
                `start` counts from.

  --store <dir>   the store to read the game from (the dev store without it)
";

/// The ticks stepped after the match is over (its last ring-out's flight and slow part).
const AFTER: u32 = 300;
/// A match that never ends stops here (ten minutes).
const MOST: u32 = 60 * 60 * 10;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    stage: String,
    #[serde(default)]
    seed: i32,
    ticks: Option<u32>,
    #[serde(default)]
    team_style: u8,
    players: Vec<Player>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Player {
    character: String,
    #[serde(default)]
    name: String,
    bot: Option<u8>,
    #[serde(default)]
    keys: Vec<(u32, String)>,
}

/// The keys held, as bits.
#[derive(Clone, Copy, Default, PartialEq)]
struct Held(u32);

const KEYS: [&str; 13] = [
    "left", "right", "up", "down", "attack", "special", "jump", "dodge", "item", "taunt1", "taunt2", "taunt3", "taunt4",
];

impl Held {
    fn parse(text: &str) -> Result<Held, String> {
        let mut bits = 0;
        for word in text.split_whitespace() {
            let k = KEYS.iter().position(|k| *k == word).ok_or_else(|| format!("{word}: not a key"))?;
            bits |= 1 << k;
        }
        Ok(Held(bits))
    }

    fn on(self, key: &str) -> bool {
        KEYS.iter().position(|k| *k == key).is_some_and(|k| self.0 & (1 << k) != 0)
    }

    /// The tick's input: what is held, and as presses what was not held on the tick `before`.
    fn input(self, before: Held) -> InputState {
        let pressed = |key: &str| self.on(key) && !before.on(key);
        let axis = |plus: &str, minus: &str| f32::from(i8::from(self.on(plus)) - i8::from(self.on(minus)));
        let mut order = Order::default();
        for (key, btn) in [
            ("attack", Btn::Attack),
            ("special", Btn::Special),
            ("jump", Btn::Jump),
            ("dodge", Btn::Dodge),
            ("item", Btn::Item),
        ] {
            if pressed(key) {
                order.btns[order.len as usize] = Some(btn);
                order.len += 1;
            }
        }
        let taunts = ["taunt1", "taunt2", "taunt3", "taunt4"];
        InputState {
            x: axis("right", "left"),
            y: axis("up", "down"),
            attack: self.on("attack"),
            special: self.on("special"),
            jump: self.on("jump"),
            dodge: self.on("dodge"),
            item: self.on("item"),
            taunt: (0..4u8).find(|&n| pressed(taunts[usize::from(n)])),
            taunt_held: taunts.iter().any(|t| self.on(t)),
            order: Some(order),
            rsx: Some(0.0),
            rsy: Some(0.0),
            ..NO_INPUT
        }
    }
}

fn header(s: &Script) -> Result<Header, String> {
    let players: Vec<serde_json::Value> = s
        .players
        .iter()
        .map(|p| match p.bot {
            Some(level) => serde_json::json!({ "bot": true, "difficulty": level, "character": p.character }),
            None => serde_json::json!({ "bot": false, "character": p.character }),
        })
        .collect();
    let names: Vec<&str> = s.players.iter().map(|p| p.name.as_str()).collect();
    let humans: Vec<usize> = (0..s.players.len()).filter(|&i| s.players[i].bot.is_none()).collect();
    let h = serde_json::json!({
        "format": 2, "protocol": 0, "version": "", "content": "",
        "setup": {
            "teamStyle": s.team_style,
            "players": players,
            "rules": { "knockoutsToWin": 2, "duration": 420 },
            "flow": true,
            "allowHazards": true,
            "localPlay": false,
        },
        "seed": s.seed, "stage": s.stage, "weather": { "time": "default", "sky": "default" }, "kind": "versus",
        "me": 0, "inputs": s.players.len(), "humans": humans, "names": names,
        "date": "", "ticks": 0, "ended": false, "winners": [],
    });
    serde_json::from_value(h).map_err(|e| format!("the match: {e}"))
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut store = None;
    let mut rest = Vec::new();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(());
            }
            "--store" => store = Some(PathBuf::from(args.next().ok_or("--store: no value")?)),
            _ => rest.push(a),
        }
    }
    let [script, out] = &rest[..] else {
        return Err("usage: film-match <script.json> <out.mvsreplay> (--help)".to_owned());
    };
    let out = PathBuf::from(out);
    let text = std::fs::read_to_string(script).map_err(|e| format!("{script}: {e}"))?;
    let s: Script = serde_json::from_str(&text).map_err(|e| format!("{script}: {e}"))?;
    let mut keys = Vec::with_capacity(s.players.len());
    for p in &s.players {
        let mut list = p.keys.iter().map(|(t, k)| Ok((*t, Held::parse(k)?))).collect::<Result<Vec<_>, String>>()?;
        list.sort_by_key(|k| k.0);
        keys.push(list);
    }
    let h = header(&s)?;
    let setup = setup_of(&h)?;
    let store = mvs_store::Store::open(store.unwrap_or_else(mvs_store::dev_store_dir)).map_err(|e| e.to_string())?;
    let chars = mvs_sim_trace::keys_of(&setup);
    let refs: Vec<&str> = chars.iter().map(String::as_str).collect();
    let data = mvs_data::GameData::load(&store, &refs, &h.stage).map_err(|e| format!("the data: {e}"))?;
    let mut world = World::new(Arc::new(data), s.seed, &setup).map_err(|e| format!("the match: {e:?}"))?;
    let mut bots = mvs_app::run::match_bots(&mut world);
    let begin = Begin {
        kind: ReplayKind::Versus,
        setup: setup.clone(),
        seed: s.seed,
        stage: h.stage.clone(),
        map: h.map.clone(),
        weather: h.weather,
        me: h.me,
        names: h.names.clone(),
        content: mvs_app::online::glue::replay_id(store.manifest()),
        data: out.parent().map(PathBuf::from).unwrap_or_default(),
    };
    let mut rec = Recorder::new(begin, &world).ok_or("not a set-up a replay holds")?;
    let mut moments = String::new();
    for (slot, &f) in world.players.iter().enumerate() {
        let _ = writeln!(moments, "# slot {slot} fighter={:?} {}", world.fighter(f).id, s.players[slot].character);
    }
    let mut inputs = vec![NO_INPUT; world.players.len()];
    let mut held = vec![Held::default(); world.players.len()];
    let mut over_at = None;
    // (the recorded step and the match tick the countdown ended on)
    let mut go: Option<(u32, i32)> = None;
    while rec.ticks() < MOST && go.is_none_or(|g| s.ticks.is_none_or(|t| rec.ticks() < g.0 + t)) {
        world.events.clear();
        inputs.fill(NO_INPUT);
        think(&mut world, &mut bots, &mut inputs, false);
        if go.is_none() && world.flow.match_started {
            go = Some((rec.ticks(), world.flow.tick));
            // (where each fighter stands as the match starts, as a film's camera and cards are placed: world cm)
            for (slot, &f) in world.players.iter().enumerate() {
                let b = &world.fighter(f).body;
                let _ = writeln!(moments, "# slot {slot} starts at y={:?} z={:?}", -b.x, b.y);
            }
        }
        let step = go.map_or(0, |g| rec.ticks() - g.0);
        for (slot, list) in keys.iter().enumerate() {
            if s.players[slot].bot.is_some() || go.is_none() {
                continue;
            }
            let now = list.iter().rev().find(|k| k.0 <= step).map_or(Held::default(), |k| k.1);
            inputs[slot] = now.input(held[slot]);
            held[slot] = now;
        }
        world.step(&inputs);
        rec.push(&inputs, &world);
        let tick = world.flow.tick;
        for e in &world.events {
            match e {
                Event::Ko { fighter } => {
                    let _ = writeln!(moments, "{tick} ko fighter={fighter:?}");
                }
                Event::Hit { attacker, victim, damage, speed, x, y, light, .. } if !*light => {
                    let _ = writeln!(
                        moments,
                        "{tick} hit attacker={attacker:?} victim={victim:?} damage={damage:?} speed={speed:?} x={x:?} \
                         y={y:?}"
                    );
                }
                _ => {}
            }
        }
        if world.flow.match_over && over_at.is_none() {
            over_at = Some(rec.ticks());
            let _ = writeln!(moments, "{tick} over winning_team={}", world.flow.winning_team);
        }
        if s.ticks.is_none() && over_at.is_some_and(|t| rec.ticks() >= t + AFTER) {
            break;
        }
    }
    let steps = rec.ticks();
    let last = world.flow.tick;
    let file = rec.finish(&world, None).ok_or("no replay")?;
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, file.to_bytes()).map_err(|e| format!("{}: {e}", out.display()))?;
    let go_tick = go.map_or(-1, |g| g.1);
    let _ = writeln!(moments, "# steps {steps} last tick {last} go tick {go_tick} over_at {over_at:?}");
    std::fs::write(out.with_extension("moments.txt"), &moments).map_err(|e| e.to_string())?;
    println!(
        "{}: {steps} ticks ({:.0} s), \"GO!\" at tick {go_tick}, last tick {last}, over at {over_at:?}",
        out.display(),
        f64::from(steps) / 60.0
    );
    Ok(())
}
