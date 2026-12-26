//! Play both offline matches to the renderer's inputs. Each side owns its
//! placer, effects, camera and sound state for the whole run.
use super::{A, discover, fixture, hud, key, pixels, sound::Posts};
use crate::packages::Plan;
use crate::prepare::{PrepKey, PrepareJob, Prepared};
use mvs_render::fx::{CameraRoot, Fx};
use mvs_sim::{
    InputState, World,
    actors::{ActorRef, ProjectileClass, WorldActorClass, WorldActorState},
    combat::defense::enable_rage,
    fighter,
    input::{Dir, NO_INPUT},
    setup::TeamStyle,
};
use mvs_store::Store;
use mvs_view::{ActorPose, Camera, FighterPose, MatchCamera, MeshPose};
use serde_json::{Value, json};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

struct Match {
    prep: Prepared,
    camera: MatchCamera,
    fx: Fx,
    posts: Posts,
    pixels: pixels::Frames,
    intro: Vec<(i32, String)>,
    fighters: Vec<FighterPose>,
    actors: Vec<ActorPose>,
    draws: Vec<mvs_vfx::EmitterDraw>,
}

impl Match {
    fn new(store: &Store, k: PrepKey) -> Self {
        let mut prep = PrepareJob::headless(k, store.clone()).run().unwrap();
        let camera = MatchCamera::new(&prep.world, 16. / 9.);
        let posts = Posts::new(store, &prep);
        let mut fx = prep.parts.fx.take().unwrap();
        let pixels = pixels::Frames::new(store, &prep, &camera, &mut fx, &posts);
        Self { prep, camera, fx, posts, pixels, intro: vec![], fighters: vec![], actors: vec![], draws: vec![] }
    }

    fn step(&mut self, input: &[InputState], alpha: f32) -> (Camera, bool) {
        let w = &mut self.prep.world;
        w.step(input);
        let p = &mut self.prep.poser;
        p.place(w);
        p.intro_sounds(&mut self.intro);
        p.set_camera(self.camera.rig.root, self.camera.rig.pov.up);
        p.present(w, 1., &mut self.fighters, &mut self.actors);
        self.pixels.tick(w, &mut self.fx);
        self.fx.camera = Some(CameraRoot::of(&self.camera.rig));
        self.fx.step(w, &self.fighters, &self.actors).unwrap();
        for a in self.fx.ko_anchors.drain(..) {
            self.camera.ko_anchor(a.y, a.z, a.hold);
        }
        self.camera.step(w);
        self.posts.tick(w, &self.intro, &mut self.fx);

        let camera = self.camera.camera(alpha);
        p.set_camera(self.camera.rig.root, self.camera.rig.pov.up);
        p.present(w, alpha, &mut self.fighters, &mut self.actors);
        self.prep.key.packages.present_models(w, p, alpha, &mut self.fighters);
        self.pixels.frame(&self.camera, p, &mut self.fx, alpha);
        self.fx.frame(w, f64::from(alpha));
        self.posts.frame(w, &self.camera.rig.pov, &mut self.fx);
        self.fx.sounds.clear();
        // The renderer consumes the same particle stream. Drawing it twice
        // would also advance the random stream of beam emitters twice.
        if self.pixels.draw(&self.prep, alpha, &camera, &self.fighters, &self.actors, &mut self.fx) {
            self.draws.clear();
            return (camera, true);
        }
        let player = &mut self.fx.player;
        player.set_view(camera.origin, [0, 1, 2].map(|i| camera.translated_world_to_view[i][2]));
        player.set_camera_up([0, 1, 2].map(|i| camera.translated_world_to_view[i][1]));
        player.set_lod_factor(2. * (1. / camera.view_to_clip[0][0]).atan().to_degrees() / 90.);
        player.draws(camera.origin, alpha, &mut self.draws);
        (camera, false)
    }

