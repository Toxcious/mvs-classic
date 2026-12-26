//! (the port's own) A stage's winter hazards' sound (`mvs_sim::world::winter`'s views): the pond's ice cracking,
//! breaking and freezing over; an icicle's tinkle as it shakes and its shatter; the blizzard's howl rising through
//! its tell and blowing; the sleigh's bells as it nears and passes; its present landing and popping open.
//!
//! Each sound is posted at its place in the listener's way from it, as far as plays it at its level (the fighters'
//! attenuation, `weather::Att::Near`): the build's events picked for them are played well under their own levels so
//! they sit under the fight and the snow weather's beds.

use mvs_audio::V3;
use mvs_audio::tape::post::Call;
use mvs_sim::World;
use mvs_sim::world::winter::{
    Blizzard, Icicle, IcicleState, PondIce, Sleigh, blizzard_at, icicles_at, pond_ice_at, present_at, sleigh_at,
};

use super::Calls;
use super::weather::Att;

/// The hazards' game objects.
const AK_ICE: i32 = 5014;
const AK_ICICLE: i32 = 5015;
const AK_BLIZZARD: i32 = 5016;
const AK_SLEIGH: i32 = 5017;
const AK_PRESENT: i32 = 5018;
// Unverified: the beta has no winter hazard and so no sound for them; each is a build event picked by its name
// alone and heard rendered (none is named bell, jingle, sleigh, icicle or blizzard): Superman's ice gauntlet hit as
// a crack, his ice breath's freeze break with the Batcave's Batmobile splash as the break, his ice breath's freeze
// as the freezing over; Steven's wipe-gem sparkle as an icicle's tinkle (and the present's sparkle), Reindog's
// seismic crystal hit as its shatter; the haunting-winds blast box event as the blizzard (its ally form through the
// tell, its enemy form blowing); the snowman sled blast box event as the sleigh's bells; Bugs' ACME box set down
// as the present landing and Tom and Jerry's cork pop as its opening.
const CRACK: &str = "sfx_cha_superman_icegauntlet_hit";
const BREAK: &str = "sfx_cha_superman_icebreath_freeze_break";
const SPLASH: &str = "sfx_map_batcave_batmobile_splash";
const REFREEZE: &str = "sfx_cha_superman_icebreath_freeze";
const TINKLE: &str = "sfx_cha_steven_emote_wipegem_sparkle";
const SHATTER: &str = "sfx_cha_reindog_seismic_crystal_hit";
const HOWL_TELL: &str = "sfx_blastbox_hauntingwinds_ally";
const HOWL: &str = "sfx_blastbox_hauntingwinds_enemy";
const BELLS: &str = "sfx_blastbox_snowmansled_ally";
const LAND: &str = "sfx_cha_bugs_foley_acmebox_place";
const POP: &str = "sfx_cha_tomandjerry_cork_pop";

/// Each sound's level under its event's own (dB), set by ear against the snow weather's beds.
// Unverified: levels of the port's own, not heard in a match yet.
const CRACK_DB: f64 = -4.0;
const BREAK_DB: f64 = -2.0;
const SPLASH_DB: f64 = -5.0;
const REFREEZE_DB: f64 = -8.0;
const TINKLE_DB: f64 = 0.0;
const SHATTER_DB: f64 = -6.0;
const HOWL_DB: f64 = -8.0;
const BELLS_DB: f64 = -10.0;
const LAND_DB: f64 = 0.0;
const POP_DB: f64 = -2.0;

/// The freezing over is heard as the refreeze passes this (0..1).
const REFREEZE_AT: f32 = 0.8;
/// The bells are played again this often while the sleigh flies (ticks: the event lasts 7.1 s).
const BELLS_EVERY: i32 = 360;
/// How far upwind of the listener the blizzard howls from (cm across).
const UPWIND: f64 = 1500.0;
const KEY_HOWL: &str = "winter howl";
const KEY_BELLS: &str = "winter bells";
const HOWL_FADE: f64 = 1.2;
const BELLS_FADE: f64 = 1.5;

/// The hazards' sounds.
pub(super) const SOUNDS: [&str; 11] =
    [CRACK, BREAK, SPLASH, REFREEZE, TINKLE, SHATTER, HOWL_TELL, HOWL, BELLS, LAND, POP];

