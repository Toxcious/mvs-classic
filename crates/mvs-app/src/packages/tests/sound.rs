//! Compare the match's calls before they reach the mixer. Never open a device or decode samples.

use crate::audio::{BeginOpts, Index, Lists, MatchAudio, podium_montages, posted, scopes};
use crate::prepare::Prepared;
use mvs_audio::tape::post::{Call, Line};
use mvs_render::fx::Fx;
use mvs_sim::World;
use mvs_store::Store;
use mvs_view::camera::Pov;

pub(super) struct Posts {
    pub(super) audio: MatchAudio,
    lines: Vec<Line>,
    scopes: [Lists; 3],
    counts: Counts,
    differences: std::collections::BTreeSet<String>,
}

#[derive(Debug, Default)]
struct Counts {
    posts: usize,
    player_zero: usize,
    positional: usize,
    keyed: usize,
    key_stops: usize,
    voices: usize,
}

// The audio key contains the simulation's qualified buff id. Translate
// exactly the reference role and preserve its instance number on both ends.
fn reference_key(key: &mut String) {
    if let Some(n) = key
        .strip_prefix("@status.")
        .and_then(|s| s.strip_prefix(super::A))
        .and_then(|s| s.strip_prefix('.'))
        .and_then(|s| s.strip_suffix("on_hit"))
        && n.parse::<u32>().is_ok_and(|i| i.to_string() == n)
    {
        *key = format!("Buff_ScoobySnack_C{n}");
    }
}

impl Posts {
    pub(super) fn new(store: &Store, prepared: &Prepared) -> Self {
        let w = &prepared.world;
        let known = Index::new(mvs_data::sound::load_init(store).unwrap().events.into_keys());
        // Check the fighter alone too. A native opponent can bring the same events into the match.
        let ch = w.char_data(w.players[0]);
        let fighter = if mvs_data::is_package_key(&ch.key) {
            crate::audio::package::scope(ch, &known)
        } else {
            scopes::char_events(
                &ch.key,
                &w.data.default_character,
                &ch.fighter,
                ch.skin_audio.as_ref(),
                &known,
                posted::POSTED,
                mvs_render::fx::chars::render_sounds(&ch.key),
            )
        };
        let opts = BeginOpts {
            me: prepared.key.me,
            // The live game picks a skin from the clock. Give both runs the same one.
            music_skin: Some("mus_base".into()),
            scenery_events: mvs_render::scenery::sound_events(store, &prepared.key.stage).unwrap(),
            podium: w.setup.flow.then(|| podium_montages(store)),
            ..BeginOpts::default()
        };
        let mut lines = Vec::new();
        let audio = MatchAudio::with_opts(w, known, &mut lines, opts);
        // A mirror brings one fighter list to the match, a mixed pair brings two. Compare the
        // loading policy for every posted name, independent of duplicates and unplayed assets.
        let mut scopes = [fighter, Lists::default(), Lists::default()];
        for line in &mut lines {
            if let Call::Scope { name, keep, lazy } = &mut line.call {
                let i = match name.as_str() {
                    "match" => 1,
                    "podium" => 2,
                    _ => continue,
                };
                scopes[i] = Lists { keep: std::mem::take(keep), lazy: std::mem::take(lazy) };
            }
        }
        Self { audio, lines, scopes, counts: Counts::default(), differences: Default::default() }
    }

    pub(super) fn tick(&mut self, w: &World, intros: &[(i32, String)], fx: &mut Fx) {
        self.audio.tick_with(w, &w.events, intros, fx, &mut self.lines);
        fx.ko_picks.clear();
    }

    pub(super) fn frame(&mut self, w: &World, pov: &Pov, fx: &mut Fx) {
        self.audio.frame(w.flow.tick, pov, fx, &mut self.lines);
    }

    pub(super) fn end(&mut self, w: &World) {
        self.audio.end(w.flow.tick, false, &mut self.lines);
    }

    pub(super) fn compare(&mut self, candidate: &mut Self, tick: usize) {
        for line in &mut candidate.lines {
            match &mut line.call {
                Call::Post { key, stop_key, .. } => {
                    for k in key.iter_mut().chain(stop_key) {
                        reference_key(k);
                    }
                }
                Call::StopKey { key, .. } => reference_key(key),
                _ => {}
            }
        }
        for (i, line) in self.lines.iter().enumerate() {
            assert_eq!(Some(line), candidate.lines.get(i), "sound call {i} on tick {tick}");
            let (ev, owner) = match &line.call {
                Call::Post { ev, owner, at, key, stop_key } => {
                    // Leave the stage ambience out of the positional and key coverage counts.
                    if owner.is_some_and(|id| id >= 0) {
                        self.counts.positional += usize::from(at.is_some());
                        self.counts.keyed += usize::from(key.is_some());
                    }
                    self.counts.key_stops += usize::from(stop_key.is_some());
                    (ev, *owner)
                }
                Call::PostSure { ev, owner } => (ev, Some(*owner)),
                Call::StopKey { .. } if line.tick > 0 => {
                    self.counts.key_stops += 1;
                    continue;
                }
                _ => continue,
            };
            self.counts.posts += 1;
            self.counts.player_zero += usize::from(owner == Some(0));
            let name = ev.to_ascii_lowercase();
            self.counts.voices += usize::from(name.starts_with("vo_"));
            let policy = |s: &Lists| (s.keep.contains(&name), s.lazy.contains(&name));
            for (i, label) in ["fighter", "match", "podium"].iter().enumerate() {
                let expected = policy(&self.scopes[i]);
                let got = policy(&candidate.scopes[i]);
                if expected != got {
                    let why = format!("{label} scope (keep, lazy) for {ev}: expected {expected:?}, got {got:?}");
                    if self.differences.insert(why.clone()) {
                        eprintln!("{why} on tick {tick}");
                    }
                }
            }
        }
        if let Some(extra) = candidate.lines.get(self.lines.len()) {
            panic!("extra sound call on tick {tick}: {extra:?}");
        }
        self.lines.clear();
        candidate.lines.clear();
    }

    pub(super) fn report(&self) {
        assert!(self.lines.is_empty(), "uncompared sound calls");
        assert!(self.differences.is_empty(), "sound scope differences: {:#?}", self.differences);
        assert!(self.counts.player_zero > 0, "no sound posted on the tested fighter");
        eprintln!("matched sound calls {:?}", self.counts);
    }
}
