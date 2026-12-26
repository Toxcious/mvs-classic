# Fighter presentation

Start with a working [full simulation package](fighter-format.md#full-simulation-packages).
Use these top-level settings in `fighter.toml` and place `presentation.json`
beside `simulation.json` and `samples.bin`. The names below are the defaults. Use
[`files.toml`](fighter-format.md#organizing-files) to keep them in separate folders.

```toml
simulation = 1
presentation = 1
```

Omit `presentation` to keep the simple Lab body. Once enabled, the document
needs a `model`. The loader reports errors in a declared presentation. Keep
the short form's `rig` setting out of this manifest. Changes to the assembled presentation
affect the visual digest and package revision. Changes to cue names or
timings in `simulation.json` also change the gameplay digest.

## Split presentation files

You can edit one event without opening a long list of effects or sounds. For example, take
the [sound example](#sound) below. Keep the rest of `presentation.json` intact and replace
the value of `audio` with this object.

```json
{
  "pkg_step": {"$include": "presentation/audio/step.json"}
}
```

Save the event in `presentation/audio/step.json`.

```json
{
  "sample": "tap", "variants": ["tap2"], "surfaces": {"rock": ["grit"]},
  "gain_percent": 80, "pitch_cents": 0, "pitch_variation": 40, "distance": 600
}
```

The `pkg_step` event still uses the same WAV files. Use [`files.toml`](fighter-format.md#organizing-files)
to relocate those recordings. To move a whole section such as `hud` or `effects`, put the section's
value in a JSON file and replace the value with its [include](fighter-format.md#split-json-files).
Paths always start at the folder containing `fighter.toml`.

## One body and one clip

This example shows the names for one material slot and one simulation clip.
Replace the example store path with the exact path of an imported surface
material. Supply your own GLB and add a mapping for **every** simulation clip.

```json
{
  "assets": [
    {"kind":"material","local":"cloth","source":"/Demo/Canvas.Canvas"}
  ],
  "library": {
    "glb":"runner.glb","mesh":"body","skeleton":"bones",
    "clips":{"rest":"Stand"},
    "textures":{"dye":{"index":0,"srgb":true}}
  },
  "model": {
    "default":"default",
    "meshes":{"Runner":"$asset/body"},
    "clips":{"Idle":"$asset/rest"},
    "skins":{"default":{"body":{"mesh":"Runner","materials":{
      "red":["$asset/cloth"],"blue":["$asset/cloth"],
      "local":["$asset/cloth"],"menu":["$asset/cloth"],"skinned":[true]
    }}}},
    "parameters":{"$asset/cloth":{"textures":{"ColorMap":"$asset/dye"}}}
  }
}
```

The GLB animation `Stand` is published as `rest`. The simulation asks for
`Idle`, which resolves to that clip. Texture index 0 must exist in the GLB
and `ColorMap` must be a 2D parameter of the chosen material. Remove both
`textures` and `parameters` to use the material unchanged.

### Sources

- [Assets](../crates/mvs-store/src/cosmetics.rs) reference entries already in
  the player's import. Use an exact `source` for each `kind`. Only materials
  can have several names for one source, for example to tint each team separately.
  Model references use `mesh`, `animation`, `material` and `texture`. Give each
  entry and library export a unique local name of up to 128 characters.
  Use letters A–Z or a–z, digits, underscores and hyphens. A slash separates
  nonempty name segments. Write `$asset/name` to use that entry.
- The optional [library](../crates/mvs-app/src/packages/rig/glb/exports.rs)
  loads binary glTF 2.0 files from the fighter folder. For a skinned model set
  `glb`, `mesh` and `skeleton` together. Export each animation once per
  playback mode and each texture index/color space pair once. Reuse its
  name in the model. Bake armature transforms, match inverse binds to the
  joint rest pose and use one
  embedded buffer, one mesh, one skin and static 8-bit PNG images.
  Export indexed triangles with positions, normals, joints and weights.
  Order named joints parent first. Export translation, rotation and scale
  channels with LINEAR sampling on one uniform time grid per animation,
  starting at zero. Each animation has a unique name, at most 3,601 keys
  per channel and a duration up to 60 seconds.
- Use `"clips":{"glow":"ChargedPose"}` and `"additive":["glow"]` to export
  the difference from the GLB rest pose in local space. Set `model.clips.ChargeLoop`
  to `$asset/glow` and `layers.charge_clip` in the simulation to `ChargeLoop`.
  Give the same take a second name to play it as an ordinary pose.
- Static props can use `"props":{"tool":"tool.glb"}` in the library, with or
  without a skinned model. Set `model.meshes.tool` to `$asset/tool` and give
  the actor draw one material per section. Each file has one mesh node with
  an identity transform, 1–64 indexed triangle sections, positions and normals.
  Tangents and the first UV set are optional. Omit skins, animations, morph
  targets, images and textures.
- Use [separate model sources](../crates/mvs-app/FIGHTER-SOURCES.md) for
  several rigs or to export one mesh, skeleton, clip or texture at a time.
  Add `"sources":{"coat":"coat.fasset"}` to `library` and refer to it as
  `$asset/coat`. These files can share a library with GLB files.

### Skins and materials

In the [model](../crates/mvs-view/src/skins/model.rs), `default` names a skin.
The other skin IDs must match the manifest's costume IDs exactly. Every skin
needs a skeletal `body`. Its optional `parts` map uses the same mesh and
material fields per tag. Declare shared parts on the default skin. The
`model.armor` map marks part tags `primary` or `receive`.

Fill all four material lists in mesh slot order. Give `skinned` one boolean
per slot for skin overrides during hit flashes. Optional `model.parameters`
entries can change existing `scalars`, four-component `vectors` and 2D
`textures` on a surface the model uses. Each block needs at least one change.
Use up to 64 scalars, 64 vectors and 32 textures per material. Numeric values
range from −65,535 to 65,535.

## Pose, equipment and actors

The optional [view](../crates/mvs-view/src/presentation.rs) follows the
simulation's poses and equipment. These are example members of the root object.
Add `Pebble` to `model.meshes` and `Grip` to `model.clips` before using them.

```json
{
  "view": {
    "hold":{"clip":"Grip","bone":"Arm","blend":0.12},
    "props":[{"tag":"pebble","draw":"Stone","bone":"Hand","right":{},"scale":[1,1,1]}],
    "actors":{"@throw":{"draw":"Stone","rotation":[0,0,45]}}
  }
}
```

- Add `"Stone":{"mesh":"Pebble","materials":["$asset/cloth"]}` inside
  `model.actors`. The optional `variants` map replaces material lists by
  `red`, `blue`, `local` or `menu`. Each list must cover every slot.
- `view.hold` blends a non-additive clip from a bone over 0–60 seconds.
  `view.head` takes up to 16 entries with `bone` and `factor`, optional
  `gated` and a three-number `moves` offset. Set `charge_glow` to enable
  the charge treatment. Edit existing virtual endpoints in `model.virtual_bones`
  with a `modify` or `constraint` record.
- Each of up to 32 props needs a static draw, a bone and a unique lowercase
  equipment tag from `motion.sub_meshes`. The right attachment accepts
  `socket_location`, `socket_rotation`, `location` and `rotation` triples.
  A left override uses `{"attachment":{},"flip":[1,-1,1]}`.
- For each `AnimNotify_SubMeshSpawn_C` match the `Mesh` name to a
  `model.actors` entry. The montage looks up that name directly.
- [Actor bindings](../crates/mvs-view/src/actors/package.rs) accept `@throw`,
  `@heavy`, `@burst`, `@wave`, `@pickup`, `@drop` and `@held`. Set `draw` and
  optionally `location`, `rotation`, `scale` and a non-additive `clip` for
  a skeletal mesh. Omitted roles can use effects alone. A shared item keeps
  its ordinary appearance without `@drop`. An `@held` override needs `@drop`.
- For a [local actor](fighter-format/actors.md), use its declared role
  `@shot:N`, `@body:N`, `@item:N` or `@satchel` in `view.actors`.
  A reflected shot keeps its creator's draw. A consumable `@item:N`
  uses its owner's `local`, `red` or `blue` material variant if supplied.
  For `@satchel`, `clip`
  loops in flight and `attached_clip` loops on attachment. Omit
  `rotation` for this role because the attachment fixes its orientation.
- Actor `location` uses XYZ offsets and `rotation` uses pitch, yaw and
  roll in degrees. Values range from −100,000 to 100,000. Give `scale`
  as three factors in 0.0001–1000.
- `rotation_space` defaults to `actor`. Use `world` for a fixed orientation
  such as a pickup that stays upright. Projectiles (`@shot:N`, `@throw`,
  `@heavy`, `@burst`) also accept `facing` to follow their left or right
  direction without pitching. The location offset always follows the
  actor. Omit `rotation_space` for `@satchel`.
- A projectile can leave its last visible pose behind for `linger_ticks`
  (1–90 ticks). Only the mesh stays. Its effects, collision and ownership
  end as usual. The match keeps the 16 most recent poses. Omit this
  field to hide the mesh on removal.
- Use `view.part_curves` for visibility driven by clip curves and
  `view.carried_part` for a [carried prop](fighter-format/capture.md#draw-carried-parts).

## Effects and feedback

Use an imported particle system's short name or define up to 32 local
sprite bursts in [effects](../crates/mvs-render/src/fx/package.rs).
[Particle systems](fighter-format/particles.md) combine sprites, ribbons
and static meshes and bind to projectile roles and active buffs.
This fragment uses the first sprite material of an installed system.

```json
{
  "effects": {
    "bursts":{"spark":{"material":"DustSprite","count":8,"lifetime":0.2,"size":4,
      "velocity":[0,0,40],"spread":12,"color":[1,0.5,0.2,1]}},
    "throw":{"template":"$spark","effect":{}}
  }
}
```

Use `$spark` in this block. For fighter ID `mod.demo.runner`, use
`$mod.demo.runner/spark` in timeline or actor cues. Each burst emits 1–64 sprites for
0.02–3 seconds at size 0.01–512 cm. Velocity and spread use cm/s.
Color is linear RGBA from 0 to 1. One-shot systems must end on their own.
For a looping `AnimNotify_PlayVFX_C`, supply `SocketName` and
`"KillOnNotifyEnd":true`. Timed particle states can also own a loop.

The `throw`, `heavy` and `burst` bindings take a template, an `effect`
transform and an optional `parent` transform. An empty transform keeps
zero location and rotation and unit scale. Other bindings include
`activation`, `pickup`, four `wave.stages`, `rage.eyes`, `rage.aura` and
`on_hit.applied` or `on_hit.removed` lists of up to eight template/socket pairs.

For a resource display that follows the fighter through changes of pose and
move, set `effects.indicators` to an array of up to four slots. Each slot names
a `socket` or bone, an optional `location` in cm and 1–32 ordered `choices`.
Each choice names a `template` and 1–8 [local conditions](fighter-format/status.md#local-statuses-and-conditions)
in `conditions`. The first choice whose conditions all hold owns the slot.
An empty list on the final choice makes it the fallback. Without a match
the slot is empty. A looping system runs until the choice changes or the
fighter disappears. A one-shot plays once on entry.

To override the active choice during a move, add `windows` to a slot.
It maps up to 32 montage names to 1–128 ordered, non-overlapping rows
with `start`, `end`, `template` and an optional playback `rate` from 0.1
to 1. The main montage clock selects a row from its start time in
seconds up to, but excluding, its end time. The ordinary choices
apply outside those intervals.

Set camera and pad feedback in the [simulation notifies](../crates/mvs-sim/src/package/full/settings.rs).
Choose a match `CameraShake` or a `ControllerRumble` preset. The optional
`Kill On Notify End` flag stops that effect. Use direct rumble for a single
pulse on a sequence or montage. Conditional rumble requires a montage.
It checks `Conditions` on entry, on each active tick and at the end.
The local player's vibration preference still applies.

## HUD and menus

In [hud](../crates/mvs-ui/src/hud/package.rs), `anchors` gives bottom and top
vertical offsets in mesh units, each from −4096 to 4096. `icons` maps up
to 64 ability icon names to package picture IDs. Use `portrait` or a
declared costume, perk or move icon. Supply `fighter.ID.png` for each
referenced picture, square RGB8 or RGBA8 up to 256 × 256 and 512 KiB.
`enraged` enables the shared text on buff recipients.
List any private timer slots in `internal_abilities` (distinct ability
indices 0 through 5) to skip their cooldown widgets and ready sounds.
The timers still run and other slots keep their indices.

The scoreboard uses the roster portrait unless you set `hud.portrait`
to a picture ID or `hud.portrait_material` to an existing HUD portrait
material. Choose one. To override that choice for individual costumes,
map costume IDs to picture IDs in `hud.skin_portraits`, for example
`"skin_portraits": {"red": "red_face"}`. Each player gets the portrait of
their own selected costume.

Set `meter` to a picture ID to show the bar. By default it reads
`parts.rage`. To drive it with [local conditions](fighter-format/status.md#local-statuses-and-conditions)
instead, supply `levels` and optionally `indicators`. This example needs a
marker named `@mark:0` in `status.markers` and works without `parts.rage`.

```json
{
  "hud": {
    "meter": "portrait",
    "levels": [{"conditions": ["@has:0"], "fraction": 1}],
    "indicators": [{"conditions": ["@lacks:0"], "icon": "portrait", "opacity": 0.4}]
  }
}
```

Each list accepts up to 32 rows. Each row needs 1–8 conditions of at most
128 bytes each. Only marker, visibility, equipment, last pickup and
`@hold_full` tests are available. The first row whose conditions all
pass wins independently in each list. `fraction` and `opacity` range
from 0 to 1. If no level matches, the bar is empty. If no indicator
matches, the meter picture appears at full opacity.

Each skin can name `preview_idle`, `homescreen_idle`, `intro`, `victory`
and `defeat` montages. Missing menu poses use the default skin's choices.
The preview falls back to the idle clip and the podium to the preview idle.
Optional `lighting` names a [menu.rigs](../crates/mvs-render/src/menuscene/package.rs)
entry with `mirror_when` set to `left` or `right` and up to seven
[lights](../crates/mvs-material/src/menuscene.rs). Every rig must be used.

## Sound

Use an imported fighter event (`sfx_`, `vo_` or `ui_`) or name a local
[audio](../crates/mvs-app/src/packages/rig/cues/events.rs) event with a
`pkg_` prefix. For instance, set `AkEvent` on an `Ak_SurfaceEffect_C` notify
to `pkg_step` and supply these recordings in the fighter folder.

```json
{
  "audio": {
    "pkg_step":{"sample":"tap","variants":["tap2"],"surfaces":{"rock":["grit"]},
      "gain_percent":80,"pitch_cents":0,"pitch_variation":40,"distance":600}
  }
}
```

This uses `presentation.tap.wav`, `presentation.tap2.wav` and
`presentation.grit.wav`. Numeric sample 0 uses `presentation.wav` and
1 uses `presentation.1.wav`. Use 48 kHz mono or stereo PCM16 WAV files,
up to fifteen seconds each for a full presentation. Keep sample names and event IDs to 96 letters,
digits, underscores or hyphens.

Use a single sample with variants for one sound selected at each post.
To play several sounds together, use a single event with a `layers` array
of two to four one-shot declarations. Each layer has its own variants,
surface selection and levels. For example, `{"layers":[{"sample":"tap"},{"sample":"ring"}]}`.
To preserve a timed event with no recording, use `{"silent":true}` alone.
It still participates in simulation selection and can stop a keyed loop.
To stop another declared event when this one posts, add
`"stop":{"event":"pkg_charge","fade_ms":30}` to the outer event.
The fade defaults to zero and accepts up to 5,000 ms. This affects all layers
of that event on the same emitter from the same fighter. A stop action
does not authorize an unpaired loop.

For an unkeyed effect that ends at a later event, give the effect
`"repeat_ms":1000` and declare that later event's `stop` action.
The same sample repeats until stopped or the time runs out, whichever comes
first. Use 1 to 15,000 ms on one effects sample with optional variants.
This limit counts time while playing, regardless of pitch. It does not
apply to dialogue, clip cues, layered events or continuous sounds.

Variants must be distinct. `avoid_repeat` defaults to true. Each surface
list needs at least one sample. Supported switches are `flesh`, `rock`,
`wood_thin`, `wood_thick`, `metal_solid` and `metal_grate`. Gain and
`chance_percent` default to 100 and range from 0 to 100. Keep pitch
including variation within ±1,200 cents. Distance is 0–65,535 game units,
with zero for unpositioned playback. Set `voice` to true for the voice mixer.
Line selection and the optional direct `voice.pain` event live in the simulation.

### Matching levels between samples

Choose `mix` to route a layer through the game's own effects and volume controls.
Use `fighter` or `impact` for sound effects. For a voice, set `voice` to true
and choose `dialogue`, `effort` or `announcer`. A mono recording on a named
route plays at constant power across the two speakers. A position can use
`spatial` set to `fighter`, `dialogue` or `close` in place of a numeric distance.

```json
{
  "sample":"step",
  "variants":["scuff"],
  "mix":"fighter",
  "spatial":"fighter",
  "levels":[
    {"sample":"step","gain_db":-3,"reverb_db":-6},
    {"sample":"scuff","gain_db":-8,"lpf":10,"reverb_db":-6}
  ]
}
```

Each entry in `levels` adjusts one of the layer's samples, including surface
choices. The same sample can have a different level in another event.
Choose `gain_db` from −96 to +12 dB on top of `gain_percent`.
`gain_variation_db` on the layer varies this by up to 12 dB in either direction.
Keep the upper end at or below +12 dB. `delay_ms` holds the start of the layer
for up to 5,000 ms. Optional per-sample `lpf` and `hpf` use the game's
0–100 filter controls. Set `reverb_db` from −96 to 0 dB to feed stage reverb.

- A level can include `"limit":{"group":1,"count":3}` to allow three sounds
  from group 1 on one emitter. Groups are numbered 0–255 and counts 1–32.
  Add `"keep_first":true` to discard incoming sounds when full. Otherwise
  the oldest sound stops. Add `"shared":true` to count all emitters of that
  player together. Each player keeps a separate budget.
- `envelope` on an effects level can supply up to six pairs of sample position
  and level in dB (−96 to +12). Positions increase in frames at 48 kHz.
  This drives the combat mixer's shared loudness control. It does not fade
  the recording itself.
- `send` on a `fighter`, `impact` or `effort` layer routes opponents through
  the secondary bus with `opponent`. Use `add_opponent` to keep the main
  signal too, or `both` for both buses on every player.
- `responses` can name up to five distinct game parameter curves. Choose
  `charge` for charged-hit gain and pitch, `landing` for landing intensity,
  `opponent` or `opponent_foley` for quieter remote sounds, `tutorial` or
  `polymorph` for the matching states, and `impact` or `duck` for the hit
  and meter curves. A curve follows the emitter's current parameter value.

### Costume sounds

Put `"costume_audio":{"winter":{"pkg_jump":"pkg_boot_jump"}}` beside `audio`
to change a costume's one-shot sounds. Use the costume ID and two events
declared in this presentation. A costume may also silence a native
`sfx_cha_` reference of this fighter with an explicitly silent event. Package loops,
stop actions and their targets cannot be swapped. Each player's costume
takes effect at the game's usual skin audio load time. Other players keep
their own sounds.

Only set `looping` on events with a paired stop, such as a continuous sound
notify, a charge notify's `Ak Charge Sound`, an actor's flight loop or
`SFX_Loop_Start`. Use `Ak_OneShotWithCondition_C` with `Condition` and
`AkEvent` for a single guarded sound.

## Check the package

Run [fighter-check](making-fighters.md#check-a-package) against the folder. It reads the package
sources without opening a store. Test every costume in the Lab with
your installed package, or set `MVS_LAB_FIGHTERS` to point the offline Lab at a
working folder. Use the launcher to test [online compatibility](making-fighters.md#playing-online).
Preparation resolves store paths and checks mesh slots, animation names,
materials and event bindings. The HUD and particle player check their own
resources when opened.

| Resource | Limit |
|---|---|
| Presentation JSON | 8 MiB of source, 2 MiB [after assembly](fighter-format.md#size-limits), unique keys |
| Imported aliases | 4,096 per package |
| Selected presentations combined | 512 MiB for imported aliases, compiled libraries and audio |
| GLB, `.fasset` and WAV files together | 512 MiB per package, including at most 128 MiB of audio and 3 MiB per WAV |
| Separate model sources | 2,048 files of up to 32 MiB each |
| GLB geometry | 256,000 vertices, 384,000 triangles, 1,024 joints, 1,024 sections, 32 MiB converted mesh |
| Static props | 32 files, 64 MiB total input and 64 MiB total converted, 2 MiB JSON per file |
| GLB exports | 512 clips and 1,024 textures up to 4,096 × 4,096 |
| Model | 512 meshes, 4,096 clips, 64 skins, 64 parts per skin, 512 actor draws |
| Model data | 256 MiB meshes, 384 MiB clips, 64 MiB materials, 512 MiB texture overrides |
| Material bindings | 1,024 slots per mesh, 32,768 slot references overall, 512 parameter blocks |
| Particle systems | 256 distinct references per package, 32 cues per animation in 1/60 s, 256 live package systems |
| WAV samples | 2,048 distinct slots, numbered 0–2,047 for a full presentation. GLB clip cues keep 255 slots, numbered 0–254 |
