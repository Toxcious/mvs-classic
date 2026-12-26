# Custom fighter source, format 2

Give each fighter a folder with a `fighter.toml`. A catalog can point at one fighter
or a folder containing several fighter folders. Each package stands alone. Remove
old JSON manifests and `requires` lists. See [the examples](../examples/lab-fighters).

An optional top-level `spot_dodge_frames = 40` sets the neutral ground dodge
montage length in 60 Hz frames (27 through 120). Omit it for the default
fighter's timing. This changes recovery before another dodge. Protection,
cancel windows, directional dodges and air dodges keep their usual timing.

Set `allow_from_spot_dodge = true` on an ordinary ground move to include
it in the spot dodge's cancel window. It still checks that move's input,
guards and costs. Script-only, branch-only, pickup and air moves cannot opt in.

A small fighter can keep everything in one file. This example lets another attack
input repeat the palm strike during recovery.

```toml
format = 2
id = "mod.demo.palm"
version = 1
name = "Palm"

[hit_properties.light]
damage = 4.25
base = 450
scaling = 80
launch = [1, 1]
pause = 4

[cancel_groups]
repeat = [{ target = "Palm" }]

[[moves]]
name = "Palm"
air = false
button = "attack"
direction = "neutral"
slot = "FullBody"
frames = "recovery.end"
windows = { startup = [0, 4], active = ["startup.end", "startup.end+4"], recovery = ["active.end", "active.end+18"] }
hits = [{ window = "active", properties = "light", spheres = [[75, 5, 42]] }]
cancels = [{ group = "repeat", window = "recovery" }]
```

To split the package, move `[[moves]]` and everything below it into
`moves/palm.toml`. Give each file a short name using letters A-Z or a-z, digits,
underscores and hyphens. The loader reads inline moves first, then files in
filename order. Declare `effects` and `air_specials` at most once each, in the main file
or a move file. The picker can read the header without loading the move files. The source
files together and the expanded move text each have a 1 MiB limit.

## Files of a package

