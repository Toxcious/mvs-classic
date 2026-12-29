# Making a stage react

[Make a stage](making-stages.md) · [Object definitions](../crates/mvs-stage/src/logic.rs) · [Switchyard source](../crates/mvs-stage/src/logic/switchyard.wat)

A stage can use ordinary JSON rules, a WebAssembly script, or both. Its `layout.json`
sets up collision before anyone spawns. Its logic controls named objects during play.
Use the same object name on a scene node or a sound emitter to follow that object.

## Try a pressure plate

Start with [Landing](making-stages.md#make-landing). Add `logic = "logic.json"` to
`stage.toml`, above any table headers. Save this as `logic.json`.

```json
{
  "objects": [
    {"name":"plate", "zone":[-150,10,150,180]},
    {"name":"vent", "zone":[250,10,450,180], "disabled":true,
     "effect":{"kind":"launch","velocity":[0,1250]}}
  ],
  "rules": [
    {"when":"enter","source":"plate","actions":[
      {"kind":"enable","object":"vent","active":true},
      {"kind":"timer","object":"vent","ticks":120},
      {"kind":"signal","value":1}
    ]},
    {"when":"timer","source":"vent","actions":[
      {"kind":"enable","object":"vent","active":false}
    ]}
  ]
}
```

Walk through the centre. The vent on the right opens for two seconds and launches
anyone entering it, including a player already there as it opens. The plate fires
once when two players enter on the same tick. A new entry restarts its timer.
For visible feedback, bind a scene node to `vent` and a cue to signal `1`.

## Units and objects

The match runs at 60 ticks per second. Logic uses integer centimetres in the play
plane. Positive `x` points right and positive `y` points up. A layout position
`[depth, across, height]` becomes `[-across, height]`. Speeds are centimetres
per second. Object positions are **offsets** from the original layout. A move
to `[50,0]` on two consecutive ticks moves the object 50 cm in total.

Give each object a unique `name`. All other fields are optional. The first object
has index 0. Keep the order when a script depends on the indices.

| Field | What it does |
| --- | --- |
| `solid` | Index of an enabled box in `layout.solids`. Allows translation, rotation and disabling. |
| `platform` | Index in `layout.platforms`. A one-way lift can translate. Leave its native moving, rising and drifting options empty. |
| `zone` | `[left,bottom,right,top]` for hit and overlap tests. The rectangle follows translation and stays upright during a turn. |
| `disabled` | Set `true` to start inactive. Terrain retains its slot when inactive. |
| `hazard` | Set `true` for optional objects. With hazards off their collision, sensors and effects stay off. Keep a playable route available. |
| `health` | Strikes until the object breaks. Requires a zone. Zero means indestructible. Successful reactivation restores full health. |
| `path` | `{"to":[0,240],"period":180}` goes up 240 cm and back in three seconds. The path repeats from match start. |
| `effect` | What the object does to a fighter in its zone. See below. |
| `bounds` | `[left,bottom,right,top]` for the blast region. Each dimension must be at least 400 cm with room for the camera insets. |
| `camera` | `[x,y]` for an additional match camera point of interest. |
| `respawn` | `{"slot":0,"at":[-200,400]}` moves the first player's respawn. Indices run from 0 to 7. |
| `item` | A recurring item drop. Requires a hazard and a match with items enabled. |
| `projectile` | A reusable moving hazard zone with an effect, a velocity and a lifetime. |

Use one controller per terrain slot. Keep breakable sections on solids. A blocked
move and turn leaves the solid in its old pose. A solid waiting to reform stays
inactive until no fighter overlaps the target. An inactive sensor still reports
occupancy to scripts. Essential routes such as the two lifts in Switchyard work
with hazards off.

The first active bounds, camera and respawn for each slot win in file order.
Anchors translate with their object. Respawns are adjusted to clear live terrain.
Bounds without room for every player keep the previous region and emit `blocked`.
The normal end-of-round shrink takes over when it begins.

### Effects and emitters

Use one of these values for `effect`. Launch, portal and damage apply on entry.
Push applies every tick in the zone. A held or hit-paused fighter skips the effect.

| Example | Result |
| --- | --- |
| `{"kind":"launch","velocity":[0,1250]}` | Launch upwards. |
| `{"kind":"push","velocity":[180,0]}` | Push right against collision, like a conveyor or wind. |
| `{"kind":"portal","to":[320,180]}` | Teleport to a fixed point in the play plane. |
| `{"kind":"damage","damage":6,"knockback":650,"direction":[1,1]}` | A stage hit up and right. Requires `hazard:true`. |

Damage is limited to 999 and knockback to 10,000. Use a nonzero direction.
Stage hits use the match's level-hit and ring-out handling. A script cannot
award points or assign another player as the attacker.

For an `item`, try `{"class":"Item_Snowball_C","at":[0,600],"period":300}`.
The first drop comes when active and subsequent attempts are at least 60 ticks
apart. The game uses its existing ownerless item classes. The allowed names
are in the [object checks](../crates/mvs-stage/src/logic.rs). At 32 items in
the world, or when placement fails, the attempt produces `blocked`.

For a `projectile`, try `{"velocity":[800,100],"gravity":400,"ticks":120}`.
Give the object a `zone` at the launch point, `hazard:true` and an `effect`.
Positive gravity pulls down. A shot follows a ballistic path for up to 3,600
ticks and stops on terrain or fighter contact. Enable the object again to reuse
its slot. Moving an active shot explicitly starts a new arc from that offset.
Its visible node follows the same pose. Use a separate object for a second
simultaneous shot. Keep paths, item emitters, bounds, respawns and terrain on
other slots.

## Rules and order

The `rules` array runs in file order. Each rule fires at most once per tick.
Use `"phase":2` on a rule to run it only while the current phase equals 2. A
phase change is visible to later rules. A `source` names the object that sent
the event. Omit it for `start` and `ringOut`.

| `when` | Script code | Meaning |
| --- | --- | --- |
| `start` | 0 | First playable tick. |
| `enter`, `exit` | 1, 2 | A fighter crosses a zone boundary. |
| `hit` | 3 | A melee shape or projectile strikes a zone. Continuous overlap counts once. |
| `broken` | 4 | Health reached zero. |
| `timer` | 5 | The object's countdown reached zero. |
| `ringOut` | 6 | A player left the arena. |
| `contact` | 7 | A solid met a mover or a stage projectile met terrain. |
| `item` | 8 | An item entered a sensor or struck a solid. |
| `blocked` | 9 | Terrain could not move safely, bounds could not be placed or an item drop failed. |

The `actions` use the following fields.

| `kind` | Fields |
| --- | --- |
| `move` | `object` and `to:[x,y]`. |
| `rotate` | `object` and `centidegrees`. A quarter turn is 9000. The pivot is the solid centre. |
| `enable` | `object` and boolean `active`. |
| `timer` | `object` and `ticks`. Zero cancels the previous timer. |
| `phase` | Nonnegative `value`. Starts at zero. |
| `signal` | Integer `value` for this tick's presentation cues. |

A tick updates paths and timers, processes the previous contacts and runs the
rules. The optional script reads that result and submits one batch. The game
then commits collision before collecting the frame's platforms, steps the
fighters and actors, and queues contacts for the following tick. Object and
player order break ties. No callback runs inside a collision.

The stage clock waits for play to start and stops at round end. It advances
during individual hit pauses and held fighter clocks. A whole-world hold also
holds the stage. A rematch resets timers, contacts, words, health, poses,
generations and the stage's own random stream. The same values rewind with
the rest of the match during rollback.

## Scripts

Try [Switchyard](making-stages.md#choose-a-starting-point). Its `stage.wat`
contains the source, and `stage.wasm` is what the match runs. The switch
emits signal 1 and starts a warning. After 45 ticks the span begins folding.
A lift changes route. Signal 2 marks the disappearance, and signal 3 marks
the return once clear. Signal 4 announces a sweep only with hazards on.

When editing the source with WABT installed, build it in Windows PowerShell
using the variables from [Making a stage](making-stages.md).

```powershell
wat2wasm (Join-Path $Yard 'stage.wat') -o (Join-Path $Yard 'stage.wasm')
& $Game stage check $Yard | Out-Host
& $Game stage trial $Yard --script (Join-Path $Yard 'trial.json') | Out-Host
```

The manifest needs `logic = "logic.json"` and a final `[script]` table with
`api = 1` and `module = "stage.wasm"`. Export `tick()` with no result and
one fixed 64 KiB memory named `memory`. Import only from `mvs_stage_v1`.
Every argument and return value in this interface is an `i32`. Row and column
indices start at zero.

| Reads | Result |
| --- | --- |
| `input(field)` | Fields 0–6 give playable tick, a stage-local random draw, hazard switch, phase, player count, object count and event count. |
| `player(row,column)` | x, y, velocity x, velocity y, team, damage, alive, ring-outs. |
| `object(row,column)` | x offset, y offset, centidegrees, active, health, timer, occupied player bit mask, generation. |
| `event(row,column)` | Code above, object index, player slot, x, y, auxiliary value, generation, reserved. Missing indices are −1. A projectile hit carries its sequence number in column 5. |
| `read_i32(index)` | A saved word, initially zero. |
| `setting(index)` | Reserved. Entries 0–7 are zero. |

Actor snapshots follow the other event rows. A projectile row starts with −1,
an item with −2. Columns 1–7 give −1, sequence, x, y, velocity x, velocity y and
owner or holder. At most 256 event rows are available, including these snapshots.

Writes have no result. Call `write_i32(index,value)` for persistent stage words
0–1023. Submit commands with `move(object,x,y)`, `rotate(object,centidegrees)`,
`enable(object,0_or_1)`, `timer(object,ticks)`, `phase(value)` or `signal(value)`.
Commands use **indices** where JSON uses names. A batch may set each command
kind once per object, set phase once and emit several signals. Check the
next snapshot for the pose that actually cleared collision.

### Limits and failures

- Keep at most 128 objects, 128 rules and 256 actions. Up to 16 slots may be
  projectiles or item emitters. Coordinates and offsets must fit ±65,535.
  Timers allow 0–65,535 ticks and rotations allow ±36,000 centidegrees.
- A callback gets 32 commands, 256 scalar accesses including word writes,
  and 32,768 units of execution fuel. Failed attempts also consume budget.
  Guest memory and globals reset after each call. Only stage words persist.
- A trap, budget overrun or invalid command discards the script's entire
  batch and word writes. The stage freezes at the last accepted pose and
  disables its hazards for the round. The trial reports the fault. A local
  runtime failure also flags online play to stop without a result.
- Modules are limited to 1 MiB. No system imports, start function, recursion,
  indirect calls, growing memory or double precision. See the [full module
  checks](../crates/mvs-script/src/profile.rs) and [host interface](../crates/mvs-script/src/world.rs).
