# mvs-render

The renderer on Direct3D 11. The build's cooked vertex and pixel shaders are created unchanged from the store and fed
the build's own inputs: the View, GPUScene primitive and lightmap rows (`view`), the vertex factories and the material
uniform buffers (`material`). `gpu` holds the device and its caches, `assets` the store's meshes, textures and
materials on the GPU, `draw` the draw list and its executor, `targets` the deferred path's scene targets,
`renderer` the frame. The stage (`stage`, `scene`, `scenery`), deferred lighting (`lighting`), translucency
(`translucency`), post (`post`), fighters (`fighters`), particles (`particles`) and the effects the sim's events
start (`fx`) build on them.

The game (`mvs-app`) owns one `Renderer` and calls it once a frame with a `mvs_view::FrameInput` (what to draw,
GPU-free) and the `mvs_vfx::Player` (the particles). The renderer draws into its own targets and copies the final
picture to a texture the caller gives (the swap chain's back buffer); the UI (`mvs-ui`) draws over that afterwards.
The Direct3D names come through `mvs-d3d`, the material data through `mvs-material`.

In the spectator's Split view, `src/renderer/split.rs` draws the same frame through two cameras.
The upscale pass in `src/post/upscale.rs` joins the two views along the same diagonal the HUD uses.

A comment marked "(the port's own)" is a feature of this port that the beta does not have (the weather, the
Christmas decorations, the looks of the custom rules and player stage scenes). Everything else
mirrors the build.

## Where to start reading
1. `src/renderer.rs`: `Renderer`, `Passes`, `Frame` (what every pass after the base pass gets), `Renderer::draw`
   and `Renderer::draw_items` (the pass order).
2. `mvs-view` `src/frame.rs`: `FrameInput`, `Camera`, `MeshPose`, what a frame is made of.
3. `src/draw.rs`: `DrawItem`, `DrawList` and `execute`, which runs a list of items through one pass.
4. `src/material.rs`: `MaterialInstance` and its `make_pass`, a cooked material bound for a vertex factory and pass.
5. `src/gpu.rs`: `Gpu` (the device, the state cache by `StateKey`, `Texture`, `Buffer`) and `GpuTimer`.
6. `src/targets.rs` and `src/view.rs`: the scene targets and the rows the build's shaders read.
7. `src/lighting.rs`, `src/translucency.rs`, `src/particles.rs`, `src/post.rs`: the passes after the base pass.
8. `src/fx.rs` and `src/fx/chars/mod.rs`: `Fx`, the effects the sim's events start, and `CharFx`, one module per
   character or shared class.
9. `src/shaders.rs`: every shader of the port's own and its committed blob (see "Add a shader" below).
10. `src/look.rs`: a look, a visual idea drawn into a real frame (the `preview` tool's). What its pixels share
    (waves, slow noise, a mean of the scene) goes in one of its `bakes`, a small picture made once a frame.

[Package effects](src/fx/package.rs) validate templates and install actor trails before
the first tick. [Menu models](src/menuscene/package.rs) keep the selected revision mounted
while the preview or podium uses its clips and lights.

[Stage scenes](../../docs/stage-scenes.md) are prepared in
[`renderer/surfaces.rs`](src/renderer/surfaces.rs). The active selection pins its uploaded
meshes and material images. [Native materials](src/renderer/pbr.rs) bind PNG maps and
joint weights. The [opaque pass](src/renderer/pbr.hlsl) writes depth and the six G-buffer
targets before deferred lighting. [Stage particles](src/renderer/program/particles.rs)
use the opaque depth and absolute stage time. Stage objects follow `scenery_platforms` on a tick or a seek.
[`renderer/program.rs`](src/renderer/program.rs) fills the fixed constant buffer for
[`look/scene.hlsl`](src/look/scene.hlsl). Keep its row order, register numbers and operation
codes in sync with the stage reader. Only the engine supplies shader code. The scene pass
uses opaque depth and draws before translucent fighter effects and ringouts.

## How a frame flows
The game's frame loop is `mvs-app` `src/run.rs`. For one frame:
1. After the sim steps (`present_tick`), `ViewPoser::place` (mvs-view) places the views on the new tick, and
   `Fx::step` spawns, moves and ends the effects from the step's events, then ticks the particle player.
2. Each drawn frame, `ViewPoser::present` poses every view between the last two ticks (`alpha`), giving the
   `FighterPose` and `ActorPose` lists; the match camera gives the `Camera`.
3. The app sets the frame's extras on the renderer: the scenery (`scenery_frame`), the floor decals and component
   meshes `Fx` made, the blast box, the port's own looks (`lava_at`, `wind_at`, `weather_at` ...).
4. It builds a `FrameInput` and calls `Renderer::draw(&input, Some(&mut fx.player), Some(back_buffer))`.
5. `Renderer::draw` empties the draw list, then adds the items: the stage's static meshes, the blast border, the
   landscape, the fighters and actors (`fighters.rs`), the effects' component meshes, the meshes drawn into custom
   depth alone.
6. `Renderer::draw_items` uploads the View, primitive and lightmap rows, then runs the passes in this order:
   the particles' draws collected from the player, the priority captures, the base pass into the G-buffer (with the
   opaque particles), custom depth, the deferred decals, the deferred lighting, the decorations, the fog, the
   translucency volume, the translucent meshes, the translucent particles, the late translucent meshes, the
   distortion, the separate translucency composite, the port's own looks (weather, lava, flood, winter, hole, wind, then Blackout over them all),
   then the post chain into the output texture.
7. Each pass sets a `GpuTimer` mark; `draw` returns `FrameTimes` (CPU ms, GPU ms per pass a few frames late).

The menus' 3D scenes (the main menu, the podium, the pre-match screen) go through the same `draw_items` with
`ViewOf::Menu` (`src/menuscene/`).

Where to look for one thing on screen:
- where an effect is placed: `Fx` in `src/fx.rs` and `src/fx/attach.rs`; a character's effect: `src/fx/chars/<key>.rs`;
  a shared class's: `src/fx/shared/`;
- a fighter's pose: mvs-view `src/chars/<key>.rs` and `src/pose.rs`;
- a material's look: `src/material.rs` (`make_pass`) and the `material` kind in `mvs-material`;
- a stage: `src/stage.rs` (`Renderer::set_stage`), `src/scenery.rs`, `src/scenery/`.

## How to ...

### Add a pass or a shader of the port's own
The port's own HLSL (not the build's cooked shaders) is compiled by `lighting::compile`. Linux has no `D3DCompile`, so
each shader's DXBC is committed in `shaders/`, and `shaders/keys.txt` ties each blob to its source.
1. Write the HLSL as a `const` string in the module that draws it (`capture.rs` `SOURCE` is a short example), or in
   a `.hlsl` file read with `include_str!`.