/// The events a match on a stage with winter hazards loads, with the hazards on.
pub(super) fn scope(world: &World) -> Vec<String> {
    let Some(wi) = &world.data.stage.winter else { return Vec::new() };
    if !world.setup.allow_hazards {
        return Vec::new();
    }
    // (the sparkle is an icicle's tinkle and the present's)
    let on = |e: &str| match e {
        CRACK | BREAK | SPLASH | REFREEZE => wi.ice.is_some(),
        TINKLE => !wi.icicles.is_empty() || wi.sleigh.is_some(),
        SHATTER => !wi.icicles.is_empty(),
        HOWL_TELL | HOWL => wi.blizzard,
        _ => wi.sleigh.is_some(),
    };
    SOUNDS.iter().filter(|e| on(e)).map(|&e| e.to_owned()).collect()
}

/// An icicle as heard: hanging, shaking, falling, shattered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ic {
    Hang,
    Shake,
    Fall,
    Shattered,
}

impl Ic {
    fn of(s: IcicleState) -> Ic {
        match s {
            IcicleState::Hanging { .. } => Ic::Hang,
            IcicleState::Shaking { .. } => Ic::Shake,
            IcicleState::Falling { .. } => Ic::Fall,
            IcicleState::Shattered { .. } => Ic::Shattered,
        }
    }
}

/// The blizzard as heard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Gust {
    #[default]
    Calm,
    Tell,
    Push,
}

/// The hazards' views on a tick.
#[derive(Clone, Debug, Default)]
struct Views {
    ice: Option<PondIce>,
    icicles: Vec<Icicle>,
    blizzard: Option<Blizzard>,
    sleigh: Option<Sleigh>,
    present: Option<(f32, f32, f32)>,
}

/// The hazards as last heard, and the listener's place as last drawn.
#[derive(Debug, Default)]
pub(super) struct Winter {
    lis: Option<V3>,
    cracks: u8,
    broken: bool,
    frozen: bool,
    icicles: Vec<Ic>,
    gust: Gust,
    /// The way the blizzard blows (UE Y: +1 / -1).
    gust_dir: f64,
    /// The sleigh's place (UE) and the tick its bells were last played.
    sleigh: Option<V3>,
    bells: Option<i32>,
    /// The present's place (UE) and whether it fell in the last tick.
    present: Option<V3>,
    falling: bool,
}

impl Winter {
    /// The tick's hazards: each sound as its hazard's state changes.
    pub(super) fn tick(&mut self, world: &World, c: &mut Calls) {
        if world.data.stage.winter.is_none() {
            return;
        }
        let v = Views {
            ice: pond_ice_at(world, 0.0),
            icicles: icicles_at(world, 0.0),
            blizzard: blizzard_at(world, 0.0),
            sleigh: sleigh_at(world, 0.0),
            present: present_at(world, 0.0),
        };
        self.hear(world.flow.tick, &v, c);
    }

