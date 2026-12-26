//! MVS_PARITY_PIXELS=1 adds offscreen draws to the presentation tests. MVS_PARITY_PNG may name
//! a local folder for paired stills (native on the left). The comparison itself stays in memory.

use super::sound::Posts;
use crate::prepare::Prepared;
use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
use mvs_render::draw::Layer;
use mvs_render::fx::Fx;
use mvs_render::gpu::{TexDesc, TexKind, TexViews, Texture};
use mvs_render::scenery::SceneryMatch;
use mvs_render::{Assets, Gpu, Passes, Renderer, image};
use mvs_sim::World;
use mvs_sim::actors::WorldActorState;
use mvs_store::Store;
use mvs_view::{ActorPose, Camera, FighterPose, FrameInput, FrameTime, MatchCamera, ViewPoser};

const W: u32 = 1280;
const H: u32 = 720;

#[derive(Default)]
pub(super) struct Frames {
    // Each run owns its renderer and stage from the first tick. Neither run can borrow a mesh
    // or a cached material from its counterpart.
    scene: Option<Box<(Renderer, Texture)>>,
    picture: Option<Vec<u8>>,
    start: Option<i32>,
    seen: [bool; 3],
    visible: usize,
    compared: usize,
}

impl Frames {
    pub(super) fn new(store: &Store, prep: &Prepared, camera: &MatchCamera, fx: &mut Fx, posts: &Posts) -> Self {
        let Some(enabled) = std::env::var_os("MVS_PARITY_PIXELS") else { return Self::default() };
        assert_eq!(enabled, "1");
        let gpu = Gpu::new(None, false).unwrap();
        let assets = Assets::open(store.clone(), &gpu).unwrap();
        let target = gpu
            .texture(
                &TexDesc {
                    kind: TexKind::D2,
                    size: [W, H, 1],
                    mips: 1,
                    format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    views: TexViews { srv: true, rtv: true, ..Default::default() },
                },
                &[],
            )
            .unwrap();
        let mut r = Renderer::new(gpu, assets, [W, H]).unwrap();
        r.passes = Passes::ALL;
        let palette = mvs_view::skins::hud_palette(store).unwrap().unwrap();
        r.set_collection(mvs_view::skins::CENTRAL_PALETTE, &palette.central_palette());
        r.set_stage(&prep.key.stage).unwrap();
        let matched = SceneryMatch {
            me: prep.key.me,
            players: (0..prep.world.players.len()).collect(),
            seed: prep.key.seed.cast_unsigned(),
        };
        r.scenery_begin(Some(&mut fx.player), Some(&matched), Some(camera.rig.center));
        posts.audio.attach(&mut r, None);
        Self { scene: Some(Box::new((r, target))), ..Self::default() }
    }

    pub(super) fn tick(&mut self, w: &World, fx: &mut Fx) {
        let Some((r, _)) = self.scene.as_deref_mut() else { return };
        r.scenery_tick(1. / 60., Some(&mut fx.player), Some(w));
        r.scenery_platforms(w);
    }

    pub(super) fn frame(&mut self, camera: &MatchCamera, p: &ViewPoser, fx: &mut Fx, alpha: f32) {
        let Some((r, _)) = self.scene.as_deref_mut() else { return };
        r.platforms_at(f64::from(alpha));
        for place in p.scenery_places() {
            r.scenery_place(place.block, place.part, place.shown);
        }
        r.scenery_frame(f64::from(alpha), Some(camera.rig.center), Some(&mut fx.player));
    }