    // Sample transforms, never the source assets. The digest covers all
    // placed mesh and skinning matrices, including held and detached props.
    fn sample(&self) -> Value {
        let mut h = DefaultHasher::new();
        let mut roots = vec![];
        for m in self.fighters.iter().flat_map(|f| &f.meshes).chain(self.actors.iter().flat_map(|a| &a.meshes)) {
            roots.push([m.to_world[3], m.to_world[7], m.to_world[11]]);
            m.lod.hash(&mut h);
            m.shown.hash(&mut h);
            m.to_world.map(f32::to_bits).hash(&mut h);
            m.bones.len().hash(&mut h);
            for b in &m.bones {
                b.map(f32::to_bits).hash(&mut h);
            }
            for (name, weight) in &m.morphs {
                name.hash(&mut h);
                weight.to_bits().hash(&mut h);
            }
        }
        json!({"roots":roots,"geometry":format!("{:016x}", h.finish()),"emitters":self.fx.player.draw_params().len()})
    }
}

// Compare the entire pose after undoing only this package's exact registered
// asset aliases. Never modify the buffers the poser reuses on the next tick.
fn source(plan: &Plan, kind: &str, path: &mut Arc<str>) {
    if let Some(name) = plan.asset_source(kind, path) {
        *path = name.into();
    }
}

// Equality of raw paths would let a fallback to the reference model pass.
// Check the package's own draw before undoing aliases for the pose comparison.
fn bound_mesh(plan: &Plan, native: &[MeshPose], package: &MeshPose, at: &str) {
    let expected = &native.first().expect("native mesh").mesh;
    assert_ne!(&package.mesh, expected, "{at} package drew the raw native mesh");
    assert_eq!(plan.asset_source("mesh", &package.mesh).as_deref(), Some(expected.as_ref()), "{at} mesh alias");
}

fn meshes(plan: &Plan, native: &[MeshPose], package: &mut [MeshPose], at: &str) {
    if native.len() != package.len() {
        let list = |poses: &[MeshPose]| {
            poses
                .iter()
                .map(|m| (plan.asset_source("mesh", &m.mesh).unwrap_or_else(|| m.mesh.to_string()), m.shown.clone()))
                .collect::<Vec<_>>()
        };
        panic!("{at} mesh count: {:?} vs {:?}", list(native), list(package));
    }
    for (i, (a, b)) in native.iter().zip(package).enumerate() {
        source(plan, "mesh", &mut b.mesh);
        for mat in &mut b.materials {
            source(plan, "material", &mut mat.path);
            for (_, tex) in &mut mat.textures {
                source(plan, "texture", tex);
            }
        }
        if a != b {
            assert_eq!(a.mesh, b.mesh, "{at} mesh {i}");
            assert_eq!(a.to_world, b.to_world, "{at} mesh {i} placement");
            assert_eq!(a.materials, b.materials, "{at} mesh {i} materials");
            assert_eq!(a.bones.len(), b.bones.len(), "{at} mesh {i} bone count");
            for (j, (left, right)) in a.bones.iter().zip(&b.bones).enumerate() {
                assert_eq!(left, right, "{at} mesh {i} bone {j}");
            }
            assert_eq!(a.morphs, b.morphs, "{at} mesh {i} morphs");
            panic!("{at} mesh {i} LOD, sections or draw flags differ");
        }
    }
}

struct Pair {
    native: Match,
    package: Match,
    hud: hud::Pair,
    case: &'static str,
    tick: usize,
    visible: usize,
    draws: usize,
    samples: Vec<Value>,
}

impl Pair {
    fn new(store: &Store, case: &'static str, native: PrepKey, plan: Plan, both: bool) -> Self {
        let mut package = native.clone();
        package.packages = plan;
        package.setup.players[0].character = Some(A.into());
        if both {
            package.setup.players[1].character = Some(A.into());
        }
        let native = Match::new(store, native);
        let package = Match::new(store, package);
        assert!(package.prep.key.packages.contains(A));
        let w = &package.prep.world;
        assert_eq!(w.char_data(w.players[0]).key, A);
        assert_eq!(w.char_data(w.players[1]).key, if both { A } else { "shaggy" });
        let hud = hud::Pair::new(store, &native.prep, &package.prep);
        Self { native, package, hud, case, tick: 0, visible: 0, draws: 0, samples: vec![] }
    }

