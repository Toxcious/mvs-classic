# Particle systems for a full fighter

Use `effects.particles` in [presentation.json](../fighter-presentation.md#effects-and-feedback)
to combine emitters. This example borrows the material of the first sprite
at index 0 of an installed system called `DustSprite`. Use the name and
emitter index from your own import. The bindings below assume a declared
[shot](actors.md#declare-and-spawn-roles) and a [guard](status.md#charged-protection).
Omit either binding if your fighter does not use it.

```json
{
  "effects": {
    "particles": {
      "dust": {
        "emitters": [{
          "material": "DustSprite", "index": 0, "duration": 0.4,
          "batches": [{"at": 0, "count": 6}],
          "lifetime": {"mode": "uniform", "values": [0.2, 0.4]},
          "size": {"values": [5, 5, 5]},
          "color": {"values": [0.9, 0.7, 0.4]},
          "alpha": {"values": [1]},
          "velocity": {"mode": "uniform", "values": [-10, -5, 20, 10, 5, 35]},
          "alpha_scale": {"hz": 1, "values": [1, 0]}
        }]
      }
    },
    "shots": {"@shot:0": {"template": "$dust", "effect": {}}},
    "status": {"@guard": [{"template": "$dust", "socket": "@capsule"}]}
  }
}
```

Name up to 64 local systems, including at most 32
[bursts](../fighter-presentation.md#effects-and-feedback). Give each a
unique name of 1–64 ASCII letters, digits, underscores or hyphens.
Use `$dust` in the effects block and
`$mod.demo.runner/dust` in a simulation cue for fighter `mod.demo.runner`.
A system takes 1–16 emitters, with a combined budget of 192 particles
including at most 24 mesh units. The loader counts every batch that
can overlap and includes a tick of rate spawning.

## Emitters

- `material` selects a system in the local import and `index` selects
  an emitter of the same draw type, starting at zero. The default type
  is a sprite. An optional `mesh` names a static `$asset/...` from the
  same presentation with at most 2,048 vertices, four sections and
  12,288 indices at the first level of detail. Each mesh instance costs
  one mesh unit. Set `simple_mesh` to true for a mesh with up to 16
  vertices, one section and 48 indices. Each instance then costs 3/8
  of a mesh unit, allowing a burst of 64. Alternatively set
  `ribbon` to true for a world-space trail without batches. Give it
  `spacing` or a rate of at least one particle per second.
- To replace images on a material, set `textures` to a list of 1–8
  entries in the installed material's texture order. For example,
  `[null,"$asset/mask"]` keeps the first image and changes the second
  on a material with two slots. Only 2D textures can be replaced.
- A [particle surface](../particle-surfaces.md) chooses a built-in effect
  on the emitter. With `surface`, supply its fixed number of `textures`
  regardless of how many slots the installed material has.
- A sprite can supply a `sheet` with `texture` set to a local 2D
  `$asset/...` in place of `textures`. Its installed material must use a single 2D image.
  To animate an atlas, set `columns` and `rows` to values in 1–32.
  Give `frames` as up to 512 zero-based frame numbers sampled at equal
  intervals across particle life. For example, use
  `{"texture":"$asset/puff","columns":2,"rows":2,"frames":[0,1,2,3]}`.
- `duration` is 0.02–10 seconds. An optional `delay` is 0–3 seconds.
  Supply `rate` in particles per second up to 128, up to 16 `batches`,
  or both. Order batches by `at` in seconds from zero. Leave at least one
  60 Hz tick between the last batch and the end of `duration`. Their
  combined `count` must stay within 64. Set a batch's optional `low` to
  draw a random count between `low` and `count`, inclusive. The budget
  always uses the larger value.
- `repeat` requires a component or timed cue with an end. A one-shot
  hit, death or rescue event must finish on its own. Set `local` for motion
  relative to the emitter. Choose `square` (default), `rectangle` or
  `velocity` for sprite `alignment`.
- `kill_on_deactivate` clears the emitter when its owner stops the
  effect. It defaults to `repeat`. `kill_on_completed` defaults to false.
- Set `delay_once` to skip the delay on later loops. `legacy_time`
  uses elapsed seconds modulo the loop duration for emitter time.
  `legacy_spawn` integrates new particles immediately. These three flags
  default to false. Sprite `sort` can be `depth`, `distance`, `oldest`
  or `newest`. Leave it out to keep the default particle order.
- A sprite or ribbon can use `spacing` for distance-based emission, with
  or without a time-based rate. For example,
  `{"unit":100,"count":1,"ignore_rate":true,"tolerance":0}` emits one
  particle per metre and stops the time-based rate while moving.
  `unit` is 1–8192 cm (default 50), `count` is 0.001–64 (default 1),
  and `tolerance` is 0–1024 units per tick (default 0.1). Without
  `ignore_rate`, `process_rate` controls the rate and defaults to true.
  Each emitter with `spacing` reserves 64 simultaneous particles.
  For ribbons, `spacing.source` can select an earlier sprite or mesh
  emitter by zero-based index to follow its particles with 1–4
  `trails`. Set `update_tangents` for continuous smoothing, and
  `tangent_scale` in 0–5 for subdivision on curves. `end_trail` and
  `end_on_loss` end the trail on deactivation and source loss, respectively.
- Supply `lifetime` (0.01–10 seconds), `size` (XYZ in cm), `color`
  (linear RGB) and `alpha`. Optional `position` and `velocity` use XYZ
  in cm and cm/s. `rotation` and `spin` use turns and turns/s, one
  component for sprites and three for meshes. Set `world_velocity` to
  use world axes for initial velocity. `camera_offset` uses cm.
  Set `camera_spawn_only` to false to update the offset during life.
  A mesh may also set `orientation` as a curve in roll, pitch and yaw
  degrees applied before spin, such as `{"values":[0,-90,0]}`.
- `team_alpha` maps the team parameter to initial opacity. Give two
  increasing inputs in 0–1 followed by two outputs in 0–512, for
  example `[0.25,0.75,1,0]`. Values beyond either endpoint clamp.
  Supply a single `alpha` value for the fallback input.
- `size_scale`, `color_scale` and `alpha_scale` multiply their respective
  values over normalized particle age. Up to four `parameters` supply
  dynamic scalar slots for the installed material. Each has a `curve`
  and optional flags `emitter_time` and `spawn_only`. Set `team` to use
  the component's team parameter with one constant fallback.

## Curves and attachments

A curve holds 1–128 samples as flat `values`. Use `hz` for the number
of intervals per unit of time (0–8192, positive for multiple samples).
The optional `start` sets the first sample time (−10 to 10).
A single value or XYZ triple stays constant. The optional `mode` is
`fixed` by default. For `uniform`, give two values or two vectors per sample
and the player chooses a value between them on each axis. For uniform
vectors only, `lock` values 1–4 share the random draw across XY, XZ,
YZ or XYZ. For `either`,
the player chooses one of the two values or vectors.

- Each `effects.shots` key must be a declared `@shot:N`. It takes the
  same `template`, `effect` and optional `parent` transform as `throw`.
- For a [sticky explosive](actors.md#sticky-explosives), set
  `effects.satchel` to 1–8 template names. Declare the actor in the
  simulation and give it a draw in `view.actors.@satchel`.
- Use `effects.status` for up to eight local buffs. Give the exact role
  with a simple name such as `@guard`. Numbered roles with a colon
  cannot use this binding. Each buff accepts 1–8 attachments. Give each
  a `template`, a `socket` name or `@capsule` for the fighter's center,
  and an optional XYZ `scale` with each factor in 0.0001–1000.
  The effect starts when the buff appears. Removing the buff stops
  the remaining particles.

## Motion and animation

Each emitter may have a `motion` object. All its fields are optional.

- Use `sphere` to spread the spawn positions. Give an XYZ `start` curve
  (±8192 cm), a scalar `radius` curve (0–8192 cm) and two XYZ arrays of
  booleans, `positive` and `negative`, to enable directions. Set `surface`
  for the outer shell. An optional scalar `velocity_scale` curve (±128)
  turns the offset into added velocity.
- `cylinder` takes the same fields, plus a scalar `height` curve
  (0–8192 cm) and `axis` (`x`, `y` or the default `z`). Its direction
  arrays default to all true. Set `radial` to false to include the
  height component in the added velocity.
- `cone` emits along a `direction` vector (components ±1, default +Z).
  Give scalar curves for `angle` (±1, where 0.25 is about 45 degrees)
  and `velocity` (±8192 cm/s). Set `world` inside `cone` for world axes.
- `attractor` draws particles toward an XYZ `position` curve (±8192 cm).
  Give scalar `range` (0–8192 cm) and `strength` (±32768) curves. Set
  `by_distance` to false to use time instead of distance for strength.
  Set `base` to retain velocity changes, `world` for world position.
  Optional direction arrays work like those in `cylinder`.
- `orbit` takes three channels, `offset` (±8192 cm), `rotation` (±256 turns)
  and `rate` (±256 turns/s). Give each an XYZ curve named `amount`. Each
  channel samples on `spawn` by default. Set `update` for sampling every
  tick and `emitter_time` for the emitter's clock.
- `size_life` sets size from the initial size each tick before applying
  `size_scale`. `spin_scale` multiplies mesh spin. Both take XYZ curves (±64).
- Give `acceleration` as an XYZ curve (±32768 cm/s²). Set `world` to use
  world axes. First `velocity_life` multiplies each velocity component
  by its XYZ curve (±64). Set `absolute` to replace velocity instead
  (±8192 cm/s). Acceleration follows, then the scalar `drag` curve (0–60)
  slows particles. With drag, multipliers must be nonnegative and their
  maximum times the highest drag must stay at or below 60.
- A sprite's `pivot` adds a pair of offsets (±32) in units of its width
  and height. Choose `positive_x`, `negative_x` or `rotate_x` for
  `axis_lock`, replacing `x` with `y` or `z` for other axes. Set `flip`
  to `random_u`, `random_uv` or `random_uv_independent` for random mirroring.
- For a material with a grid of frames, use `atlas` with `columns` and
  `rows` (1–32 each). Choose `method` of `linear` or `linear_blend` and
  give a scalar `index` curve over normalized age, starting the frame
  count at zero. The curve may end at the number of cells. For `random`
  or `random_blend`, omit `index`. Set `changes` to a nonzero value
  (1–255) to allow new random picks after each `time` interval (0–1
  of the particle's lifetime, default 1). Omit `sheet` when using `atlas`.
  A fixed atlas index supports up to 512 samples, the same as a sprite sheet.
  Set `before_shape` to true inside `atlas` to pick the frame before
  sampling a sphere or cylinder. This changes which random values each uses.
