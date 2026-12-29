# Making a custom rule

[Modding guide](mods.md) · [Examples](../examples/rules) · [Stage sensors](making-stages.md#give-objects-behaviour)

A **mutator** adds a hazard to a custom game. A **mode** chooses how teams earn points and
win. Both can run directly from a short text file. Add a WebAssembly script if you want to
decide when something happens or count points differently.

## Try two rules together

1. Open **Mods → Open mods folder** in the launcher. Copy the
   [MeteorShower](../examples/rules/MeteorShower) and
   [HoldTheLine](../examples/rules/HoldTheLine) folders into it. Each folder goes directly
   beside your fighters, stages and cosmetic mods.
2. [Create Switchyard](making-stages.md#choose-a-starting-point) and install its folder too.
   In the launcher, enable Switchyard under **Stages** and both examples under **Rules**.
   Restart the game after changing the files or switches.
3. Host a custom game. Choose Versus with two teams, stocks off and a time limit. Select
   Switchyard alone in the stage list. In the lobby's **Experimental** settings, open
   **Custom rules → Mode and mutators**. Select each rule.
4. Stand on the marked switch on the left. The zone takes your team's colour and the bar
   fills over three seconds for one point. An opponent in the zone pauses progress. Five points win. Every three seconds
   an orange warning marks a player's position. Move before the hazard drops.
5. For a standard game on any stage, choose **Clear selection**. For a game with the usual
   scoring and the falling hazards, keep only Meteor Shower selected.

Up to four rules can play together. Choosing a second mode replaces the first. The leader
selects the rules for the lobby. Each rule that a seated player can't use is skipped for
that set. The host's settings stay selected for the next group. Check **Mods** to see
what's shared. A spectator who lacks an active rule waits in the room. Custom rules stay
out of matchmaking, Local Play and the Lab. They work in offline custom games and in both
public and private online lobbies. Career progress follows the usual rules for that kind of match.

Each rematch starts with fresh scores and timers. Replays remember the exact rules and
settings. The game keeps a local copy of the approved manifests and scripts when it can.
Playback rebuilds scores, warnings and hazards from the start of the match. If you share a
replay, the other player needs the matching rules. The replay itself contains no scripts.
If a rule is missing, install and enable the version listed in the replay browser.

## Write a manifest

Use a fresh folder with one UTF-8 manifest up to 64 KiB. Choose an ID with 1 to 64 lowercase
ASCII letters, digits, underscores or hyphens. Keep your ID across versions. Two folders with
the same ID conflict, even if one is a mode and the other a mutator. Use a short display name
(up to 64 bytes), version string (32 bytes) and optional author (64 bytes). The game measures
time in ticks, 60 per second.

### A falling hazard

Save this as `mutator.toml`.

```toml
format = 1
id = "crossing"
name = "Crossing"
version = "1.0"
interval = 240

[[effects]]
warning = 90
fall = 24
radius = 65
damage = 6
knockback = 1200
```

Every `interval` ticks the rule picks the next player in a cycle, starting from the match
seed. A warning marks that player's column at the main floor. On a stage without a main
floor, it uses the landing below the player or the nearest ledge. The hazard falls 600
stage units, hitting each player in its path at most once and launching them upward. It ends at
the marked height. The stage hazards switch controls the stage's own hazards independently.

| Field | Range | Meaning |
| --- | --- | --- |
| `interval` | 60–3600 | Ticks between warnings |
| `warning` | 30–300 | Ticks before the hazard can hit |
| `fall` | 12–120 | Ticks to reach the marker |
| `radius` | 10–180 | Half the width and height in stage units |
| `damage` | 1–25 | Damage on contact |
| `knockback` | 100–3500 | Base launch strength |

List one to eight `[[effects]]` tables. Without a script they cycle in order.

### A scoring zone

Save this as `mode.toml` in a separate folder.

```toml
format = 1
id = "hill"
name = "Hill"
version = "1.0"
zone = "switch"
hold = 120
target = 4
```

`zone` names a stage object with a rectangular sensor. Every selected map needs this
exact name, enabled at the start, with `hazard` off. Use a permanent sensor for a permanent
objective. If a stage deactivates it, the mode waits until the sensor comes back.

The centre of a live player's capsule must be in the rectangle. One or more allies score
at the same rate. Time is cumulative for each team. A contested or empty zone adds nothing.
Every `hold` ticks (1–3600) of control earns one point. The first team to reach `target`
(1–10) wins. Ring-outs still count in player statistics and lead to respawns. At the time
limit the game uses the mode's points and the normal tiebreakers.

## Add a script

Start with one of the [example manifests](../examples/rules). In Meteor Shower replace
`interval = 180` with these lines, before the first `[[effects]]` table. In Hold the Line
replace `hold = 180` with the same lines.

```toml
script = "rule.wasm"
settings = [180]
```

Compile [shower.wat](../examples/rules/scripts/shower.wat) for the mutator or
[hold.wat](../examples/rules/scripts/hold.wat) for the mode. With the WABT `wat2wasm`
command available, run the matching command from the source tree.

```powershell
wat2wasm .\examples\rules\scripts\shower.wat -o .\examples\rules\MeteorShower\rule.wasm
wat2wasm .\examples\rules\scripts\hold.wat -o .\examples\rules\HoldTheLine\rule.wasm
```

Install the edited folder including `rule.wasm` and enable the new revision. The scripted
shower drops a pair of hazards at fixed positions. The scripted mode counts the team's
ticks in two persistent words. A script can use up to eight signed 32-bit integers from
`settings`. A scripted mode can omit `zone` if its objective uses something else.

### What a script can read

Export a fixed one-page memory named `memory` and a zero-argument function named `tick`
with no return value. The module can be up to 256 KiB. Use imports from `mvs_mutator_v1`
or `mvs_mode_v1` according to the manifest. Each argument and each returned value below
is an `i32`. The [sandbox](../crates/mvs-script/README.md) meters each callback and
restores guest memory. Use the word slots for data that must survive a tick.

| Call | Result |
| --- | --- |
| `input(field)` | Fields 0–6 give elapsed ticks starting at 1, seed, stage hazards flag, last signal, player count, object count and event count |
| `setting(index)` | One of eight settings, zero for unused entries |
| `read_i32(index)` | One of 1024 persistent words, initially zero |
| `player(slot, field)` | Fields 0–7 give fighter ID, team, x, y, alive flag, damage, falls and ring-outs scored |
| `object(0, field)` | Zone left, bottom, right, top, sole team in control or −1, active flag, 0, 0 |
| `object(1, team)` | Current team score, or remaining lives when playing a stock game |
| `event(row, field)` | A hit gives 1, attacker, victim, damage, x, y, 0, 0. A ring-out gives 2, fighter, then zeros |

Indices begin at zero. Positions are in stage units, with positive y upwards. Decimal values
truncate toward zero. The two object rows are always available. An absent zone has zero bounds.
All rules see the same post-movement state and up to 256 events from this step before any new
rule effects apply.

### What a script can request

Each call below has no return value. A guest has its own budget per tick. Its requests and
word changes take effect together after validation.

- Both interfaces accept `write_i32(index, value)` and one `signal(value)` per tick.
  The signal is available in `input(3)` on subsequent ticks.
- A mutator can call `effect(index, x, y)` with a zero-based table index and the destination
  of the fall. Each coordinate must be within ±65535. Up to eight warnings and falls can
  be active at once per mutator.
- A mode can call `score(team, points)` once per team per tick for 1 to `target` points.
  Scores stop at the target. For a different victory condition use `finish(team)` once.
  Teams are 0 and 1. A batch that would declare two different winners fails.

### Troubleshooting

- **Missing in the lobby** — Check the launcher diagnostics and switches. The game scans
  up to 128 rule folders. Keep one manifest directly inside each folder.
- **No compatible map** — Check sensor spelling, the stage's enabled revision and every map
  in the rotation. Remove maps without the required zone.
- **Different revisions online** — Share identical manifest and module bytes. Even changing
  comments or line endings changes a rule's revision. Enable the edited copy and restart.
- **Script stopped** — Check indices, command limits, the import namespace and loops.
  A fault rejects the entire callback and disables this script for the round. Previously
  accepted falls finish normally. A mode can still end on the timer. A rematch starts fresh.