    /// The sounds of the views `v` on `tick`.
    fn hear(&mut self, tick: i32, v: &Views, c: &mut Calls) {
        // (sim x is UE -Y, sim y UE Z)
        let ue = |x: f32, y: f32| [0.0, -f64::from(x), f64::from(y)];
        // The pond.
        let ice = v.ice;
        let (cracks, broken) = ice.map_or((0, false), |p| (p.cracks, p.refreeze.is_some()));
        if let Some(p) = ice {
            if broken && !self.broken {
                let at = ue((p.left + p.right) / 2.0, p.top);
                self.post(c, BREAK, AK_ICE, at, BREAK_DB);
                self.post(c, SPLASH, AK_ICE, at, SPLASH_DB);
            } else if !broken && cracks > self.cracks {
                let k = usize::from(cracks - 1).min(1);
                self.post(c, CRACK, AK_ICE, ue(p.crack_x[k], p.top), CRACK_DB);
            }
            let frozen = p.refreeze.is_some_and(|r| r >= REFREEZE_AT);
            if frozen && !self.frozen {
                self.post(c, REFREEZE, AK_ICE, ue((p.left + p.right) / 2.0, p.top), REFREEZE_DB);
            }
            self.frozen = frozen;
        } else {
            self.frozen = false;
        }
        self.cracks = cracks;
        self.broken = broken;
        // The icicles.
        let icicles = &v.icicles;
        for (k, ic) in icicles.iter().enumerate() {
            let now = Ic::of(ic.state);
            let was = self.icicles.get(k).copied().unwrap_or(now);
            match (was, now) {
                (Ic::Hang, Ic::Shake) => self.post(c, TINKLE, AK_ICICLE, ue(ic.x, ic.root), TINKLE_DB),
                (Ic::Shake | Ic::Fall | Ic::Hang, Ic::Shattered) => {
                    let y = match ic.state {
                        IcicleState::Shattered { y, .. } => y,
                        _ => ic.root,
                    };
                    self.post(c, SHATTER, AK_ICICLE, ue(ic.x, y), SHATTER_DB);
                }
                _ => {}
            }
        }
        self.icicles = icicles.iter().map(|ic| Ic::of(ic.state)).collect();
        // The blizzard.
        let b = v.blizzard;
        let gust = match b {
            None => Gust::Calm,
            Some(b) if b.tell => Gust::Tell,
            Some(_) => Gust::Push,
        };
        if let Some(b) = b {
            self.gust_dir = -f64::from(b.dir);
        }
        if gust != self.gust {
            if self.gust != Gust::Calm {
                c.push(Call::StopKey { key: KEY_HOWL.to_owned(), fade: HOWL_FADE, curve: None });
            }
            let ev = match gust {
                Gust::Calm => None,
                Gust::Tell => Some(HOWL_TELL),
                Gust::Push => Some(HOWL),
            };
            if let Some(ev) = ev {
                self.howl_place(c);
                c.post(ev, Some(AK_BLIZZARD), Some(KEY_HOWL.to_owned()), None, None);
            }
        }
        self.gust = gust;
        // The sleigh: its bells from before it is in sight until it is gone.
        let sl = v.sleigh;
        self.sleigh = sl.map(|s| ue(s.x, s.y));
        match (sl, self.bells) {
            (Some(_), b) if b.is_none_or(|b| tick < b || tick - b >= BELLS_EVERY) => {
                self.bells = Some(tick);
                self.sleigh_place(c);
                c.post(BELLS, Some(AK_SLEIGH), Some(KEY_BELLS.to_owned()), None, None);
            }
            (None, Some(_)) => {
                self.bells = None;
                c.push(Call::StopKey { key: KEY_BELLS.to_owned(), fade: BELLS_FADE, curve: None });
            }
            _ => {}
        }
        // The present: its landing as it stops falling, its pop as it opens into its item.
        let at = v.present.map(|(x, y, _)| ue(x, y));
        let falling = matches!((self.present, at), (Some(was), Some(now)) if was[2] - now[2] > 0.1);
        if let Some(now) = at
            && self.falling
            && !falling
        {
            self.post(c, LAND, AK_PRESENT, now, LAND_DB);
        }
        if let (Some(was), None) = (self.present, at) {
            self.post(c, POP, AK_PRESENT, was, POP_DB);
            self.post(c, TINKLE, AK_PRESENT, was, TINKLE_DB);
        }
        self.present = at;
        self.falling = falling;
    }

    /// The frame's listener `pos`: kept for the next tick's sounds, the howl kept upwind and the bells on the
    /// sleigh.
    pub(super) fn place(&mut self, pos: V3, c: &mut Calls) {
        self.lis = Some(pos);
        if self.gust != Gust::Calm {
            self.howl_place(c);
        }
        if self.bells.is_some() {
            self.sleigh_place(c);
        }
    }

    /// Where a sound of `at` (UE) plays `db` under its own: in its way from the listener, at least as far as it is.
    fn heard_at(&self, at: V3, db: f64) -> V3 {
        let Some(lis) = self.lis else { return at };
        let to = [at[0] - lis[0], at[1] - lis[1], at[2] - lis[2]];
        let len = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
        let way = if len > 1.0 { [to[0] / len, to[1] / len, to[2] / len] } else { [-1.0, 0.0, 0.0] };
        let d = Att::Near.at(db).max(len);
        [lis[0] + way[0] * d, lis[1] + way[1] * d, lis[2] + way[2] * d]
    }

    fn post(&self, c: &mut Calls, ev: &str, owner: i32, at: V3, db: f64) {
        let p = self.heard_at(at, db);
        c.rtpc("cha_locally_controlled", 1.0, owner, 0.0);
        c.post(ev, Some(owner), None, None, Some(p));
    }

    fn howl_place(&self, c: &mut Calls) {
        let lis = self.lis.unwrap_or([0.0; 3]);
        let at = [lis[0] - UPWIND * 0.2, lis[1] - self.gust_dir * UPWIND, lis[2]];
        c.emitter(AK_BLIZZARD, self.heard_at(at, HOWL_DB), [1.0, 0.0, 0.0]);
    }

