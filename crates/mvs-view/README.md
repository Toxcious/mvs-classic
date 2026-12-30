# mvs-view

What the renderer draws a tick with, without the GPU: the frame input (`frame`: the camera, each drawn mesh's pose
and materials, `FrameInput`), the views' posing from the `World` (`pose`, `anim`, `skins`: the character
views' posing, the animation nodes and the pose blends), the match camera (`camera`) and the reader of the pose
tape (`tape`).

It reads the sim's `World` and the store, and never changes the World. `mvs-render` draws what it gives; `mvs-app`
owns the `ViewPoser` and the `MatchCamera` and calls them each tick and each frame.

Posing is render code, not sim: it may compute in `f32`, and is checked against the pose tape within 0.001 cm.

## Where to start reading
1. `src/frame.rs`: `FrameInput`, `Camera`, `FighterPose`, `ActorPose`, `MeshPose`, `MaterialRef`: the output.
2. `src/pose.rs`: `ViewPoser`, with `new_local`, `place` (each tick) and `present` (each frame).
3. `src/view.rs`: a fighter's view (crossfades, the montage slot, the hit turn, the draw between two ticks).
4. `src/anim.rs`, `src/blend.rs`, `src/layered.rs`, `src/anim_nodes/`: the AnimBP nodes the views run.
5. `src/skins.rs`: a fighter's skin, its meshes, parts and material slots per team.
6. `src/actors.rs` and `src/actor_view.rs`: the projectiles' and items' views.
7. `src/chars/mod.rs`: `CharRender`, what one character's module adds to the shared view, and the `ENTRIES` and
   `RULES` tables; one file per character in `src/chars/`.
8. `src/camera.rs` holds `MatchCamera`, the match camera and its shake. A player stage's active focus joins
   the tracker spheres. Its moving bounds update the framing and the camera clamp from the current World.
9. `src/spectator.rs` derives a spectator's view from the live match camera and visible fighters.
   Free camera takes the match position and lens once, then follows the viewer's input.
   The match camera keeps tracking during a cut so the viewer can return to it at any frame.

## How it flows
1. `ViewPoser::new_local` makes a view per fighter from the World and the store at the match's start.
2. After the sim steps, `ViewPoser::place(&world)` follows the World to its new tick: new and gone pawns, each
   view's animation state, the step's events (material flashes, montage meshes), the component meshes.
3. Each drawn frame, `ViewPoser::present(&world, alpha, &mut fighters, &mut actors)` poses every view between the
   last two ticks and fills the frame's `FighterPose` and `ActorPose` lists.
4. The app builds a `FrameInput` from them and the camera's `Camera`, and hands it to `mvs_render::Renderer::draw`.

[Package models](src/skins/model.rs) bind declared assets to each costume and draw.
[Pose bindings](src/pose/package.rs) check the selected rig before the first tick.
[Actor draws](src/actors/package.rs) use the creating package even after a reflection.

## Where to change a fighter's look
- A character's own view rules: `src/chars/<key>.rs`, its `RENDER` (a `CharRender`, `CharRender::GENERIC` for none)
  and its `RULES` (the mesh rules of its projectiles and items). A new module is added to `ENTRIES` and `RULES` in
  `src/chars/mod.rs`, in the same order as the others.
- A part both the view and the effects read (a socket's place, an actor's place) is exported from `src/lib.rs` for
  `mvs-render` `src/fx/chars/<key>.rs`.
- A mesh or material set a match may draw is listed by `ViewPoser::warm_meshes` (`src/pose/warm.rs`), so the
  renderer makes it before the first frame.

## Traps
- `place` and `present` are separate on purpose: `place` runs after the sim has stepped (once per presented tick:
  an online frame that stepped several ticks places once, with all their events; a frame between ticks not at all),
  `present` once per drawn frame. State that follows the World goes in `place`; `present` only blends.
- Places in `FrameInput` are UE world units (cm, Z up) and its matrices UE's row-vector form; the views compute in
  their own space (metres, Y up: `src/math.rs`).

## Check your change
- `cargo dev check -p mvs-view --tests`. `tests/posing.rs` and the other tests need the dev store and skip without
  one.
- `tests/tape_check.rs` compares the posing with a pose tape the oracle recorded (an earlier TypeScript version of the
  game, not published); without the tape it passes with a note.
- A picture: `cargo dev tool render-frame` (see `crates/mvs-render`).