2. In the pass's `new`, compile each entry with `crate::lighting::compile(SOURCE, "MainPS", "ps_5_0")` and create the
   shader on `gpu.dev`; take the fixed-function states from `gpu.state(StateKey::...)`.
3. Give the pass a `draw(&mut self, fr: &mut Frame)` and call it at its place in `Renderer::draw_items`, followed by
   `self.timer.mark(gpu, "<name>")`. A pass the renderer always has is made in `RendererParts::new`.
4. List every (source, entry, target) in `src/shaders.rs` `shaders()` with the `shader!` macro. Its blob's name is
   `<module>.<CONST>.<entry>.<target>`.
5. Create an empty file `shaders/<module>.<CONST>.<entry>.<target>.dxbc`: `shader!` reads it with `include_bytes!`,
   so the crate does not build until the file exists.
6. On Windows, write the blobs into an empty folder and fail on purpose, as `docs/development.md` "When you change
   Direct3D code or HLSL" says (PowerShell):
   ```
   $env:MVS_WRITE_DXBC = 'C:\temp\dxbc-render'
   cargo test --profile trace -p mvs-render --lib the_committed_dxbc_is_what_d3dcompile_makes
   Remove-Item Env:MVS_WRITE_DXBC
   ```
7. Replace every `.dxbc` and `keys.txt` in `shaders/` with the ones written; delete a blob no shader lists any more.
   Run the same test again without the variable: it passes when the blobs are what `D3DCompile` makes.

A look of the port's own built as a feature (`lava.rs`, `wind.rs`, `hole.rs`) follows the same steps through
`look_file()` and `look_source()`: each entry its `LookFile` compiles is listed in `shaders()`, and the look is added
to `every_look_entry_is_listed` in the same file.