    fn sleigh_place(&self, c: &mut Calls) {
        if let Some(at) = self.sleigh {
            c.rtpc("cha_locally_controlled", 1.0, AK_SLEIGH, 0.0);
            c.emitter(AK_SLEIGH, self.heard_at(at, BELLS_DB), [1.0, 0.0, 0.0]);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mvs_audio::tape::post::Line;

    use super::*;

    fn calls(w: &mut Winter, tick: i32, v: &Views) -> Vec<Line> {
        let mut out = Vec::new();
        let mut c = Calls { tick: u32::try_from(tick).unwrap_or(0), out: &mut out };
        w.hear(tick, v, &mut c);
        out
    }

    fn posts(out: &[Line]) -> Vec<(String, Option<V3>)> {
        out.iter()
            .filter_map(|l| match &l.call {
                Call::Post { ev, at, .. } => Some((ev.clone(), *at)),
                _ => None,
            })
            .collect()
    }

    fn names(out: &[Line]) -> Vec<String> {
        posts(out).into_iter().map(|p| p.0).collect()
    }

    fn stops(out: &[Line]) -> Vec<String> {
        out.iter()
            .filter_map(|l| match &l.call {
                Call::StopKey { key, .. } => Some(key.clone()),
                _ => None,
            })
            .collect()
    }

    fn pond(cracks: u8, refreeze: Option<f32>) -> PondIce {
        PondIce { left: 400.0, right: 2000.0, top: -40.0, cracks, crack_x: [900.0, 1500.0], crack_age: 0.0, refreeze }
    }

    /// A trace match's World on a stage given every winter hazard: they load with the hazards on, none with them
    /// off.
    #[test]
    fn the_scope_is_the_stages_hazards_with_them_on() {
        let Some(at) = mvs_sim_trace::harness::at_baseline("m4-flow", 0) else { return };
        let mut w = at.w;
        let mut data = (*w.data).clone();
        data.stage.winter = Some(mvs_data::stage::StageWinter {
            ice: Some("PondIce".to_owned()),
            icicles: vec![[1800.0, 420.0]],
            blizzard: true,
            sleigh: Some(1600.0),
        });
        w.data = Arc::new(data);
        Arc::make_mut(&mut w.setup).allow_hazards = true;
        assert_eq!(scope(&w), SOUNDS.map(str::to_owned).to_vec());
        Arc::make_mut(&mut w.setup).allow_hazards = false;
        assert!(scope(&w).is_empty());
    }

    /// A crack each time one more is struck, the break with its splash once, the freezing over once.
    #[test]
    fn the_pond_cracks_breaks_and_freezes_over_once_each() {
        let mut w = Winter::default();
        let v = |ice| Views { ice: Some(ice), ..Views::default() };
        assert!(names(&calls(&mut w, 1, &v(pond(0, None)))).is_empty());
        let out = calls(&mut w, 2, &v(pond(1, None)));
        assert_eq!(names(&out), [CRACK]);
        // (the first crack's place: sim x 900 is UE Y -900)
        assert_eq!(posts(&out)[0].1, Some([0.0, -900.0, -40.0]));
        assert!(names(&calls(&mut w, 3, &v(pond(1, None)))).is_empty());
        assert_eq!(names(&calls(&mut w, 4, &v(pond(2, Some(0.0))))), [BREAK, SPLASH]);
        assert!(names(&calls(&mut w, 5, &v(pond(2, Some(0.5))))).is_empty());
        assert_eq!(names(&calls(&mut w, 6, &v(pond(2, Some(0.85))))), [REFREEZE]);
        assert!(names(&calls(&mut w, 7, &v(pond(0, None)))).is_empty());
    }

    /// An icicle tinkles as it starts to shake and shatters where it lands.
    #[test]
    fn an_icicle_tinkles_then_shatters() {
        let mut w = Winter::default();
        let ic = |state| Views { icicles: vec![Icicle { x: -1800.0, root: 420.0, state }], ..Views::default() };
        assert!(names(&calls(&mut w, 1, &ic(IcicleState::Hanging { grown: 1.0 }))).is_empty());
        assert_eq!(names(&calls(&mut w, 2, &ic(IcicleState::Shaking { age: 0.0 }))), [TINKLE]);
        assert!(names(&calls(&mut w, 3, &ic(IcicleState::Falling { tip: 300.0 }))).is_empty());
        let out = calls(&mut w, 4, &ic(IcicleState::Shattered { y: 0.0, age: 0.0 }));
        assert_eq!(posts(&out), [(SHATTER.to_owned(), Some([0.0, 1800.0, 0.0]))]);
        assert!(names(&calls(&mut w, 5, &ic(IcicleState::Hanging { grown: 0.1 }))).is_empty());
    }

    /// The blizzard's tell howls, its push howls in the tell's place, and it fades out as it ends.
    #[test]
    fn the_blizzard_howls_through_its_tell_and_push() {
        let mut w = Winter::default();
        let b =
            |tell| Views { blizzard: Some(Blizzard { dir: 1.0, strength: 0.5, age: 0.0, tell }), ..Views::default() };
        assert_eq!(names(&calls(&mut w, 1, &b(true))), [HOWL_TELL]);
        assert!(names(&calls(&mut w, 2, &b(true))).is_empty());
        let out = calls(&mut w, 3, &b(false));
        assert_eq!((names(&out), stops(&out)), (vec![HOWL.to_owned()], vec![KEY_HOWL.to_owned()]));
        let out = calls(&mut w, 4, &Views::default());
        assert_eq!((names(&out), stops(&out)), (vec![], vec![KEY_HOWL.to_owned()]));
    }

    /// The bells ring as the sleigh nears, again while it flies, and fade as it is gone; its present lands and pops.
    #[test]
    fn the_sleigh_rings_and_its_present_lands_and_pops() {
        let mut w = Winter::default();
        let sl = |x| Views {
            sleigh: Some(Sleigh { x, y: 1600.0, dir: 1.0, age: -60.0, dropped: false }),
            ..Views::default()
        };
        assert_eq!(names(&calls(&mut w, 10, &sl(-3000.0))), [BELLS]);
        assert!(names(&calls(&mut w, 11, &sl(-2990.0))).is_empty());
        assert_eq!(names(&calls(&mut w, 10 + BELLS_EVERY, &sl(0.0))), [BELLS]);
        let out = calls(&mut w, 11 + BELLS_EVERY, &Views::default());
        assert_eq!((names(&out), stops(&out)), (vec![], vec![KEY_BELLS.to_owned()]));
        let pr = |y| Views { present: Some((300.0, y, 0.0)), ..Views::default() };
        assert!(names(&calls(&mut w, 500, &pr(900.0))).is_empty());
        assert!(names(&calls(&mut w, 501, &pr(880.0))).is_empty());
        assert_eq!(names(&calls(&mut w, 502, &pr(0.0))), Vec::<String>::new());
        assert_eq!(names(&calls(&mut w, 503, &pr(0.0))), [LAND]);
        assert!(names(&calls(&mut w, 504, &pr(0.0))).is_empty());
        assert_eq!(names(&calls(&mut w, 505, &Views::default())), [POP, TINKLE]);
    }

    /// The picture's icicle length and shatter time are the sim's.
    #[test]
    fn the_looks_icicle_is_the_sims() {
        use mvs_sim::world::winter::{ICICLE_LEN, ICICLE_SHATTER};
        assert_eq!(mvs_render::winter::ICICLE_LEN, ICICLE_LEN);
        #[allow(clippy::cast_precision_loss)]
        let shatter = ICICLE_SHATTER as f32 * mvs_sim::consts::DT;
        assert!((mvs_render::winter::SHATTER_LIFE - shatter).abs() < 1e-6);
    }

    /// With the listener known, a sound plays from its way at the distance that gives its level, never nearer than
    /// it is.
    #[test]
    fn a_sound_plays_from_its_way_at_its_level() {
        let w = Winter { lis: Some([3000.0, 0.0, 0.0]), ..Winter::default() };
        let p = w.heard_at([0.0, 0.0, 0.0], -16.5);
        assert!((p[0] - (3000.0 - 20_000.0)).abs() < 1.0 && p[1].abs() < 1e-9);
        let p = w.heard_at([0.0, 0.0, 0.0], 0.0);
        assert!((p[0] - (3000.0 - 10_000.0)).abs() < 1.0);
        assert_eq!(Winter::default().heard_at([1.0, 2.0, 3.0], -10.0), [1.0, 2.0, 3.0]);
    }
}