    fn step(&mut self, input: &[InputState]) {
        let at = format!("{} tick {}", self.case, self.tick);
        let (a, b) = (&mut self.native, &mut self.package);
        let alpha = if self.tick.is_multiple_of(2) { 1. } else { 0.5 };
        let frame = a.step(input, alpha);
        assert_eq!(frame, b.step(input, alpha), "{at} camera");
        a.pixels.compare(&mut b.pixels, self.case, self.tick);
        assert_eq!(a.intro, b.intro, "{at} intro");
        a.posts.compare(&mut b.posts, self.tick);
        self.hud.check(&a.prep, &b.prep, &frame.0, alpha);
        a.prep.world.events.clear();
        b.prep.world.events.clear();
        for (i, &side) in a.prep.world.players.iter().enumerate() {
            assert_eq!(
                a.prep.poser.hud_point(&a.prep.world, side, alpha),
                b.prep.poser.hud_point(&b.prep.world, b.prep.world.players[i], alpha),
                "{at} HUD {i}"
            );
        }
        assert_eq!(a.prep.poser.scenery_places(), b.prep.poser.scenery_places(), "{at} scenery");
        let plan = &b.prep.key.packages;
        let world = &b.prep.world;
        let mut visible = 0;
        assert_eq!(a.fighters.len(), b.fighters.len(), "{at} fighters");
        for (left, right) in a.fighters.iter().zip(&b.fighters) {
            if !right.hidden
                && let Some(body) = right.meshes.first()
                && !body.bones.is_empty()
                && !body.materials.is_empty()
                && body.shown.contains(&true)
                && let Some(&id) = world.players.get(right.fighter as usize)
            {
                if world.char_data(id).key == A {
                    bound_mesh(plan, &left.meshes, body, &at);
                }
                visible += 1;
            }
            if left != right {
                let mut pose = right.clone();
                meshes(plan, &left.meshes, &mut pose.meshes, &at);
                assert_eq!(left.fighter, pose.fighter, "{at} fighter id");
                assert!(left == &pose, "{at} fighter visibility, priority or skin");
            }
        }
        assert_eq!(a.actors.len(), b.actors.len(), "{at} actors");
        for (left, right) in a.actors.iter().zip(&b.actors) {
            if let Some(ActorRef::Projectile(id)) = right.actor
                && let Some(shot) = world.actors.projectiles.get(id)
                && matches!(shot.class, ProjectileClass::HealingThrow | ProjectileClass::HeavyHealingThrow)
                && let Some(mesh) = right.meshes.first()
            {
                assert!(plan.modeled_actor(world.names.str(shot.cls)), "{at} projectile owner");
                bound_mesh(plan, &left.meshes, mesh, &at);
            }
            if left != right {
                let mut pose = right.clone();
                meshes(plan, &left.meshes, &mut pose.meshes, &at);
                // The native static draw carries no actor id. The package uses its
                // projectile id to resolve the creator's material after reflection.
                if left.actor.is_none()
                    && let Some(ActorRef::Projectile(id)) = pose.actor
                {
                    let shot = world.actors.projectiles.get(id).expect("live projectile");
                    assert!(matches!(shot.class, ProjectileClass::HealingThrow | ProjectileClass::HeavyHealingThrow));
                    assert!(plan.modeled_actor(world.names.str(shot.cls)));
                    pose.actor = None;
                }
                assert!(left == &pose, "{at} actor {:?} reference, secondary view or sockets", left.actor);
            }
        }
        assert_eq!(a.draws.len(), b.draws.len(), "{at} emitters");
        for (i, (left, right)) in a.draws.iter().zip(&b.draws).enumerate() {
            assert!(
                left == right,
                "{at} emitter {i} {} vs {} ({} vs {} vertex bytes)",
                left.material,
                right.material,
                left.vertices.len(),
                right.vertices.len()
            );
        }
        assert_eq!(a.fx.player.draw_params(), b.fx.player.draw_params(), "{at} draw parameters");
        assert_eq!(a.fx.decals(), b.fx.decals(), "{at} floor decals");
        assert!(a.fx.components.iter().eq(b.fx.components.iter()), "{at} component meshes");
        self.draws += a.draws.len();
        if visible == world.players.len() {
            self.visible += 1;
        }
        self.tick += 1;
        if self.tick.is_multiple_of(60) || self.tick == 1 {
            self.sample();
        }
    }

    fn start(&mut self) {
        let idle = vec![NO_INPUT; self.native.prep.world.players.len()];
        while !self.native.prep.world.flow.match_started {
            assert!(self.tick < 600, "{} never started", self.case);
            self.step(&idle);
        }
        for _ in 0..20 {
            self.step(&idle);
        }
    }

