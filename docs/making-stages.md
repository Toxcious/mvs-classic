# Making a stage

[Modding guide](mods.md) · [Format 1](../crates/mvs-stage/README.md#stage-packages) · [First map](#make-landing) · [Scene reference](stage-scenes.md) · [Tests](#run-a-trial) · [Play](#play-your-stage) · [Sharing](#share-one-stage)

You can build, test and package a stage with the installed game and a text editor. Your
stage lives in one folder. The small starter has a floor, starts, respawns, blast bounds and
bot waypoints. Add scenery, sound and moving parts as you need them.

## Make Landing

Open Windows PowerShell in the folder containing the launcher. These commands create a
working folder in your Documents and leave your installed mods alone. The `Out-Host` pipe
waits for the desktop program to finish. On Linux the program is `game/MVS Classic`.

```powershell
$Game = (Resolve-Path -LiteralPath '.\game\MVS Classic.exe').Path
$Work = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'My Stages'
$Map = Join-Path $Work 'Landing'
$Pictures = Join-Path $Work 'Pictures'
& $Game stage --help | Out-Host
& $Game stage new $Map --id yourname_landing --name 'Landing' | Out-Host
& $Game stage check $Map | Out-Host
& $Game stage preview $Map --view fly --tick 120 --overlay --out $Pictures | Out-Host
```

Open `Pictures\fly-120.png`. Edit the second number in the `loc` of `Player1` in
`layout.json` by 50 and save. Repeat the check and preview. The green cross moves, the
deck stays put, and the gameplay revision changes. Keep your work outside `data/mods`
until you're ready to install.

The commands print JSON. Read `ok` and `result`, or check `$LASTEXITCODE`. On failure,
`result.error` gives the reason. The preview, asset list and trial use the import you chose
in the launcher. Pass `--store <folder>` for another store or `--data <folder>` for
another profile. A check skips the import if none exists. Use `--source-only` to skip it
explicitly. Look at `result.pending` for what that check left untested. With an import,
`result.teams` lists compatible lobby splits. For example, `2v2v2` means three teams
of two and `ffa6` means six players in Free For All.

## Choose a starting point

```powershell
$Blank = Join-Path $Work 'My Stage'
$Bridge = Join-Path $Work 'My Bridge'
$Yard = Join-Path $Work 'Switchyard'
& $Game stage new $Blank --id yourname_stage --name 'My Stage' --example blank | Out-Host
& $Game stage new $Bridge --id yourname_bridge --example moonbridge | Out-Host
& $Game stage new $Yard --id yourname_switchyard --example switchyard | Out-Host
```

- **Landing** is the default. Only its manifest and layout are needed to play.
- **Blank** gives you a playable floor and a simple deck and sky in `scene.json`.
  Start here to make all the art and sound yourself. In `layout.json`, `"blank": true`
  clears the inherited scenery and ambience. Leave out `base`, `blocks` and `hide`.
  The game still uses your import for fighters, lighting and match defaults.
- **Moonbridge** gives you editable files for a separate stage, including the scene,
  effects, cameras and sound. You can rename your version and change it independently.
  The included map stays available.
- **Switchyard** has two moving lifts, a switch and a folding span. See how the
  same object name ties a box in the match to what players see and hear.
  The working folder includes the script source and its compiled module.

Each example includes a local `trial.json`. Every new map needs a fresh folder and ID.
Keep the same ID when updating a map you've already shared. Pick 1 to 64 lower-case
ASCII letters, digits, underscores or hyphens. Game names and some prefixes are
reserved. The folder itself can have a different name.

## The files

The minimal `stage.toml` is below. See the [manifest schema](../crates/mvs-stage/stage.schema.json)
for the complete list of fields. Use plain UTF-8. You can add `author` and
`page` with an HTTPS address. Keep each field on one line.

```toml
format = 1
id = "yourname_landing"
name = "Landing"
version = "1.0.0"
layout = "layout.json"
```

For a larger stage, append the lines that apply. Put the optional `[script]` table last.
A script requires a logic file.

```toml
scene = "scene.json"
audio = "audio.json"
logic = "logic.json"

[script]
api = 1
module = "stage.wasm"
```

Names in references start at the stage folder. Use `/` for subfolders and match the
case exactly. You can move a value in a JSON document into a separate file by replacing
it with `{"$include":"parts/deck.json"}`. Keep that object to one key. The referenced
file contains the complete value it replaces. You can nest references up to 12 levels.

| File | What to edit |
| --- | --- |
| [Layout](../crates/mvs-stage/src/layout.rs) | Base stage, pieces to hide or move, extra pieces, collision, starts, bounds, waypoints, item areas and match camera |
| [Scene](../crates/mvs-stage/src/scene.rs) | Meshes, materials, lights, animation, particles, weather and [preview cameras](../crates/mvs-stage/src/camera.rs) |
| [Sound](../crates/mvs-stage/src/audio.rs) | Music, ambient layers and one-shot cues |
| [Logic](stage-logic.md) | Named objects, triggers, paths, actions and script calls |
| [Script example](../crates/mvs-stage/src/logic/switchyard.wat) | The interactive example's decision-making |

The game checks the whole folder, including filenames. Keep it to 512 files and
128 MiB at most, with at most 64 MiB in one file. Individual formats have smaller limits.
Keep backups, pictures, source art, exports and ZIPs elsewhere. Plain `.md`, `.txt` and
`.wat` notes may stay beside your files. Links and paths outside the folder are rejected.

## Add scenery

The layout uses centimetres in `[depth, across, height]` order. Positive across points
to the left. The match plane is at depth zero. For a first scene in Landing, add
`scene = "scene.json"` to the manifest and save the following as `scene.json`.

```json
{
  "version": 1,
  "pbr": {
    "copper": {"baseColor": [0.85, 0.4, 0.21, 1], "metallic": 0.85, "roughness": 0.4}
  },
  "nodes": [
    {
      "id": "post",
      "material": "copper",
      "half": [50, 50, 180],
      "at": [-270, 1100, 180]
    }
  ],
  "lights": [
    {
      "at": [-180, 1100, 380],
      "color": [0.2, 1.8, 3.2],
      "radius": 460
    }
  ]
}
```

The post is 360 cm tall. `half` gives half of each dimension. To use your own model,
put `post.glb` next to `stage.toml` and replace `"half": [50, 50, 180]` with
`"mesh": "post.glb"`. Remove `"material": "copper",` to use the materials in the
GLB. See [exporting from Blender](stage-scenes.md#export-a-glb), [materials](stage-scenes.md#materials)
and [particles](stage-scenes.md#particles) for more examples.

The scene only changes what you see. In Blank the top of the deck lines up with
the top of `floor` in `layout.json`. If you widen the deck, update `floor.halfExtent`
to match. Use `solids` for extra walls or ledges. Check the fit with
[the preview overlay](#preview-a-save).

For scenery already on the player's machine, search the local import.

```powershell
$Index = & $Game stage assets 'm011' | ConvertFrom-Json
$Index.result.pieces | Where-Object { $_.movable } | Select-Object -First 8
$Index.result.meshes
$Index.result.materials
$Sounds = & $Game stage assets 'wind' | ConvertFrom-Json
$Sounds.result.loops
```

The index lists placements, material slots and parameters, floating and movable support,
mesh bounds, effects and blocks by stage. Keep the index local. For a borrowed piece choose a movable
instance, use the listed `stage` and `instance` in a layout piece, set `light` to
`"movable"` and give the copy a unique `name` and a `loc`. You can also give a scene
node a supported material path from the import. The game resolves references on each PC.

### Add music and sound

Add `audio = "audio.json"` to the manifest. Save a track you can share as
`audio/score.wav` in your stage folder. Use 48 kHz mono or stereo PCM16 WAV for
all local sounds. Save this as `audio.json` to loop the whole track at −4 dB.

```json
{
  "music": {"sample": "audio/score.wav", "gain": -4, "loop": true}
}
```

`gain` ranges from −96 to 0 dB and defaults to 0. Looping is on by default.
For a single play, set `loop` to `false` and omit both loop points. For a
one-second intro, add `"loop_start": 48000` to `music`. By default playback
loops at the end of the file. Add `"loop_end": 144000` to loop from second
one up to second three on a track at least that long. Count frames from zero,
even in stereo. The end frame is excluded. Use only one of `music` and
`music_map`, which selects a track from the local import.

You can also add `layers` for ambience and `cues` for one-shot sounds. For example,
this `audio.json` plays an imported wind loop and rings a bell from the stage folder.

```json
{
  "layers": [{"event": "amb_map_m011_bed_wind", "gain": -12}],
  "cues": [{"sample": "audio/bell.wav", "first_tick": 60}]
}
```

Choose imported event names from `stage assets`. Use one `event` or `sample` per
layer or cue. A cue needs a `signal` from stage logic or a `first_tick`. For a
positional sound give an `at` point. Add an `object` name to follow its displacement.
Allow up to 16 MiB per layer or cue and 64 MiB total for all WAV references,
including music. Each use of a file counts toward that total.

## Give objects behaviour

For an example without a script, add `logic = "logic.json"` to the manifest. The following
`logic.json` gives the centre of the floor a sensor that sends signal 1 when a player enters.

```json
{
  "objects": [{"name": "bell", "zone": [-150, 0, 150, 250]}],
  "rules": [
    {"when": "enter", "source": "bell", "actions": [{"kind": "signal", "value": 1}]}
  ]
}
```

Logic uses the match plane. X is the negative of the layout's across value, Y is the
layout height, and zones are `[left, bottom, right, top]`. Use ticks for durations.
You can bind an object to a zero-based `solid` or `platform` index. A repeating path's
`to` is an offset in centimetres, and `period` covers the trip out and back. Keep the
initial position in the layout. Put the object's name in a scene node's `object` field
to carry its motion over to the picture.

For a scripted example, open Switchyard's `stage.wat`. The sample reads hits on the switch,
warns with a signal, folds the span and checks for occupants before restoring it. The
hazards switch controls the sweep. The compiled `stage.wasm` is ready to run. To change
the script, compile your edited WAT to WebAssembly using your own compiler and replace
`stage.wasm`. The game checks the module's `mvs_stage_v1` imports and executes its
`tick` function in the restricted runtime. Installing a stage never runs a build command.

## Preview a save

```powershell
& $Game stage preview $Map --out $Pictures --view card | Out-Host
& $Game stage preview $Map --out $Pictures --view fly --tick 240 --overlay --watch 120 | Out-Host
& $Game stage preview $Yard --out $Pictures --view match --tick 480 --hazards --overlay | Out-Host
```

- **Card** and **fly** write a stage-select picture or one fly-through frame.
  One tick is 1/60 second. The default is tick 90. To check motion, add
  `--frames 120` to a fly preview for two seconds of consecutive PNGs starting
  at that tick. Use a separate output folder for each take. The limit is 600
  frames and this option runs without `--watch`.
- **Watch** works with any of the three views. The number after `--watch` is the editing
  time in seconds. Open the HTML file it prints, such as `Pictures\fly-240.html`, in a
  browser. Keep that tab beside your editor. Each valid save refreshes the picture.
  A bad save prints an error in PowerShell and leaves the previous picture intact.
- **Overlay** marks the authored boxes in cyan, platforms in gold, blast bounds in red,
  spawns in green, respawns in purple, waypoints and straight object paths in white,
  and sensors in orange. The inset shows the full blast region. Card and fly show
  initial positions. Match shows the current offsets and rotation of the moving boxes.
- **Match** runs an isolated bot match with a temporary profile. It writes
  `shot-480.png` in the last example. The tick counts from the beginning of the
  match including its countdown. The default is 300. The shot is muted.

## Run a trial

```powershell
& $Game stage trial $Yard --shape '1v1,2v2,4v4' --ticks 600 | Out-Host
& $Game stage trial $Yard --fighters 'steven,bugs' --ticks 600 | Out-Host
$Test = & $Game stage trial $Yard --script (Join-Path $Yard 'trial.json') | ConvertFrom-Json
$Test.result.cases | Select-Object shape,hazards,ticks,replayed_steps,signals
```

By default bots play 600 ticks of 1v1 with seed 7. Use `--fighters` to choose imported
roster keys in player order. The last choice fills any remaining seats. This option also
works for the match preview. Run `stage assets` for the list in `result.fighters`.

The test runs with hazards off and on.
Every 30 steps the trial copies the match and bot controllers, repeats the next steps
and compares the state hash and events on every tick. `replayed_steps` includes the
countdown. `ticks` counts playable ticks and stops early if the match ends. The report
includes phase changes, signals, stage events, hits and ring-outs. It retains the first
4,096 entries and reports the full count in `event_count`. The `signals` list holds up to
4,096 distinct signal numbers.

Use `--script` for a JSON input file. This example plays one character against a bot.

```json
{
  "seed": 7,
  "shape": "1v1",
  "fighters": ["steven", "bugs"],
  "ticks": 360,
  "inputs": [
    {"tick": 1, "player": 1, "keys": "right"},
    {"tick": 14, "player": 1, "keys": "jump right"},
    {"tick": 28, "player": 1, "keys": "attack"},
    {"tick": 31, "player": 1, "keys": ""}
  ]
}
```

Players and playable ticks count from 1. Every player named in `inputs` holds the
specified keys until their next entry. A blank string releases them. Other players
are bots. The keys are `left right up down jump attack special dodge item`.
Command-line values for `--shape`, `--fighters`, `--ticks` and `--seed` take precedence. Keep a test
to 36,000 ticks or fewer. Add `--watch 120` to rerun from the start on edits to the stage
or input script for the next two minutes. Each run uses a fresh process.

### Check a moving object

The `expect` array in Switchyard's `trial.json` tests the warning, rotation and return
of the span and checks the sweep in both hazard settings. All fields of a single check
must match on the same tick.

```json
{
  "expect": [
    {"hazards": true, "signal": 4, "object": "sweep", "active": true},
    {"hazards": false, "tick": 400, "object": "sweep", "active": false}
  ]
}
```

Omit `tick` to accept any playable tick. Omit `hazards` to require the observation in
both runs. You can check a `signal` or `phase` alone. With `object`, check any of
`active`, `x`, `y` or `centidegrees`. The two coordinates measure the offset from the
authored position in the match plane. The angle uses hundredths of a degree.

## Play your stage

Copy the folder containing `stage.toml` into `data/mods/` beside your other mods. For
Landing, the manifest should be at `data/mods/Landing/stage.toml`. In the launcher, open
**Mods** and choose **Stages**. Turn on Landing and press
**Play**. After editing your working copy, check it, replace the installed folder and
enable the new revision again.

If `stage check` lists `1v1` under `result.teams`, try the stage in the Lab. Pause and
open the stage selector. In Local Play or a custom game, choose a team split your stage
supports. Test each spawn, respawn and edge of the floor. Try the stage with hazards
both on and off if you've added them.

## Share one stage

```powershell
$Zip = Join-Path $Work 'Landing.zip'
& $Game stage pack $Map $Zip | Out-Host
```

Packing reads the current files, creates a ZIP of the referenced files, opens it with
the launcher's archive reader and compares every file against the checked stage.
An existing ZIP is never overwritten. Pick a new name for each build.

Share only original work and files you have permission to distribute. Leave imported
game assets on each player's own PC. Send everyone the same ZIP. They can drop it on
the launcher and enable the stage under **Mods** → **Stages**.

For an [online test](mods.md#playing-online), put the stage in your custom lobby's
rotation. The lobby skips it unless everyone playing has the same revision, including
scenery, sound and scripts. Select it alone to make sure your test uses that stage.
In Quick play, each player offers up to 64 eligible downloaded stages in stage ID order.
The draw can include your stage when everyone offers the same revision for that mode.

Keep the ZIP for each release if you plan to share [replays](mods.md#career-replays-and-highlights).
The game saves the exact stage locally for playback after an update. A replay file
sent to another player only identifies the stage it needs.