### Add a Direct3D item the port has not used
Add its Win32 metadata name to `crates/mvs-d3d/names.txt` and run `cargo dev bindings` (see `crates/mvs-d3d`).

### Carry a graphics setting to the renderer
1. The field lives in `mvs-settings` `GraphicsSettings` (its default in `Default`, its reading in
   `Settings::from_value`); the Graphics page (`mvs-ui` `src/menu/widgets/preferences_graphics.rs`) or the Classic
   page (`preferences_classic.rs`) writes it.
2. `mvs-app` `src/apply.rs` `Shell::apply_settings` runs each frame: it compares the settings with what each target
   was last given and calls the renderer. The three scalability settings go through `scalability_of` into
   `Renderer::set_scalability` (anti-aliasing, resolution scale, texture quality); the decorations through
   `Renderer::set_decorations` (off unless asked: the game never does).
3. On the renderer, a setter keeps the value and makes again only what it changes (`set_scalability` calls `fit`,
   which makes the targets at the new view size).

### Draw one frame offscreen
Both tools play a recorded match (a trace of `crates/mvs-sim-trace/matches.json`, from `MVS_TRACES`, else
`.scratch/traces`, else the baseline `cargo dev baseline` records) to a tick and draw it with the dev store. They need
a GPU. `cargo dev tool render-frame --help` and `cargo dev tool preview --help` print every flag.
- `cargo dev tool render-frame --match m1-smoke --tick 600 --passes all --fx --frames 1 --warmup 0 --out <dir>`
  writes `final.png` and each scene target (`scenecolor.png`, `gbuffera.png` ...). Without `--passes all` only the
  base pass runs. `--target <name>` writes one target; `--aa`, `--scale` set the Graphics page's settings;
  `--debug` turns on the Direct3D debug layer; without `--frames 1` it times 500 draws.
- `render-frame --match <m> --tick <n> --grow` checks the match warm-up: it prints each frame that had to make a
  shader, state, input layout or asset during play.
- `cargo dev tool preview --match m1-smoke --tick 600 --time sunset --out <dir>` draws a built weather
  (`--time`, `--precip`), or a look folder (`--look <dir>`: a `look.json` and its HLSL file, `look.rs` `LookFile`),
  into the match on any `--stage`. It writes `still.png`, or `clip.mp4` with `--clip <seconds>` (ffmpeg on the PATH).
  A look folder is compiled by `D3DCompile`, so on Windows only.
- Without a trace, the game takes a picture itself: `cargo dev run --fighters <key> --bots 1 --shot <tick> --out
  <dir>` writes `shot-<tick>.png`.

`render-frame`'s `--pose-tape`, `--stage-test`, `--light-set`, `--gbuffer-dump` and `--compare` read files that the
oracle recorded (an earlier TypeScript version of the game this port was checked against, not published).

## Traps
- `Renderer::new` starts with every pass after the base pass off (`Passes::default()`). The game sets
  `renderer.passes = Passes::ALL`; a tool that does not draws an unlit G-buffer.
- A new shader of the port's own needs its empty `.dxbc` before the crate builds. On Windows a source edited since its
  blob was made still runs (it is compiled at load), so only the test and the Linux build show a stale blob.
  `mvs-ui` has its own `shaders/`, `keys.txt` and the same two tests.
- `GpuTimer` takes at most `TIMER_MARKS` marks a frame (in `renderer.rs`).
- `Scalability::default()` must equal what `mvs-settings` `GraphicsSettings::default()` gives; a test in `mvs-app`
  `src/apply.rs` checks it. The texture quality is a process-wide level (`texture_quality.rs`) read by samplers made
  after it is set.
- A mesh or effect the match can draw is made before the first frame (`warm.rs`, from
  `mvs_view::ViewPoser::warm_meshes` and each `CharFxHooks::warm`). One left out of those lists is made the first time
  it shows, which hitches; `render-frame --grow` finds it.
- A sound an effect module posts by a name its character's data does not hold is listed in `fx::chars::render_sounds`,
  or the match's sound scope does not load it.

## Check your change
- `cargo dev check -p mvs-render --tests` covers formatting, Clippy and the suite. Tests that need the dev store
  or a GPU report a skip when it is missing.
- A change to the port's own HLSL: the blob test above, on Windows.
- A change that shows: one picture with `render-frame` or `preview` before and after.
- The sim does not read this crate: no trace line moves.