For a first fighter, follow [Making a fighter](making-fighters.md). Start with
the short form. It uses TOML for the moves and can get poses from a GLB.
The [full simulation form](#full-simulation-packages) uses sampled animation
tracks and move tables instead. Package these forms separately.

| File | What it is |
| --- | --- |
| `fighter.toml` | Required. The header, state, guards and script settings. Can hold the moves too. |
| `moves/*.toml` | Optional. More `[[moves]]`, up to 512 files. |
| `fighter.glb` | The model, with `rig = true`. |
| `fighter.<costume id>.glb` | The model of a costume. |
| `fighter.portrait.png` | The picture in the picker, on the card and in the HUD. |
| `fighter.<icon>.png` | A costume, perk or move picture named by `icon`. |
| `fighter.<image>.png` | A sprite or HUD picture named by an effect cue. |
| `fighter.<sample>.wav` | A sound named by a sound cue. |
| `fighter.wasm` | The compiled script, with a `[script]` table. |

The portrait and the icons are square, static 8-bit RGB or RGBA PNGs up to 256 by
256 pixels and 512 KiB. [The model guide](../tools/fighter-assets/README.md) has the
rules for the GLB, the sprites and the sounds.

For full simulation, add `simulation.json` and `samples.bin`. The optional
[presentation](fighter-presentation.md) has its own files for art and audio.

A ZIP holds one fighter, with `fighter.toml` at its root or inside a single folder.
The launcher accepts up to 1 GiB both before and after unpacking, with up to 4,096
entries and 128 MiB per file. Individual asset formats have their own limits.
Each path may have up to four parts, each up to 140 characters. Use ASCII letters,
digits, `.`, `_`, `-` and spaces. Avoid reserved Windows names and links.

## Organizing files

By default the game looks for each file beside `fighter.toml`. To use subfolders, put a UTF-8
`files.toml` there too. Quote both sides of each line. The left side is the file name used by
the format. The right side is its location relative to the folder containing `fighter.toml`.
Only list files you actually moved. For a full simulation package you might use these entries.

```toml
"simulation.json" = "gameplay/simulation.json"
"samples.bin" = "gameplay/samples.bin"
"presentation.json" = "art/presentation.json"
"coat.fasset" = "models/winter/coat.fasset"
"presentation.tap.wav" = "audio/footsteps/tap.wav"
"fighter.portrait.png" = "icons/portrait.png"
```

Even when `presentation.json` is in `art/`, paths in the map start at the fighter root.
The sound is still named `tap` in the presentation and the library still refers to `coat.fasset`.
You can also map `fighter.wasm`, GLB files and any fighter PNG, WAV or FASSET.
Keep `fighter.toml` and `files.toml` at the root. Reserve `moves/` for the short form's move files.

- Use forward slashes and up to three directories plus the file name. A single outer ZIP folder
  containing the fighter does not count. Use the same case on disk and in the map.
- Keep the extension. Each name and destination must be unique even ignoring case.
  Map directly to a regular file. No drive names, absolute paths, links, `.` or `..` components.
- The map is limited to 1 MiB and 4,096 entries. The package limits above still apply.
  Every listed file must exist. Without an entry the game uses the original location.
- Moving files this way preserves the gameplay checksum when the files themselves stay identical.
  Reopen the Lab after changing the map. [Check your package](making-fighters.md#check-a-package)
  before sharing it.

## Split JSON files

For a [full simulation package](#full-simulation-packages), keep `simulation.json` as one document
or move individual values into their own JSON files. The same rule applies to
[`presentation.json`](fighter-presentation.md#split-presentation-files). The loader follows each
`$include` and puts the file's value in that exact spot before checking the document.

For example, this is the **value of `timeline`** in a simulation with a one-second clip named
`PackageBody`. The neutral ground attack selects the `Palm` montage. The example only plays
the clip. It has no hit events.

```json
{
  "normal_ground": [{
    "RequiredButtonInput": 0, "RequiredDirectionInput": 4,
    "AttackMontage": "Palm", "Conditions": [null], "AllowPreAttackRotation": false
  }],
  "normal_air": [], "special_ground": [], "special_air": [],
  "montages": {
    "Palm": {"$include": "gameplay/attacks/neutral.json"}
  },
  "branch_groups": {}, "sequences": {}
}
```

Save this complete value in `gameplay/attacks/neutral.json`. The parent already supplies the
key `Palm`. The `name` inside the montage must match it.

```json
{
  "name": "Palm", "length": 1, "blendIn": 0, "blendOut": 0.1, "autoBlendOut": true,
  "blendOutTriggerTime": -1, "rateScale": 1,
  "sections": [
    {"name": "Begin", "t": 0, "next": "Finish"},
    {"name": "Finish", "t": 0.5, "next": "None"}
  ],
  "slots": [{
    "slot": "FullBody",
    "segments": [{"anim": "PackageBody", "animType": "AnimSequence",
                  "start": 0, "a0": 1, "a1": 0, "rate": 1, "loops": 1}]
  }],
  "notifies": []
}
```

### Paths and order

- An include is an object with exactly one key, `$include`, and a string path.
  An included file holds one complete JSON value of the type expected at that spot.
  An array included in an array occupies one position. The loader never merges or sorts
  definitions or scans folders for them.
- Use the actual path from the folder containing `fighter.toml`, even inside another included file.
  You can put the first example in `gameplay/timeline.json` and replace the value of `timeline`
  with `{"$include":"gameplay/timeline.json"}`. The inner path stays `gameplay/attacks/neutral.json`.
- Use `.json` files, forward slashes and the [package path rules](#organizing-files). Leave `moves/`
  for short-form TOML. An include names its file directly, without a `files.toml` entry.
  A file cannot include itself, even through another file.
- The loader removes whitespace outside strings in both single-file and split documents.
  Splitting or reindenting alone leaves checksums unchanged. Keep object keys and array entries
  in the same order. Preserve string escapes and number spelling, including `1` versus `1.0`.

### Size limits

| Document | Source files together | Assembled JSON without extra whitespace |
| --- | --- | --- |
| `simulation.json` | 48 MiB | 12 MiB |
| `presentation.json` | 8 MiB | 2 MiB |

Before removing whitespace, each individual file is limited to 12 MiB for simulation or
2 MiB for presentation. Each array or object can have up to 32,768 entries.

Each document allows up to 1,024 includes. From the main document you can follow up to 12
includes in a chain. Each use of a file counts again toward the include count and source size.
Keep the assembled JSON within 48 levels of nesting. The [package limits](#files-of-a-package)
apply to the entire fighter, including its JSON files and assets.

## The header

These are top-level keys of `fighter.toml`. In TOML a plain key must come before the
first `[table]` or `[[table]]`, so keep them at the top. An unknown key is an error. Keep display names and descriptions on a single line without control characters.

| Key | Value |
| --- | --- |
| `format` | Required, always 2. |
| `id` | Required, up to 64 characters. `mod.` and at least two more parts split by dots, such as `mod.yourname.palm`. Each part starts with a lowercase letter, then lowercase letters, digits and `_`. Keep it for the life of the fighter. |
| `version` | Required, a whole number from 1. |
| `name` | Required, 1 to 24 characters, with no leading or trailing spaces. |
| `creator` | Your name, up to 128 bytes. |
| `page` | Where players get the fighter. Starts with `https://`, up to 200 bytes without whitespace. |
| `rig` | `true` when the package has a `fighter.glb`. |
| `state`, `guards` | See [State and guards](#state-and-guards). |
| `[[costumes]]` | `id`, `name` and an optional `icon`. |
| `[[perks]]` | `id`, `name`, `description` and an optional `icon`. Up to 64 signature perks. See [Fighter select](#fighter-select) for recommendations. The shared perks stay available. |
| `[[move_list]]` | Up to 64 entries with the same fields as a perk, for the Move List. The `id` is `Normal` or `Special`, then `Ground` or `Air`, then `Neutral`, `Side`, `Up` or `Down`, as in `SpecialAirDown`. An id starting with `Passives` adds a passive. |
| `[script]` | See [Script bindings](#script-bindings). |

Costume, perk, move list and icon IDs use letters, digits, `-` and `_`, up to 80 characters. A name is up to 100
bytes for a perk or move and 80 for a costume, a description up to 2,048.

In the short form, the following keys can sit in `fighter.toml` or in one of the move files.
Use `effects`, `air_specials` (a count or `"unlimited"`, 2 if left out), `intro_frames` and `taunt_frames`
(a list of up to four). `[[helpers]]` and `[[timelines]]` can sit in either.
`hit_properties` and `cancel_groups` go in `fighter.toml`.

### Stats

Optional top-level keys in the short form. Distances are in centimetres, speeds in centimetres per second.

| Key | Default | Meaning |
| --- | ---: | --- |
| `speed` | 700 | Walk speed |
| `crouch_ratio` | 0.5 | Crouched speed as a part of `speed` |
| `jump` | 1400 | Jump speed |
| `jumps` | 2 | Jumps before landing, 0 to 255 |
| `jump_height`, `double_jump_height`, `wall_jump_height` | 260, 240, 240 | Greatest height of each jump |
| `fast_fall` | 2400 | Fast fall speed |
| `terminal` | 1800 | Greatest normal fall speed |
| `throw_speed` | 1500 | Speed of a thrown item |
| `radius`, `half_height` | 40, 90 | The body's capsule. The half height includes the round end. |
| `crouched_half` | 60 | Half height while crouched, from `radius` to `half_height` |
| `inset` | 4 | How much smaller the inner capsule is, at most `radius - 1` |
| `spot_dodge_frames` | | Length of the neutral ground dodge, 27 to 120 |

## Moves

These tables describe the short form. A time is a frame number at 60 per second or a quoted time such as `"83.125ms"`. A
window `[4, 8]` covers frames 4 to 7. Positions are `[forward, up]` in centimetres from
the middle of the body and turn with the fighter. A number can have up to six digits
before the point and three after it.

| Field | Meaning |
| --- | --- |
| `name` | Required and unique. Letters, digits and `_`. A model's clip has the same name. |
| `button` | Required. `attack`, `special`, or `item` for a pickup. |
| `direction` | Required. `neutral`, `forward`, `back`, `up` or `down`. |
| `air` | Required. `true` in the air, `false` on the ground. |
| `slot` | Required. Always `"FullBody"`. |
| `frames` | Required. Length of the move, up to 65,535. |
| `windows` | Required. Named spans of time, `{}` for none. |
| `hits` | What the move strikes. See [Hits](#hits). |
| `actors` | Shots, bursts, waves and items. See [Actors](#actors). |
| `movement` | How the move carries the fighter. See [Movement](#movement). |
| `cancels`, `attack_windows` | See [Attack timing and follow-ups](#attack-timing-and-follow-ups). |
| `guards` | Up to 8 guards that must all pass to start the move. |
| `actions` | State changes by frame, as in `actions.8 = [...]`. See [Effects](#effects-and-actions). |
| `sections`, `jumps`, `hold` | See [Sections, loops and charge](#sections-loops-and-charge). |
| `cooldown`, `uses`, `cycle` | The name of a state of kind `cooldown`, `uses` or `counter`. The move checks it, then starts it at its `max`, takes one away or steps to the next value. |
| `needs_use`, `spend_use`, `refund_use`, `spend_on_end` | Air specials. The first two are on for a special in the air: it needs a use and pays it at the start. |
| `air_cooldown` | Ticks of the shared air attack cooldown to check and set. |
| `on_land`, `on_leave` | `"stop"` or `"continue"` when the fighter lands or leaves the ground. |
| `stop_on_solid_landing` | Stops an air move on solid ground but not on a pass-through platform. |
| `allow_air_control`, `allow_ground_control` | The player can steer during the move. |
| `both_sides` | A forward move also starts from back. |
| `script_only`, `branch_only` | Only a script, or only a cancel, starts the move. |
| `allow_from_spot_dodge` | A ground move that can cancel a spot dodge. |
| `teleport` | `{ at, range, travel_ms, offset }`. Travels to the nearest teammate in range. |
| `throw`, `held_throw`, `pickup` | The frame an item is released, its direction in thousandths, the frame an item is picked up. |
| `charge` | A window that builds the rage meter. |
| `points` | Named times sent to a script as `signal::POINT`. |
| `hurt_track` | One `[forward, up, radius, half_height]` body per frame. |
| `export` | 1 to 4, to [lend the move](../crates/mvs-script/README.md#lending-and-borrowing-moves). |

Give each move a hit, an actor, movement, a section, an action, a point, a charge, a teleport,
a throw or a pickup. A fighter can have 512 moves, 1,024 records in
one move and 8,192 in all. Windows, hits, actors, cancels and the like each count as a record.

### Hits

| Field | Meaning |
| --- | --- |
| `window` | Required. When the hit is active. |
| `spheres` | `[forward, up, radius]` each. |
| `capsules` | `[forward, up, forward, up, radius]` each. |
| `damage` | Required. |
| `base`, `scaling` | Required. The knockback, and how much it grows with the target's damage. |
| `launch` | Required. The direction `[forward, up]`. |
| `pause` | Required. Ticks both sides freeze. |
| `attacker_pause` | See [Hit pause](#hit-pause). |
| `reaction` | The hit reaction, 0 to 6. |
| `stun_mult`, `kbi_mult` | Scale the hitstun and the target's influence on the knockback. 1 if left out. |
| `mirror` | Launches away from the middle on both sides. |
| `ignore_hitstun` | The hit still lands while the attacker is in hitstun. |
| `on_hit` | `true` only after the move has hit, `false` only when it has not. |
| `track`, `scale_track` | One offset, or one size in percent, per frame. |
| `sphere_tracks`, `capsule_tracks` | One list of offsets for each shape. |
| `track_bone` | Follows a bone of the model's clip. |
| `vacuum` | `{ offset, duration_ms, strength }`. Pulls to a point. The strength is 0 to 1. |
| `sweet` | A second region with its own shapes and power. |
| `contact` | See [Effects on contact](#effects-on-contact). |
| `properties` | The name of shared `hit_properties`. |

A hit needs a sphere or a capsule. `damage`, `base` and `scaling` go from 0 to 65,535.

### Actors

An actor is anything a move makes that lives on its own. Put `[[moves.actors]]` below its move.
A fighter can have 32 alive at once.

| Field | Meaning |
| --- | --- |
| `at` | Required. When it appears. |
| `offset` | Required. `[forward, up]` from the socket. |
| `socket` | `root` (the default), `feet`, `hand` or `ally`, the nearest teammate. |
| `frames` | Required. How long it lives. |
| `radius` | Required. The size of its hit. |
| `delay` | Frames before it can hit. |
| `motion` | Required. See below. |
| `hit` | Required. `damage`, `base`, `scaling`, `launch` and `pause`. Optional `pause_ms` (with `pause = 0`), `dealer_pause`, `armor_pierce`, `line_of_sight`, `directional` and `reaction`. |
| `end` | What ends it: `hit`, `ground`, `wall`, `interruption` (the move is stopped) and `stock_loss`. Each is false if left out. |
| `when` | A guard. The actor does not appear when it fails. |
| `on_spawn` | State actions to run once it has appeared. |
| `owner_pause`, `mirror` | See [Hit pause](#hit-pause) and [Attack timing](#attack-timing-and-follow-ups). |
| `clank` | Other shots can destroy it. |
| `health` | Damage it takes before it breaks. |
| `reflectable` | It can be sent back. |
| `homing` | Pulls a shot toward the nearest opponent, in centimetres per second squared. |
| `rehit` | Ticks before it can hit the same target again. |
| `settle`, `ride`, `passive` | It comes to rest on the ground, it can be ridden, it does not hit. |
| `next` | Another actor that takes its place when it ends, up to 8 in a row. |
| `trigger` | A guard of the owner that ends it early. |
| `heal_ally` | Health given to a teammate it touches, up to 255. |
| `spend_rage` | Ends the rage when it appears. |
| `model` | The name of a prop in the model. |
| `pose_socket` | A socket of the model in place of `socket`. |
| `contact` | See [Effects on contact](#effects-on-contact). |

| `motion.kind` | Fields |
| --- | --- |
| `shot` | `velocity` and `gravity` (percent) are required. Optional `aim`, `gravity_delay_ms`, `max_speed`, `size_percent`, `capsule = [radius, half_height]`, `arm_on_move` and `curve`. |
| `wave` | `interval` and `stride`. Follows the ground and hits each step. |
| `burst` | None. Stays in place. |
| `attached` | `activate` and `detach` frames, optional `size_percent`. Follows the fighter. |
| `pulses` | `interval` and `stages`, optional `fallback`. Each stage is a list of `{ offset, radius, hit }`, with an optional `pull` and `contact`. |
| `item` | `speed_percent` (1 to 400), `gravity` (percent) and `bounce`. Held, thrown and picked up. |

`aim = { degrees = [-30, 55], neutral = 0, live = false }` lets the stick turn the shot.
With `live = true` it turns in flight. A `curve` is up to 32 keys of `{ age, speed_percent,
size_percent }`, with no gravity and no live aim.

### Movement

Each row of `movement` names a `window` and a `kind`. Two rows that set the same thing
cannot overlap.

| `kind` | Fields | What it does |
| --- | --- | --- |
| `move` | `distance`, `finish`, `aim` | Travels `[forward, up]` over the window. `finish = "stop"` ends the speed, `"keep"` (the default) keeps it. |
| `retain` | `distance`, `finish` | The same, only for a fighter already running. |
| `launch` | `velocity`, `add_x`, `add_y`, `on_hit`, `grounded` | Sets the speed once. |
| `clamp` | `min`, `max`, `allow_fast_fall`, `on_hit`, `grounded` | Limits the speed. A zero leaves that side free. |
| `gravity` | `scale` | Changes gravity. |
| `friction` | `multiplier` | Changes ground friction. |
| `control` | `value` | Changes air control. |
| `fly` | | Moves without falling. |
| `edge` | | Does not walk off a ledge. |
| `recover` | | The player can walk out of the move. |

### Sections, loops and charge

`sections` cut a move into named parts, `{ name, at }`, the first at 0. `repeat = true` loops
a part. `loop_ticks = 48` loops it for that long. `jumps` go to a part from inside a
window: `{ window, to }` with one of `guard`, `held`, `released` or `input`. `held` and
`released` take `attack`, `special`, `jump` or `dodge`. `input` takes a direction such as
`up` or `forward_up`. `once = true` checks a guard for one tick only.

`hold` charges a move while its button is down.

```toml
frames = 32
sections = [
    { name = "windup", at = 0 },
    { name = "brace", at = 4, loop_ticks = 48 },
    { name = "swing", at = 16 },
]
hold = { section = "brace", release = "swing", damage = 1.5, knockback = 1.25 }
windows = { strike = [18, 22] }
```

`damage` and `knockback` are the most a full charge multiplies by. Optional `ticks` sets the
time to full charge and `save` names a counter that stores it.
[Attack timing](#attack-timing-and-follow-ups) has `movement`, `aim` and `steering`.

## State and guards

A fighter can remember up to 16 values. `state` declares them.

```toml
state = [
    { name = "power", kind = "counter", initial = 0, min = 0, max = 100, reset = "match_start" },
    { name = "wait", kind = "cooldown", initial = 0, max = 90, reset = "stock_loss" },
]
guards = [{ name = "ready", kind = "compare", slot = "power", op = "ge", value = 60 }]
```

| `kind` | Holds |
| --- | --- |
| `counter` | A whole number from `min` to `max`, both required. |
| `meter`, `uses` | The same, with `min` 0 if left out. |
| `timer`, `cooldown` | Ticks left, counted down on their own. `on_end` runs actions at zero. |
| `flag` | `true` or `false`, with no `min` or `max`. |

`reset` is `stock_loss` or `match_start`. Meters, uses and running cooldowns show over the fighter without any
more work. A [HUD picture](../tools/fighter-assets/README.md#fighter-hud-and-costume-pictures) replaces that.

`guards` are named questions, up to 64. Moves, cancels, actors and actions refer to them by name.

| `kind` | Fields | True when |
| --- | --- | --- |
| `compare` | `slot`, `op`, `value` | The state compares. `op` is `eq`, `ne`, `lt`, `le`, `gt` or `ge`. |
| `perk` | `perk` | The player picked that perk of yours. |
| `grounded`, `holding_down` | | The fighter stands, the stick is down. |
| `charged` | | The move was released at full charge. |
| `charge_at_least` | `percent` | It was released at that much or more. |
| `equipped` | `tag` | An `equip` action added the tag. |
| `has_buff` | `class`, `exact` | The fighter has the buff. |
| `all`, `any` | `guards` | All, or any, of 1 to 8 guards are true. |
| `not` | `guard` | The guard is false. |

### Effects and actions

An action changes state. A list of up to 64 runs in order: at a frame of a move
(`actions.8 = [...]`), when a timer ends (`on_end`), when an actor appears (`on_spawn`) or at an
event of the `[effects]` table.

```toml
[effects]
hit_given = [{ op = "add", target = "power", value = 20 }]
```

The events are `start`, `stock_loss`, `respawn`, `hit_given`, `hit_taken`, `pickup`, `throw`,
`drop`, `rage` and `rage_end`. `quick_charge` in the same table is a list of guards that fill the
rage meter faster.

| `op` | Target | Also takes |
| --- | --- | --- |
| `set` | A counter, meter, uses or flag | `value` |
| `add` | A counter, meter or uses | `value`, which can be negative |
| `cycle` | A counter | |
| `pick` | A counter | `choices = [{ value, weight }]`, a random one |
| `start` | A timer or cooldown | `ticks` |
| `clear` | Any state | |
| `equip`, `consume` | An `equipped` guard | |
| `buff`, `remove` | A `has_buff` guard | |
| `perk` | A `has_buff` guard with `exact = true` | |

Any action can have `when`, a guard to check first. `hit_given`, `hit_taken`, `on_end` and
`on_spawn` take state actions only. A fighter can give itself only the shared passive buffs. The
loader names a class it refuses.

### Effects on contact

A `contact` row on a hit or an actor puts an effect on whoever it touches. Up to 16 rows.

```toml
contact = [{ class = "fire", stacks = 1, duration_ms = 2000 }]
```

`class` is `fire`, `ice`, `electric`, `confetti` or one of the shared classes
`Buff_Weakened_C`, `Buff_SlowDown_C`, `Buff_SupermanSlow_C`, `Buff_Slow_40_Percent_C`,
`Buff_Slow_70_Percent_C` and `Buff_HealOverTime_C`. `stacks` is 0 to 255, `duration_ms` 0 to
65,535. A slow needs a duration. Healing is for a teammate and needs `heal_interval_amount` on an actor.

For a speed of your own add `speed_percent`, 1 to 200, with a `class` name you choose, one stack and
a duration.

## Short form GLB controls

For a short fighter with `rig = true`, put [material controls](../crates/mvs-app/src/packages/rig/glb/material/controls.rs)
in each GLB material's `extras.mvsMaterial`. Use `mask` and `orm` for texture
indices, `colour` and `glowColour` for RGB triples. A normal texture needs
tangents. Animate `emissive`, `glow`, `brightness`, `desaturation`, `hue`
or `normalStrength` with `tracks`. For example, a track on a 13-frame clip
can read `{"clip":"Palm","parameter":"glow","keys":[[0,0],[4,2],[12,0]]}`.
Use one track per clip and parameter, up to 128 tracks per material and
256 keys per track in increasing frame order.

Put named [sound events](fighter-presentation.md#sound) in the `idle`
animation's `extras.audio_events`. A named sample such as `tap` reads
`fighter.tap.wav` in this form. Use the animation's `extras.sounds` list
for cues timed to a clip.

## Fighter select

The optional top-level `recommended` list controls Auto Equip. The first
slot takes an ID from this fighter's `perks` list. The next three take
distinct general perk IDs from the imported menu. Omit trailing slots or
write `""` for an empty slot. An unavailable general perk leaves its slot
empty. Set `recommended = []` for an empty loadout. Omitting the field
selects the first signature and the first perk in each general category.

```toml
recommended = ["Boost", "", "", ""]
perks = [{ id = "Boost", name = "Boost", description = "" }]
```

The optional `roster` table in `fighter.toml` describes the fighter on the
selection screen. It has no effect on a match.

```toml
[roster]
class = "Tank"
type = "Hybrid"
property = "Sample"
difficulty = "Medium"
experimental = false
background = [0.2, 0.3, 0.4, 1.0]
```

`class` looks up a class label and icon in the player's imported menu.
An absent or unknown class hides the class line. Use up to 80 ASCII letters,
digits, underscores or hyphens. `type` and `property` are single-line labels of
up to 40 characters each. Use `Low` for the beginner badge, `High` for expert
or `Medium` (the default) for neither. `experimental` shows an experimental
badge when true. The background colour uses linear red, green, blue and
alpha from 0 to 1.

## Menu pictures

The roster uses `fighter.portrait.png`. Each skin can have its own picker
`icon`, inventory `thumb` and `local_play_portrait` for the ready slot.
Put these fields on the costume row or in `default_skin` in `fighter.toml`.
An optional `rarity` on either sets the costume picker's colour stripe. Choose `"None"` (default),
`"Common"`, `"Rare"`, `"Epic"` or `"Legendary"`. This has no effect on access to the costume.

```toml
default_skin = { icon = "face", thumb = "full" }
costumes = [
    { id = "red", name = "Red", icon = "red_face", thumb = "red_full", local_play_portrait = "red_card" }
]
```

`red_face` reads `fighter.red_face.png` beside the manifest. Use up to
80 letters (A–Z or a–z), digits, underscores or hyphens. Each image is
a static square RGB8 or RGBA8 PNG up to 256 × 256 pixels and 512 KiB.
Missing thumbnails and ready portraits use that skin's icon. Missing
icons use the roster portrait. Use `portrait` to choose it explicitly.
Perks fall back to the roster portrait. Move rows leave out the image
when no icon is supplied or the image is missing.

Use up to 63 alternate costume IDs. Each must be unique and `default`
is reserved. Perk IDs must also be unique. A fighter can reference
256 distinct menu pictures including `portrait`. Shared names count
once. Allow up to 16 MiB of decoded pictures per fighter including HUD
images, and 512 MiB of decoded menu pictures across installed fighters.
The menu loads roster portraits first and warns if optional pictures do not fit.

## Full simulation packages

Use this form for a fighter with sampled poses, ordered attack tables and
montage sections. The short form above still uses a capsule when it has no
animated hurt shapes. The two forms compile to the same match tables.

```toml
format = 2
id = "mod.demo.runner"
version = 1
name = "Runner"
simulation = 1
```

Place `simulation.json` and `samples.bin` beside this manifest or [map their locations](#organizing-files). The header alone
is incomplete. Keep the creator, page, costume, move list and perk descriptions
in the manifest. You can also add a [script](#script-bindings). Leave out
the moves folder, short moves, profile, top-level `state` and `guards`.

The [gameplay checksum](making-fighters.md#playing-online) and package revision include the
[assembled JSON](#split-json-files), the bytes of `samples.bin` and, when declared, `fighter.wasm`.
They also include the script settings and binding order. Editing the script alone leaves
the visual checksum unchanged.

To supply the fighter's model, costumes, menu poses, effects, HUD and sounds,
add `presentation = 1` to this header. See [Fighter presentation](fighter-presentation.md)
for the files, examples and checks. Omit it while testing moves with the Lab body.

The [simulation compiler](../crates/mvs-sim/src/package/full.rs) reads one
JSON object up to 12 MiB after assembly. Its required sections are listed below. The Rust
types linked here give the field names, defaults and bounds for version 1.
The compiler rejects repeated object keys and checks references before play.
Keep the simulation within 1,500,000 JSON values, counting arrays and
objects themselves. Each array or object can have up to 32,768 entries.
The deepest value can be 48 levels down, counting the root as level one.

- [geometry](../crates/mvs-sim/src/package/full/geometry.rs) lists shapes and
  clips in sample order. A clip has a name, frame count, length in seconds,
  rate, root motion flag and optional step flag. The compiler derives the
  offsets and checks the exact file length.
- [motion](../crates/mvs-sim/src/package/full/motion.rs) sets movement, body
  dimensions, navigation clips and timing, transitions, abilities and equipment.
  Set an ability's `Cooldown` to -1 to lock it on use without a timer.
  Completion, an alternate timer or a respawn refresh can release the slot.
  Keep `CountCooldown` and `AlternateCooldowns` nonnegative.
  A shot can start a timer on its creator's ability when the shot leaves
  play. In the shot's settings give `TriggerAbilityIndex` and the zero-based
  `EndCooldown` index into that ability's `AlternateCooldowns`. Set
  `TriggerAbilityOnSpawnIndex` to false if another event locks the ability.
  Reflection keeps the original creator's timer. Match resets skip it.
  Leave `nav_sets` empty. [Slot graphs and alternate sets](fighter-format/slots.md)
  explains how to select between two sets from submesh visibility.
  [graph](../crates/mvs-sim/src/package/full/graph.rs) sets slot holds, carried
  poses, taunts and attachment points. The shared player samples and blends
  the resulting poses in the match.
- [timeline](../crates/mvs-sim/src/package/full/timeline.rs) holds
  `normal_ground`, `normal_air`, `special_ground`, `special_air`, `montages`,
  `sequences`, `branch_groups` and optional `end_labels`. Array order and
  null condition positions matter. Declare a terminal section label only for
  an intentional stop. Each [notify](../crates/mvs-sim/src/package/full/settings.rs)
  has a checked kind and settings. Use a montage for states such as
  `AnimNotify_BlockFastFall_C` that movement polls. Set `HitNoWallSlideCD`
  between 0 and 600 seconds. Equip requires a declared `MeshTag` and
  `RandomWeight` of 1. `EquipAtStart` selects equip or remove.
  Read [window and section rules](#windows-and-sections) before adding
  section jumps, large timelines or multiple friction modifiers.
- [voice](../crates/mvs-sim/src/package/full/voice.rs) carries tags, ordered
  choices, durations and cooldown event names. Silent choices still occupy
  a row and take part in random selection. The match uses the same random
  stream for later pose selection. No audio files are read here.
- [parts](../crates/mvs-sim/src/package/full/parts.rs) configures the shared
  components, including reflection, charge and ally travel. Optional
  `bounce_multiplier` (0–16, default 1) scales impact speed before surface
  modifiers and combines with movement buffs.
  To keep charge across windows, set `hold_charge` to a list of 1–8 full
  charge times in seconds (0.001–600 each). In a montage window, give
  `AnimNotify_HoldChargeSet_C` a zero-based `ChargeNumber` from this list.
  The component shares one timer across the slots. By default the window
  banks the time held. Add `"Spend":{"Damage":1.5,"KnockBack":1.2}` to spend
  that slot at the start of the window. Both multipliers are required,
  each from 0 to 1,000,000. A half-full slot in this example gives 1.25
  damage and 1.1 knockback multipliers. Spending consumes the slot even
  when the current attack already has equal or greater charge. In that
  case the attack keeps its existing multipliers.
- [objects](../crates/mvs-sim/src/package/full/objects.rs) declares the bodies
  for [actions](../crates/mvs-sim/src/package/full/actions.rs). Choose local
  roles `@throw`, `@heavy`, `@wave`, `@burst` and `@pickup`. The match retains
  the creator's definition and size modifier across reflection. A reflected
  shot uses a slot of its new owner. A full budget blocks the transfer.
  Drops count against their spawner. Projectiles must name an existing
  socket when they use one. Attached throws and bursts need a socket
  and cannot reflect. A wave needs `Root`, a pickup uses the owner position, and
  neither can attach or reflect. Set `MaxLifetime` for throws and bursts.
  A non-reflectable burst can omit it when an unconditional direct spawn
  sets `DestroyAllActorsOnNotifyEnd` and skips aiming.
  For an independent body or a steerable shot, use a
  [scripted role](fighter-format/actors.md) and its
  [movement, contact and attachment settings](fighter-format/components.md).
  Use `decisions` to let scripts choose responses or to configure behavior
  without a script. You can also declare a [sticky explosive](fighter-format/actors.md#sticky-explosives)
  in `objects.bodies` and [pickup items](fighter-format/actors.md#pickup-items)
  in the top-level `items` list.
- [status](../crates/mvs-sim/src/package/full/status.rs) declares shared
  buffs, a size modifier, a transferable effect, a charge marker and a
  one-shot damage threshold. Advertised perk IDs must exist in this
  package. A threshold perk requires `parts.rage`. Declare shared classes
  used by nested grants too. An `@on_hit` grant inherits
  `status.on_hit.duration` unless the notify supplies `BuffDuration`.
  Target either self or all allies. Ally grants require a positive duration
  and cannot use a condition or removal at notify end. Nearby player
  grants require `BuffAlly` and a positive `BuffDuration`.
  A body with `grant_status` uses the package's `status.follow` bonus.
  By default one such body from the package can ride a given ally at a
  time. Another sender must also wait for any lingering bonus to end.
  Set `status.follow.shared_grant` to `true` to let multiple bodies ride
  that ally and share one hit counter. Picking up or releasing any of
  them removes the shared bonus. The speed bonus keeps its own timer.
  This choice applies to every granting body in the package. Other
  packages keep separate hit counters.
  See [status settings and perks](fighter-format/status.md) for personal
  markers, timed effects, charged protection and rescue actions.
- [hooks](../crates/mvs-sim/src/package/full/hooks.rs) configures start,
  reset, equipment, charge and spawn actions. Conditions can check equipment,
  hidden parts and the charge marker with `@equipped`, `@hidden` and
  `@accelerated`. Local roles select shared handlers. A package cannot name
  another fighter's private actor, buff or condition.
- Optional [travel](#travel-and-landing) controls air speed and guards
  moves near the blast box. Optional [capture](fighter-format/capture.md)
  lets melee attacks hold, carry and throw other fighters.

Write `samples.bin` as little-endian 32-bit floats. [Shape and bone samples](fighter-format/geometry.md)
describes the frame layout, optional skeleton and final socket axis block.
The file limit is 112 MiB. The selected fighters together may use up to
128 MiB of tracks, including any moves linked when the match starts.

The developer check in [mvs-sim-trace](../crates/mvs-sim-trace/tests/package_parity.rs)
requires the `package-parity` feature, a local import and a recording. It
generates input in a temporary directory, reads it through the author loader
and removes it. Supply your own authored data for a package.

### Windows and sections

A fighter montage has 1–256 sections starting at time zero. Sort notifies
by start time. A sequence queue allows 2,047 events. A montage allows
4,095. Count each instant once and each state for its whole duration
when checking a span of animation time.

| Events in the list | Rules for each span |
| --- | --- |
| 1–2,047 | Up to 256 events in any 100 ms, or one step at `rateScale` if longer |
| 2,048–4,095 | Montage only, `Queued` only, `rateScale` up to 2, at most 128 events in any 100 ms |

In a long montage, two events with `HitBoxTags` cannot occupy indices
exactly 2,048 apart. Their contact histories would share a key.

For each span, allow up to 64 branch windows. Together they
may follow 1,024 group links and collect 1,024 rows before exclusions.
Count group rows once per window that reaches the group, even through
nested links. Allow up to 4,096 condition slots and exclusion checks
combined, counting each exclusion against every row in that window.
Section links can bring distant windows together. The check includes
a full interval on either side of a jump, counting each window once.
Limit `UniqueId` and `DisplayName` to 512 bytes each without control characters.

A `Queued` state named `AnimNotify_BranchWindow_C` with zero duration
opens for the step crossing its start. To jump once when a window starts,
use `AnimNotify_ConditionSectionJumpSingleCheck_C` with `Conditions`.
To check stick input throughout a window, use `AnimNotify_InputSectionJump_C`.
Both take `JumpToSection`. The input version needs a nonempty
`InputeDirection` array with up to ten entries. Use 0 up, 1 down, 2 forward,
3 back, 4 neutral, 6 forward up, 7 forward down, 8 back up or 9 back down.
Forward and back follow facing. Value 5 is reserved.

`AnimNotify_SetGroundFriction_C` takes `Friction Mult` from 0 to 16 and
an optional `Modify Name`. Across all fighter montages use up to 64 names,
including `None` for omission. At most eight names may have a factor
above 1. Distinct names multiply together. A repeated name replaces its
factor and either window's end removes it.

Both montages and sequences support `AnimNotify_ApplyBuff_C` and
`AnimNotify_SetSubmeshVisibility_C`. For visibility name a declared
`SubmeshTag` and set `Visible` and `ReverseAtNotifyEnd`.

Hit tags must select a combat shape. Extra tags can cover other poses.
With `use_2d`, `Hand` looks up `Hand2D` only. Exact `FullBody` keeps its
plain name. Shape lookup ignores case after this choice. KnockBack shapes
serve world traces. A single `FullBody` entry can activate just such a
trace when it selects a round KnockBack body. A reflect-only 2D hit
frame can pair that trace with declared plain reflection shapes.
Missing 2D shapes still contribute no attack box.

### Travel and landing

The optional top-level `travel` object in a full simulation sets `air_speed` (0.01 to 8, default 1), a multiplier
on the fighter's horizontal air acceleration and speed cap. To stop a move near the blast box, pair `guarded`
(up to 32 distinct local montage keys) with `blast_margin` (0 to 65535 units). The guard stops the fighter's
velocity and moves the fighter back inside that margin while one of those montages is active. The optional
`hide_while_invulnerable` flag hides the fighter only during invulnerability on a guarded move.

These queued fighter montage notifies work with or without the top-level object. All are windows, with an instant form
also available for `@clamp`. Put the fields in the notify's `p` object. Boolean flags default to false.

| Class | Fields and effect |
|---|---|
| `@travel` | `Speed` is a signed ground speed along the facing at the start, nonzero and at most 65535 in magnitude. The move compensates for ground braking up to three times that speed, pauses during hit pause, and stops on hitstun or at a ledge. `Stop` drops pending movement pushes and stops horizontal motion on the floor when the window closes outside hitstun. |
| `@gravity` | `Scale` multiplies normal airborne gravity by 0 to 16. `Falling` limits the multiplier to descent. Optionally set `MaxFallSpeed` (0 to 65535) or `Still` to hold both velocity components at zero. Choose only one. These velocity controls spare hitstun. A shared gravity modifier takes precedence. |
| `@clamp` | Supply `MaxX`, `MaxY` or both (0 to 65535) to limit the magnitude of the corresponding velocity component outside hitstun. |
| `@through_hit` | Empty fields. The fighter keeps moving through hits it deals. The victim's pause is unchanged. |
| `@on_land` | `Montage` names a local attack to start once on the floor during the window, including a landing that closes it. A landing target cannot contain another `@on_land`. |

Use one window of each kind at a time. A new window replaces the previous setting and closing either ends the
control. For gravity, only the matching end releases it, so adjacent gravity windows can change scale without
a gap. Respawning clears open controls.

## Reusing parts

Return to [Palm](#custom-fighter-source-format-2) for the short form example used here.

* Supply a local field such as `damage = 5` to override a shared hit property.
  Use up to six digits before the decimal point and three after.
* A group inserts its cancels in order. A local `window` applies to every entry.
  Groups cannot include other groups.
* Moving the end of startup above shifts both later windows and the move length.
  A window takes two frame numbers or two times like `"83.125ms"`. Reference its
  `.start` or `.end` with an optional offset in the same units, such as
  `"active.start-1"` or `"active.start+10ms"`. Frame counts such as `frames`
  need a frame boundary. Cycles are errors.

## Strike shapes

A hit region accepts spheres, capsules or both. For example,
`capsules = [[20, 10, 140, 50, 12]]` sweeps a radius of 12 cm along
the segment from (20, 10) to (140, 50). Coordinates are local forward
and up in cm. Facing mirrors both endpoints. All shapes in a region
share its hit window and contact history. A move file allows up to
1,024 strike shapes across all regions.

Use `track` to translate the whole region. For independent motion use
`capsule_tracks` instead, one list per capsule, with one
`[start_forward, start_up, end_forward, end_up]` offset per frame.
It can coexist with `sphere_tracks`. The region's `scale_track` scales
the radii. These fields describe melee hits. Spawned actors keep their
own collision rules.

## First contact of a shot

A shot normally tests its hitbox at creation. Set `arm_on_move = true`
inside `motion = { kind = "shot", ... }` to skip that first overlap.
The shot still spawns on schedule and keeps its original owner and cast.
Its hitbox can first activate in the projectile movement pass, after both
fighters have advanced their attacks. This allows a same-tick trade,
even at point-blank range. A fast shot may move clear of the target
before contact. A positive `delay` still takes precedence, and a shot
with `end.interruption = true` can expire before it arms.

## Hit pause

A strike with `pause = 8, attacker_pause = 3` freezes its target for eight
ticks and the attacker for three before damage scaling. Each tick is 1/60 s.
Omit `attacker_pause` to use `pause` for both. Zero gives that side no new
pause. A sweet spot can set its own pair. The attacker's animation and
buffered follow-ups use the attacker's clock.

For a spawned attack set `owner_pause` on the actor, beside `hit`. This applies
to the current owner on contact. By default an attached actor shares its
pause with the owner and a free shot leaves its owner moving. The hit's
`dealer_pause` still controls whether the actor itself pauses.

## Attack timing and follow-ups

A move normally locks actions for its entire clip. Use `attack_windows` to
end the lock early or grant control for only part of the animation. These
rows replace the default lock. The following fields inside a move let the
player turn during startup and cancel the remaining animation after frame 7.

```toml
windows = { startup = [0, 4], busy = [0, 8], recovery = [8, 26] }
attack_windows = [
    { window = "startup", allow_rotation_change = true },
    { window = "busy" },
]
cancels = [
    { window = "recovery", target = "Palm", immediate = true, from_air = false },
    { window = "recovery", target = "@jump", immediate = true },
]
```

The lock lasts while any active row requests it. Set `lock = false` on a
row to grant control without adding a lock. Other permissions are
`allow_air_control`, `allow_ground_control` and `allow_wall_sliding`.
The move's own air and ground controls apply to all its windows.

Cancels normally buffer until the window closes. Set `immediate = true`
to act on the press. Attack targets can require an airborne player with
`from_air = true` or a grounded one with `false`. A branch-only target
defaults to its own air or ground state. Other targets default to either.
Adjacent choices with the same window, guards, hit check and immediate
setting share one input decision. Higher `priority` wins among valid attack
targets, with file order breaking ties. The default priority is 1.

A `movement` row of kind `launch` or `clamp` can test `on_hit` and
`grounded` when its window starts. One hit and one miss may share a
window. For example, an air attack can bounce on a hit but brake on a miss.

```toml
movement = [
    { kind = "launch", window = "bounce", on_hit = true, velocity = [0, 900], add_x = true },
    { kind = "clamp", window = "bounce", on_hit = false, min = [-500, -400], max = [500, 0] },
]
```

By default a launch replaces both speed components. `add_x` adds the
horizontal impulse to existing speed and `add_y` does the same vertically.
With `allow_fast_fall = true`, holding down bypasses a clamp.

An actor can set `mirror = true` alongside `hit` to mirror horizontal
knockback across its center. Use it for a burst that sends targets on
opposite sides in opposite directions. It defaults to false.

Set `hold.movement = 3` to triple the distance of a `kind = "move"`
command at full charge. The scale interpolates from one to the specified
maximum. It defaults to one and accepts values from 1 through 1,000,000.
It does not change launch velocity.

For a move with a charge hold, set `hold.aim = "angle"` to store the aim
in a counter spanning -180 to 180 degrees. Add `hold.steering = [22, 55]`
for 22 steps in each direction up to 55 degrees. A neutral stick keeps
the last angle.

## Script bindings

For either form, put `fighter.wasm` (up to 1 MiB) beside `fighter.toml`.
Add this table to the manifest for a script that uses two attacks.

```toml
[script]
abi = 1
words = ["charge"]
reset = "stock"
moves = ["Tap", "Burst"]
```

In a **full simulation**, list only the attacks the script needs. Omit
`moves` if it needs none. Each name must match the exact `AttackMontage`
of one local row across the four attack tables in `timeline`. Use up to
512 distinct names. The loader rejects dodges and montages shared by
multiple rows. The list sets zero-based move indices for requests and
start/end signals. It leaves normal input order intact. Requests still
check air or ground and the row's conditions. A branch needs an active
attack. Leave out `script.helpers` and `script.timelines`.

In the **short form**, list every move by name in `moves`. Give each
`[[helpers]]` and `[[timelines]]` table a `name` and list the names in
`script.helpers` and `script.timelines` when used. Keep the lists stable
when reorganizing move files. See [Spark](../examples/lab-fighters/spark/fighter.toml).

Both forms support up to 1,024 private `words`. Each is a signed 32-bit
integer initialized to zero.
Use `reset = "stock"` to clear words on stock loss or `reset = "match"`
to keep them until match reset. Add `meter = { word = "charge", max = 10000 }`
to display the example word. Put forms in `script.forms` and their names
in `script.form_order`.

The [Rust library](../examples/lab-fighters/api.rs) uses only the core library.
Copy Spark's source and keep the path to the library correct. The `names!`
macro requires Rust identifiers and writes the `mvs.names` custom section.
The loader requires exactly one such section and checks each list against
the manifest in order. Rebuild the module when names or their order change.

~~~rust
names! {
    words [charge]
    moves [Tap, Burst]
}

#[unsafe(no_mangle)]
pub extern "C" fn before_control() {
    if pressed(button::SPECIAL) != 0 && read_i32(words::charge) >= 100 {
        start_move(moves::Burst);
        consume(button::SPECIAL);
        write_i32(words::charge, 0);
    }
}
~~~

For a teammate reaction, optionally export `team_outcome(defending: i32,
result: i32, tick: i32)`. Check the impact IDs with `event` and store
any follow-up in your own words. See [the callback rules](../crates/mvs-script/README.md#observing-a-teammate)
and [a 2v2 example](../crates/mvs-sim/tests/spark/team.rs).

For example, add `last_target` and `streak` to the words in both the
manifest and the Rust declaration. This counts consecutive damaging
contacts by teammates against one opponent. Each contact counts, even
if the same move hit more than once.

~~~rust
#[unsafe(no_mangle)]
pub extern "C" fn team_outcome(defending: i32, result: i32, _tick: i32) {
    if defending != 0 || result != 1 {
        return;
    }
    let victim = event(impact::VICTIM);
    let next = if read_i32(words::last_target) == victim {
        read_i32(words::streak).saturating_add(1)
    } else {
        1
    };
    write_i32(words::last_target, victim);
    write_i32(words::streak, next);
}
~~~

ABI 1 also requires a `hit_given` callback. Use Spark's
[build instructions](../examples/lab-fighters/README.md).