    // Sample throughout the replay, during startup, release and recovery in the directed cases,
    // and at the first visible projectile, ground wave and powered state.
    fn sample(&mut self, w: &World, actors: &[ActorPose]) -> bool {
        let tick = w.flow.tick;
        let elapsed = w.flow.match_started.then(|| tick - *self.start.get_or_insert(tick));
        let active = [
            // Native static projectile draws have no actor id. Use the same
            // simulation event and visible geometry on both sides.
            w.actors.projectiles.iter().any(|(_, p)| !p.dead)
                && actors.iter().any(|a| a.meshes.iter().any(|m| m.shown.contains(&true))),
            w.actors.actors.iter().any(|(_, a)| !a.dead && matches!(a.state, WorldActorState::Shockwave(_))),
            w.fighter(w.players[0]).rage.rage_enabled,
        ];
        let first = active.iter().zip(self.seen).any(|(&now, seen)| now && !seen);
        for (seen, now) in self.seen.iter_mut().zip(active) {
            *seen |= now;
        }
        first || tick % 90 == 0 || matches!(elapsed, Some(23 | 35 | 47 | 58 | 90 | 159 | 180))
    }

    // On sampled frames the renderer calls Player::draws. The caller must not run it a second
    // time, as beam emitters draw from the player's random stream.
    pub(super) fn draw(
        &mut self,
        prep: &Prepared,
        alpha: f32,
        camera: &Camera,
        fighters: &[FighterPose],
        actors: &[ActorPose],
        fx: &mut Fx,
    ) -> bool {
        let w = &prep.world;
        if self.scene.is_none() || !self.sample(w, actors) {
            return false;
        }
        let (r, target) = self.scene.as_deref_mut().unwrap();
        r.set_blast_box(&w.stage.blast);
        r.floor_decals = fx.decals().to_vec();
        r.set_component_meshes(&fx.components);
        let game = fx.player.game_time() as f32;
        let input = FrameInput {
            tick: w.flow.tick.try_into().unwrap(),
            alpha,
            time: FrameTime { game, real: game, delta: 1. / 60. },
            camera,
            fighters,
            actors,
            events: &w.events,
        };
        r.draw(&input, Some(&mut fx.player), Some(target)).unwrap();
        let frame = r.read_back(target).unwrap();
        if r.draw_list().opaque.iter().any(|item| item.layer == Layer::Fighter)
            && frame.as_chunks::<4>().0.iter().any(|p| p[..3] != frame[..3])
        {
            self.visible += 1;
        }
        self.picture = Some(frame);
        true
    }

    pub(super) fn compare(&mut self, other: &mut Self, case: &str, tick: usize) {
        let Some(a) = self.picture.take() else {
            assert!(other.picture.is_none(), "unexpected package frame {case} {tick}");
            return;
        };
        let b = other.picture.take().expect("package frame");
        assert_eq!(self.visible, other.visible, "{case} fighter visibility at tick {tick}");
        let len = (4 * W * H) as usize;
        assert_eq!((a.len(), b.len()), (len, len));
        if let Some(dir) = std::env::var_os("MVS_PARITY_PNG") {
            let dir = std::path::Path::new(&dir);
            std::fs::create_dir_all(dir).unwrap();
            let stride = 4 * W as usize;
            let mut pair = Vec::with_capacity(len * 2);
            for (left, right) in a.chunks_exact(stride).zip(b.chunks_exact(stride)) {
                pair.extend_from_slice(left);
                pair.extend_from_slice(right);
            }
            for alpha in pair.iter_mut().skip(3).step_by(4) {
                *alpha = 255;
            }
            image::write_png(&dir.join(format!("{case}-{:04}.png", tick + 1)), 2 * W, H, &pair).unwrap();
        }
        let mismatch = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0).filter(|(l, r)| l[..3] != r[..3]).count();
        if mismatch > 0 {
            let difference = image::diff(&a, &b, W, H);
            panic!("{case} frame {}: {mismatch} pixels differ, mean RGB error {}", tick + 1, difference.mean);
        }
        self.compared += 1;
    }

    pub(super) fn finish(&self) {
        if self.scene.is_some() {
            assert!(self.visible > 0 && self.compared > 0 && self.picture.is_none());
            eprintln!(
                "{} paired {W}x{H} frames, zero RGB differences, {} with fighter draws",
                self.compared, self.visible
            );
        }
    }
}