    fn sample(&mut self) {
        if std::env::var_os("MVS_PARITY_SNAPSHOTS").is_some() {
            self.samples.push(json!({"tick":self.tick,"native":self.native.sample(),"package":self.package.sample()}));
        }
    }

    fn finish(mut self) {
        let (a, b) = (&mut self.native, &mut self.package);
        a.posts.end(&a.prep.world);
        b.posts.end(&b.prep.world);
        a.posts.compare(&mut b.posts, self.tick);
        a.posts.report();
        a.pixels.finish();
        eprintln!(
            "{}: {} ticks, {} paired visible poses, {} emitter draws",
            self.case, self.tick, self.visible, self.draws
        );
        assert!(self.visible > 0 && self.draws > 0);
        if let Some(folder) = std::env::var_os("MVS_PARITY_SNAPSHOTS") {
            let path = std::path::Path::new(&folder).join(format!("{}.json", self.case));
            std::fs::write(path, serde_json::to_vec_pretty(&self.samples).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE and the m4-flow recording"]
fn presentation_replay() {
    let store = Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = fixture::presented("presentation-flow", &store);
    let trace = mvs_trace::Trace::read(&mvs_sim_trace::run::baseline().dir.join("m4-flow.trace")).unwrap();
    let h = &trace.header;
    assert_eq!(h.name, "m4-flow");
    assert!(h.stop.contains("travel") && h.calls.is_empty());
    assert_eq!(h.world_seed, 5.);
    let mut k = key(Plan::default(), "shaggy", "shaggy");
    k.setup = mvs_sim_trace::setup_of(&h.setup).unwrap();
    k.stage = h.stage.as_deref().unwrap_or(mvs_sim_trace::TRACE_STAGE).into();
    k.seed = 5;
    assert_eq!(k.setup.players.len(), 2);
    assert!(k.setup.players.iter().all(|p| !p.bot && p.character.as_deref() == Some("shaggy")));
    let mut pair = Pair::new(&store, "m4-flow", k, discover(&dir), true);
    let book = mvs_sim_trace::Book::new(&pair.native.prep.world.data);
    for i in 0..trace.len() {
        let frame = trace.frame(i).unwrap();
        let input: Vec<_> =
            frame.inputs.iter().map(|r| mvs_sim_trace::input_of(r, &pair.native.prep.world, &book)).collect();
        pair.step(&input);
    }
    assert!(pair.native.prep.world.flow.match_over && pair.package.prep.world.flow.match_over);
    pair.sample();
    pair.finish();
}

fn arrange(w: &mut World, case: &str) {
    let owner = w.players[0];
    for (f, x) in [(owner, 0.), (w.players[1], -680.)] {
        let body = &mut w.fighter_mut(f).body;
        body.x = x;
        body.prev_x = x;
        body.facing_dir = if f == owner { 1. } else { -1. };
    }
    if case == "wave" {
        let tag = w.lit("RockMesh");
        fighter::unequip_object(w, owner, tag);
    }
    if matches!(case, "heavy" | "wave") {
        enable_rage(w, owner, false);
    }
}

fn observed(side: &Match, case: &str) -> bool {
    let w = &side.prep.world;
    let f = w.players[0];
    let class = match case {
        "charge" => return w.fighter(f).rage.rage_enabled,
        "wave" => {
            return w
                .actors
                .actors
                .iter()
                .any(|(_, a)| !a.dead && a.owner == f && a.class == WorldActorClass::GroundWave);
        }
        "heavy" => ProjectileClass::HeavyHealingThrow,
        "throw" => ProjectileClass::HealingThrow,
        _ => unreachable!(),
    };
    w.actors.projectiles.iter().any(|(id, p)| {
        !p.dead
            && p.owner == Some(f)
            && p.class == class
            && side.actors.iter().any(|a| {
                a.actor == Some(ActorRef::Projectile(id)) && a.meshes.first().is_some_and(|m| m.shown.contains(&true))
            })
    })
}

#[test]
#[ignore = "needs MVS_STORE"]
fn presentation_specials() {
    let store = Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = fixture::presented("presentation-specials", &store);
    let plan = discover(&dir);
    for case in ["throw", "heavy", "wave", "charge"] {
        let mut k = key(Plan::default(), "shaggy", "shaggy");
        k.setup.flow = true;
        let mut pair = Pair::new(&store, case, k, plan.clone(), false);
        pair.start();
        arrange(&mut pair.native.prep.world, case);
        arrange(&mut pair.package.prep.world, case);
        let mut seen = false;
        for i in 0..210 {
            let mut input = [NO_INPUT; 2];
            if i == 0 || (case == "charge" && i < 150) {
                let dir = if case == "charge" { Dir::Neutral } else { Dir::Down };
                input[0] = InputState { special: true, atk_dir: Some(dir), ..NO_INPUT };
            }
            pair.step(&input);
            if !seen && observed(&pair.package, case) {
                pair.sample();
                seen = true;
            }
        }
        assert!(seen, "{case} failed to reach its expected presentation");
        pair.finish();
    }
}

// Keep the opponent away from the pickup and the ally. The charged recovery
// grants the ally an on-hit effect. The pickup separately gives healing.
#[test]
#[ignore = "needs MVS_STORE"]
fn presentation_ally_effects() {
    let store = Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = fixture::presented("presentation-ally", &store);
    let mut k = key(Plan::default(), "shaggy", "shaggy");
    k.setup.flow = true;
    k.setup.team_style = TeamStyle::TwoVsTwo;
    k.setup.players.push(k.setup.players[0].clone());
    for (p, team) in k.setup.players.iter_mut().zip([0, 1, 0]) {
        p.team = Some(team);
    }
    let mut pair = Pair::new(&store, "ally", k, discover(&dir), false);
    pair.start();
    let place_ally = |w: &mut World, x: f32| {
        let ally = w.players[2];
        let body = &mut w.fighter_mut(ally).body;
        body.x = x;
        body.prev_x = x;
    };
    for w in [&mut pair.native.prep.world, &mut pair.package.prep.world] {
        arrange(w, "ally");
        place_ally(w, 350.);
    }
    let mut pickup = false;
    let mut granted = false;
    let mut expired = false;
    let mut healed = false;
    let mut activated = false;
    let class = format!("@status.{A}.#on_hit");
    for tick in 0..540 {
        // A pickup responds to a fresh overlap only. Once it settles, place the
        // ally at the reference's position in both runs and let the match collect it.
        if !healed {
            let x = pair.native.prep.world.actors.actors.iter().find_map(|(_, a)| match &a.state {
                WorldActorState::SnackBox(s) if !a.dead && s.can_pick_up && s.age >= 90 => Some(s.x),
                _ => None,
            });
            if let Some(x) = x {
                place_ally(&mut pair.native.prep.world, x);
                place_ally(&mut pair.package.prep.world, x);
            }
        }
        // Return the ally to teleport range before spending the charge.
        if tick == 300 {
            place_ally(&mut pair.native.prep.world, 350.);
            place_ally(&mut pair.package.prep.world, 350.);
        }
        let mut input = [NO_INPUT; 3];
        if tick < 150 || tick == 300 {
            input[0] = InputState { special: true, atk_dir: Some(Dir::Neutral), ..NO_INPUT };
        }
        pair.step(&input);
        let w = &pair.package.prep.world;
        let owner = w.players[0];
        pickup |= w
            .actors
            .actors
            .iter()
            .any(|(_, a)| !a.dead && a.owner == owner && a.class == WorldActorClass::HealingPickup);
        activated |= w
            .actors
            .projectiles
            .iter()
            .any(|(_, p)| p.activated && p.owner == Some(owner) && p.class == ProjectileClass::ChargeBurst);
        let has = |w: &World, name: &str| {
            w.fighter(w.players[2]).buffs.buffs.iter().any(|b| w.names.str(b.cls) == name && b.frames > 0.)
        };
        let active = has(w, &class);
        let heal = has(w, "Buff_HealOverTime_C");
        assert_eq!(has(&pair.native.prep.world, "Buff_ScoobySnack_C"), active, "ally grant on tick {tick}");
        assert_eq!(has(&pair.native.prep.world, "Buff_HealOverTime_C"), heal, "ally healing on tick {tick}");
        granted |= active;
        expired |= granted && !active;
        healed |= heal;
    }
    assert!(pickup && healed, "pickup spawned {pickup}, ally healed {healed}");
    assert!(granted && expired, "ally grant applied {granted}, expired {expired}");
    assert!(activated, "the charged teleport burst never activated");
    pair.finish();
}
