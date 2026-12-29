# mvs-script

Custom fighters load WebAssembly with `compile`. Stages, mutators and modes use
`compile_world` with their own [interfaces](#stages-mutators-and-modes).
The simulation owns words, the budget remaining for this tick, the fault
history and the final decision whether to accept the entire returned batch.

- `src/lib.rs` defines the boundary. To add a phase, extend `Phase`, check its export and call
  signature in `runtime.rs`, then decide which imports it may use in `host.rs`.
- `src/profile.rs` restricts modules before local compilation. Wasmtime checks full Wasm typing.
  `src/runtime.rs` resolves imports and exports and verifies that the module instantiates.
- `src/host.rs` stages scalar accesses and commands. New imports need a signature, phase and
  bounds checks, a work charge before access and a transactional return path.
- `src/world.rs` defines the world snapshots and the commands each kind of script can submit.
  `src/tests/world.rs` exercises isolation, rollback, metering and rejected batches.
- `src/tests.rs` runs the built Spark guest and synthetic fault cases through the real engine.
  Run `cargo test --release -p mvs-script -- --nocapture` to print the measured callback costs.

## Stages, mutators and modes

A world script exports `tick()` returning nothing, and a fixed 64 KiB memory called
`memory`. It shares the [Wasm limits](#accepted-profile) and [work charges](#calls-and-rollback)
with fighters. Import functions from just the selected interface. The loader checks every
import, including unused imports. Each argument and each read result is an `i32`.
Commands and writes return nothing.

| All three interfaces | Meaning |
|---|---|
| `input(field)` | 0 tick, 1 seed, 2 hazards enabled, 3 phase, 4 player count, 5 object count, 6 event count |
| `setting(index)` | One of eight settings in the tick snapshot |
| `player(row, field)`, `object(row, field)`, `event(row, field)` | A frozen field, 0 through 7, in simulation order |
| `read_i32(index)`, `write_i32(index, value)` | Private words. Reads see earlier writes in this tick |
| `signal(id)` | Request a cue. Scripts cannot read presentation state |

Indices start at zero. Check row counts before reading. The runtime accepts at most
32 player rows, 256 objects, 256 events and 1,024 words. The caller supplies the rows
and defines what their fields mean. The seed and tick retain all 32 bits. To make
repeatable random decisions, keep an evolving state in a word.

| Interface | Additional commands | Limits |
|---|---|---|
| `mvs_stage_v1` | `move(object, x, y)`, `rotate(object, centidegrees)`, `enable(object, active)`, `timer(object, ticks)` | One of each per object. Rotation within ±36,000, active 0 or 1, timer 0 through 65,535 |
| `mvs_stage_v1` | `phase(value)` | One nonnegative phase |
| `mvs_mutator_v1` | `effect(index, x, y)` | Index 0 through 255 |
| `mvs_mode_v1` | `score(team, points)`, `finish(team)` | Team 0 through 31, one award of 1 through 65,535 per team and one finish |

Coordinates must fit ±65,535. The runtime accepts up to 32 commands in one tick,
including signals. See [Switchyard](../mvs-stage/src/logic/switchyard.wat) for a stage example.
The simulation checks the returned commands against its own objects, teams, bindings
and capacity before accepting the whole batch and its word changes. An invalid
read, duplicate exclusive command, exhausted budget or trap discards the batch.
Budget charges survive failure. Keep the script's accepted words and fault status
with the match for rollback. The VM restores its memory and written globals on
every call, including after a trap.

## Accepted profile

The fighter module exports `before_control()`, `hit_given(f32)` and one fixed 64 KiB memory called
`memory`. Optional callbacks are `contact(i32, i32, f32)`, `hit_taken(f32)`,
`outcome(i32, i32)`, `team_outcome(i32, i32, i32)`, `on_signal(i32, i32)` and
`on_actor(i32, i32, i32, i32)`. All callbacks return nothing. Import only functions in `mvs_v1`.
You can import the entire API. Duplicate imports count toward the same limit.
See [Spark](../../examples/lab-fighters/spark/fighter.rs), [Relay](../../examples/lab-fighters/relay/fighter.rs) and [Prism](../../examples/lab-fighters/prism/fighter.rs)
for the Rust declarations. No start function, WASI,
growth, shared memory, indirect calls, recursion, SIMD or passive segments. Scalar Wasm MVP
operations on i32, i64 and f32 plus sign extensions and saturating integer conversions are
accepted. NaNs are canonicalized. An inert fixed table of at most one entry is allowed for
linker output. Every global written by Wasm must be exported, including a stack pointer
if used. Spark's linker reserves 16 KiB for stack within that page.

The load limits bound decoder, compiler, native stack and reset work.
A module is at most 1 MiB with 128 types, 128 functions, 16 globals, 20 exports (128 bytes per name) and
64 data segments. A function may have 9 parameters, one result, 256 locals and 8,192 operators
within a 64 KiB body.
The direct-call graph must be acyclic with at most eight guest frames on any path. This
conservative static check rejects deep paths even if never reached. Loops use guest fuel.
Wasmtime limits each callback to 128 KiB of native stack. Release targets disable
CPU-specific code generation. Because frame sizes can still vary between platforms,
exhausting that stack marks the match as having a local runtime failure. The flag
survives rollback. A guest trap such as an out-of-bounds memory access only disables
that fighter's script and follows the simulation through rollback.

## Control and combat

All callbacks can read and write their own words. Only `before_control` can read button
edges with `pressed`, consume them or choose a move. Button indices 0 through 4
are attack, special, jump, dodge and item. Only consume Item when handling the
interaction. Refused transactions leave the edge for ordinary pickup or throw.
These indices are separate from the fields of `input`. `input(0..=3)` returns held attack,
special, jump or dodge. Field 4 reports airborne and 5 gives the active move index
(or -1). `axis(0)` and `axis(1)` return horizontal and vertical input. `start_move` needs
an idle fighter. `branch_move` replaces an active attack. Move indices start at zero in
script binding order. `armor(amount, ticks)` grants timed armor. Both values must be positive
and at most 65535. A refused start discards the whole call, including armor.

On eligible contacts, `contact(defending, projectile, damage)` runs for the attacker
then the defender. Both read the original base damage. Each may set damage in
0..=65535 and armor piercing (0 or 1) once. Defense wins when both write a field.
Normal damage modifiers and armor then apply. Instead of editing fields the defender
can request one `counter(move_index)` or `reflect()`. A refusal preserves earlier
attacker edits. A counter starts a regular move whose hit windows resolve separately.
Only eligible enemy projectiles can be reflected. An authored shot opts in with
`reflectable = true` and must be independent of cast interruption.

Positive damage calls `hit_given` and `hit_taken` with actual credited and received
damage. `outcome(defending, result)` reports zero damage or block (0), damage (1),
counter (2) or reflection (3). These three callbacks can only update private words.
They cannot chain another hit or call a guest recursively.

### Responding to an actor event

Export `on_actor(kind, role, slot, generation)` to receive an event and its actor handle.
The four arguments are signed 32-bit integers. During this callback `actor(field)` reads
one of 32 integer fields frozen at entry. Indices run from 0 to 31. An unavailable
snapshot or an out-of-range index faults the call.

The guest can update its private words and request one action with `act(index)`. The
index runs from 0 to 255, including zero. Omitting the call requests no action. The
simulation checks the handle and the chosen action before committing the batch.
Other commands, repeated choices and either actor import in a different callback
fault the call. Reads and choices use the same per-tick budgets as other callbacks.

### Observing a teammate

Export `team_outcome(defending: i32, result: i32, tick: i32)` to observe a
teammate dealing (0) or receiving (1) an opposing fighter's hit. The result
codes match `outcome`. The last argument gives the simulation tick as 32 bits.
Only living bystanders on either team receive it. Participants already get
their own outcome. Friendly and ownerless contacts are excluded.

The callback runs immediately after the participants in combat order, then
player order. Read `event` for the original impact IDs, including the owner
before a reflection. `fighter(1, field)` reads the opposing participant at
callback entry, even with a closer enemy. The observer may write private
words but cannot issue commands. Use the next control pass for actions.
This shares the regular per-tick budget and fault rules. It does not enqueue
lifecycle signals. Compare victim IDs to count consecutive hits on one foe.

## Reading a move and a hit

During `before_control`, `move_frame() -> f32` gives the current montage
position in 60 Hz frames, including fractional positions. This is the playhead
before control, so a held section can repeat and a jump can skip frames.
Use threshold crossings and a cast ID instead of testing float equality.
`input(10)` gives the zero-based section and `input(11)` the cast ID.
Absent values are -1. Compare IDs for equality within one fighter only.

In `contact`, `hit_given`, `hit_taken`, `outcome` and `team_outcome`, use
`event(field: i32) -> i32`. The same identity follows one impact through
the callbacks that run, even if a defender reflects it. Every read costs one
scalar query. Unknown fields and reads in the wrong phase fault the call.

| Field | Result |
|---|---|
| 0 | Attacking fighter ID at impact, or -1 for no owner |
| 1 | Victim fighter ID |
| 2 | Original package creator's fighter ID |
| 3 | 0 other, 1 authored direct hit, 2 projectile, 3 scripted helper shot |
| 4 | Creator's move index in script binding order |
| 5 | Index in that move's hits or actors array, or helper slot |
| 6 | Originating montage cast ID when available |
| 7 | Projectile spawn sequence |
| 8 | Helper slot generation |
| 9 | Resolution flags, zero before resolution |
| 10 | Attacker's stock at impact, or -1 without an owner |
| 11 | Victim's stock at impact |

Use bit tests on field 9. It is zero in `contact`. Individual and team
outcomes see the same flags as the positive-damage callbacks when those run.
The flags supplement the existing result codes, including counter and reflect.

| Bit value | Meaning |
| --- | --- |
| 1 | Resolved |
| 2 | Projectile blocked or stopped by projectile armor |
| 4 | At least one armor pack supplied its resistances |
| 8 | At least one armor break fired, possibly on the same hit as 4 |
| 16 | Temporary health absorbed some or all of the damage |
| 32 | A nonzero launch vector was submitted, including retained pending knockback |

Launch does not guarantee displacement after hit pause or collision.
Zero damage alone does not identify which defenses applied.

Indices start at zero. Missing values are -1. Only interpret move and row
indices in the creator's package. A reflected shot keeps its creator, cast
and sequence while subsequent impacts credit its new owner. Helpers always
carry their slot and generation. A reservation made with `direct_cast`
also identifies the originating move and cast. A direct hit gets the
active cast ID only when the montage matches its source notify. These
observations never grant access to another fighter's private state.

[Rally](../../examples/lab-fighters/rally/fighter.rs) counts accepted swings in
control and awards points in `hit_given`. Two hits with identical damage
can have different sources, even within one simulation tick.

## Timed forms and meter

See [Prism](../../examples/lab-fighters/prism/fighter.toml) for the optional fields inside
`script`. A meter reads a zero-based private word. Its positive integer `max`
sets the full mark. Drawing clamps the displayed value without changing the word.
The Lab reads the displayed snapshot and needs no inspector or callback.

During control, `input(6)` gives the current form, zero for base or a one-based
index into `forms`. `input(7)` gives a nonzero starting seed for this match and
player slot. Keep the evolving random state in private words to roll back a
refused draw. A seed read never advances match randomness.

`transform(form, ticks)` requests 1 through 65535 local ticks. Hit pause counts,
but time stops and skipped slow-motion ticks pause the timer. Use `transform(0, 0)`
for early reversion. A control call may pair one transformation with word writes
and edge consumption. Starting a move, branching or granting armor in that same
call is invalid. The host checks normal control, posture, current attack and
clearance before committing anything. Invalid indices disable the guest.

Each form sets a uniform `scale` and a walk speed multiplier `speed`. Scale must
be at least one, so returning to base always fits. Scaled half height and both
walk speeds must fit 0..65535. The host scales the capsule, sampled combat
shapes and Lab body together. Existing size buffs compose with the scale.
Move selection stays in the guest. Expiry stops a current attack and restores
the base profile even during hit pause. KO, reset or script disable also remove
the form. Only the guest words follow the configured stock or match lifetime.

### Movement and collision profiles

[Squall](../../examples/lab-fighters/squall/fighter.toml) shows optional form
multipliers. Each defaults to 1. `jump` multiplies jump velocity and
ground, double and wall jump heights. `gravity` multiplies the current
gravity scale, including during launch. Jump cut timing uses nominal
gravity. `air_control` multiplies lateral air control before its boost.
The resulting base settings must fit 0..65535. Gravity and control
commands combined with a form are clamped to ±1,000,000.

A form may set `hurt` to a vertical capsule in local centimetres
`[forward, up, radius, half_height]`. Its half height includes the rounded
ends. Use signed 16-bit integers and a positive radius no larger than
the half height. This replaces the vulnerable body only. Movement
clearance still uses the scaled movement capsule.

The [moves file](../../examples/lab-fighters/squall/moves/main.toml) shows three
independent tracks. None requires a model or a per-frame guest call.

- `moves.hurt_track` supplies one capsule per move frame. It takes
  precedence over the form. Facing and fighter scale still apply.
- `moves.hits.scale_track` supplies one percentage per move frame,
  1 through 1000. All spheres in this hit change radius together.
  Use `track` alongside it to move their centres. The normal hit window
  still controls activation. Both collision tracks use the baked clip budget.
- A shot's `motion.curve` takes 1 through 32 keys with strictly increasing
  integer `age` between 1 and lifetime minus one. Both `speed_percent`
  and `size_percent` are required at every key, each 1 through 1000.
  Age zero starts at full launch speed and the initial size percentage
  (default 100). Values interpolate linearly in actor ticks before movement
  and hold at the final key. Speed changes scale velocity and its cap,
  preserving reflected direction. Size changes apply to the existing
  projectile, including contact shapes. Growth does not grant another hit.
  Use zero gravity and no live aim. Script-steered helpers cannot use curves.

## Timelines

[Eclipse](../../examples/lab-fighters/eclipse/fighter.rs) imports `timeline(index: i32)`
in `before_control`. The index selects one of up to 32 zero-based
[`[[timelines]]` rows](../../examples/lab-fighters/eclipse/moves/main.toml). The request
costs one command. A refused start discards staged words and input consumption.
One timeline may run per stock owner at a time. A cast cannot also start a move,
transform or issue a link command. Duplicate requests and calls outside control
fault the guest.

| Field | Meaning |
| --- | --- |
| `ticks` | 1 through 600 world ticks starting on the tick after acceptance. |
| `rate_q16` | Fighter rate from 0 (stop) through 32,768 (half) to 65,536 (normal). |
| `exchange` | Optional nearest enemy within positive `reach` in cm. Pull horizontally by up to `pull_cm` (0–100) per tick until zero-based `swap_at`, then attempt a checked swap. |
| `zoom_percent`, `dim_percent` | Optional peak zoom and dimming, up to 60 and 90. Both rise and fall over the track. |
| `pulse`, `sound` | Optional zero-based flash tick and a flag to play the built-in impact sound with it. |

A rate below 16,384 (a quarter) counts as a time stop. After one ends, no
fighter can start another until as many world ticks have passed as it lasted.
A request made sooner is refused like any other. Stops that start on the same
tick may overlap. Slow motion at a quarter or faster needs no rest.

The slowest active rate controls all fighters. Player order breaks ties.
Only that writer advances its fractional accumulator. Every timeline ages on
world time, including suppressed writers. Skipped fighter ticks discard button
edges, preserve held levels and suspend movement, move progression, hit pause
and local timers. World ticks still run stage motion, helpers, projectiles,
blast checks and match flow. Losing a target cancels the exchange. Losing the
owner removes the entire track and the next tick samples the remaining rates.

The offline Lab reads continuous effects from the displayed world, using
the strongest zoom and dimming. The camera gives way to free camera,
film and KO views. Only live confirmed ticks can request a one-shot.
Each match or Lab reset starts a fresh record of pulses. Review and
simulation copies cannot replay the sound.

## Lending and borrowing moves

Put `export = 1` on a `[[moves]]` row to lend that move. A package can
offer four moves in unique slots 1 through 4. An offer is public even if
the donor normally requires a script to activate the move. A donor can
also be entirely data-driven. Omitted slots are private.

An offer needs a self-contained melee hit. Its timing, movement, baked
hit geometry, damage, launch, air or ground requirement, and unguarded
jump and dodge cancels travel with it. Guards, private transitions,
resource costs, actor spawns, event actions, contact rules, charge, items,
teleports, sections, holds and hurt tracks are rejected. For a complex
ability, publish a separate self-contained version. No other package's
Wasm, private words, art or sound is imported.

During `before_control`, select one living teammate or opponent and use
the ID and stock from the same observation. This example borrows from
the nearest enemy and uses the local Sweep for presentation and fallback.

```rust
let id = fighter(1, view::ID) as i32;
let stock = fighter(1, view::STOCK) as i32;
borrow_move(id, stock, 1, moves::Sweep);
```

- `donor(side, slot)` follows the same sides as `fighter`. It returns 0 for
  unavailable, 1 for ground and 2 for air. Self and summons cannot lend.
  Two players using the same package can lend to each other.
- `borrow_move(id, stock, slot, fallback)` shares the ordinary move-start
  limit. The fallback is a required zero-based local move index. A native
  player, absent ID (-1), stale stock, unavailable slot or wrong air state
  selects that local move. The selected move still has to pass the normal
  attack locks and entry conditions. The borrower pays its own air uses.
- The borrower owns the hit, credit, script callbacks and animation.
  The fallback supplies the local clip, active move index and move signals.
  Only the selected gameplay row runs. Losing the donor during a cast
  does not replace the attack in progress. Trials and the inspector show
  the actual borrowed move as `#donor.package#slot` with its own timings.
- Match setup links only selected packages in package ID then slot order.
  A row that would exceed 512 moves, 8192 records, 1024 attack shapes,
  2 MiB of additional box data or 16 MiB total box data is unavailable.
  The link never appends selectable input rows or guest move indices.

See [Mirror](../../examples/lab-fighters/mirror.rs) and its
[trial suite](../../examples/fighter-trials/mirror.json).

## Selective fighter clocks

Use `clock(target, stock, rate, ticks)` once per `before_control` to change
one player's local rate starting next world step. Get the target ID and
stock from fields 10 and 11 of the same `fighter` query. You can select
yourself, an ally or an opponent, including a native player. Summons,
attached players, stale stocks and invulnerable opponents are unavailable.

- Rate uses the same fixed-point units as timelines. Zero stops, 32768
  gives half speed and 65536 gives normal speed. Duration is 1–600 world
  steps. Zero duration cancels the writer's matching target and stock.
- Each controller owns one order. Retargeting resets its fractional time.
  Refreshing the same stock keeps it. The slowest writer wins per player,
  with ties in player order. Only the winner earns fractional ticks and
  only when the global timeline permits a fighter step. All durations
  count down even during a global stop.
- Read `clock_info(0..3)` for your order's target ID, stock, rate and
  steps still to sample. The idle ID is -1. The last skipped step is
  already sampled, so a zero count can coexist with a held player.
  Stock loss at either end clears the order. Disabling a script clears
  its outgoing order.
- Movement, controller input, animation, melee windows and local timers
  wait on a skipped step. Presses made while held do not fire on thaw.
  Incoming hits, contact callbacks, moving supports, world events,
  projectiles, helpers and marks still run. The effect grants no immunity.
  A global exchange can move a player before selective sampling.

## Personal movement history

Importing `history` or `rewind` records up to 180 samples on the owning
fighter's local control ticks. Use `history(0, 0)` for the count. Ages
1 through 180 read newest first. Fields 0 through 4 give world X, actor
center Y, horizontal and vertical velocity and facing. Missing samples
read as zero. Check the count to distinguish absence from a zero value.

Call `rewind(age, flags)` at most once in `before_control`. The current
pre-control sample is normally age 1, so age 61 goes back 60 local steps.
Bit 1 restores velocity and bit 2 restores facing. Without either bit,
only position changes. Normal movement follows placement on that step.
Health, stock, timers, attacks, words, other actors and world time continue.
A successful rewind discards the chosen sample and newer ones and skips
recording at the next control callback. Repeated age 1 requests therefore
walk backward until exhausted. Stock loss clears the history.

The source must still be inside the outer blast bounds. The exact destination
must fit the current stage inside the current blast bounds. An exhausted path,
a blocked destination or a busy fighter refuses the whole transaction.
Rewind cannot share a call with a link, timeline, form change or move start.
Portals skip a rewind arrival until the following step. See
[Echo](../../examples/lab-fighters/echo.rs) for both time APIs.

## Timed marks

A mark is public gameplay data owned by one script. A mark can identify any
living player, including the owner, a teammate or a native opponent. The source
and other interested scripts decide what it means. For instance, a teammate can
read a mark on the victim during contact and change the damage of its own attack.
A mark alone never writes a buff or changes the recipient's moves.

`fighter(side, 10)` and `fighter(side, 11)` give the player ID and stock
as floats. Side 0 is self. Side 1 is the other participant during combat,
otherwise the nearest living opponent. Side 2 is the nearest living teammate.
Ties use player order. Side 3 is the current pull, grip or ride partner,
even after another player moves closer. Both fields are -1 for an absent player.
For a delayed decision, save the ID and stock together at the original event.

Use `mark(source, slot, field) -> i32` during any callback. Supply a player
ID or -1 for self, and a slot from 0 through 7. Fields in order are generation,
key, recipient ID, recipient stock, stacks, remaining ticks, helper slot,
helper generation and source stock. Zero key means empty. Retired slots keep
their new generation. An absent source reads as zero. Each callback reads a
snapshot on entry, so earlier accepted commands can be seen by later callbacks.

During `before_control`, call
`set_mark(slot, generation, target_id, target_stock, key, stacks, ticks, helper_slot, helper_generation)`
once at most. All arguments are i32. Only a source can write its own slots.
Use a nonzero key and 1 through 65,535 each for stacks and lifetime. Bind to a
live helper of this source, or use -1 and 0 for an independent effect.

```rust
// Mark the nearest opponent for 90 simulation ticks.
let target = fighter(1, view::ID) as i32;
if target >= 0 {
    let stock = fighter(1, view::STOCK) as i32;
    let generation = mark(-1, 0, marks::GENERATION);
    set_mark(0, generation, target, stock, key("example.focus"), 1, 90, -1, 0);
}
```

Refreshing stacks or lifetime preserves identity. Changing the recipient,
key or helper retires the previous generation. Clear an occupied slot with
`set_mark(slot, generation, 0, 0, 0, 0, 0, -1, 0)`. A stale generation,
absent recipient, wrong stock or retiring helper refuses the transaction.
Malformed arguments fault the call. Lifetimes advance before control starting
on the next world step, including during local hit pause. Either player's
stock loss, source script disable, match reset or release of the bound helper
ends the mark. A reflection cannot transfer or restore its mark.

## Directing helpers

[Orbit](../../examples/lab-fighters/orbit/fighter.rs) declares up to 32 `[[helpers]]` templates
in its moves file. The owner directs all slots during `before_control`.

- `helper(slot, field) -> i32` reads a snapshot of a slot (0 through 31). Fields
  0 through 4 give the generation, one-based template number (zero for empty),
  elapsed ticks and world X and Y in whole cm. Save the generation with the slot
  when keeping a handle across ticks. Field 5 gives the phase (0 free, 1
  reserved, 2 live). Field 6 reports the last release (0 none, 1 dismissed,
  2 expired, 3 removed, 4 transferred, 5 stock cleanup, 6 failed spawn,
  7 disabled). Field 7 identifies the new owner at transfer. These two fields
  describe the previous generation, even after reuse. Field 8 gives the live
  projectile sequence. Fields 9 and 10 give the bound move and cast. Absent
  IDs, sequence or origin fields read as -1.
- `direct(slot, generation, op, vx: f32, vy: f32, on)` stages one order per slot.
  Positive op reserves that template for the next tick, zero steers and -1
  retires. Velocities are world cm/s, finite and bounded by 65,535 per axis.
  Set on to 1 to arm a shot or 0 to disarm it and clear its hit history.
  Platforms ignore on. Movement of a platform precedes control, so a change
  in velocity affects its next step.
- `direct_cast` takes the same arguments for a positive reservation during
  an active move. It binds the move and cast at control entry. Starting a
  move in that same call cannot bind the new cast. Use `direct` for later
  steering. A reflected shot keeps its original credit information while
  the new owner receives subsequent hits. The old controller loses the
  handle permanently, even if a second reflection returns the projectile.
- `direct_from(slot, generation, op, vx, vy, on, source, source_generation)`
  reserves a new actor at a live actor helper owned by the caller. Supply
  a positive template number and two different slots. Neither endpoint
  can be a platform. The source must survive until service next tick.
  The child uses the source's position and facing at service plus the
  template offset. Its velocity is in world axes. The child has its own
  handle, credits the controller and records the active cast if present.
  Losing the source after launch does not cancel the child.
  A stale source or a dismissal in the same call refuses the batch.
  Source loss between reservation and service retires the reservation
  with release code 6.
- A stale generation, occupied reservation, absent target, unknown template
  or full pool refuses the transaction including words and consumed buttons.
  Duplicate orders, malformed values and access outside control fault the call.
  Stage platforms share the stage's 32-bit mask. Reservations and platforms
  count toward the owner's 32 live actors. Stock loss cancels reservations
  and removes helpers still owned by that fighter. A reflected drone continues
  as a shot for its new owner.

See [Orbit's actor and platform templates](../../examples/lab-fighters/orbit/moves/main.toml). An actor is an unconditional authored shot at frame zero without gravity,
aim, healing, interruption, a pose or ally socket, or spawn effects. A platform
is a pass-through surface with a positive half width and lifetime in ticks.
Offsets are relative to the summoner at service, with X facing forward.

For example, to fire template 2 from actor 5 into a free slot 2 during
`before_control`, read both generations before issuing the order.

```rust
direct_from(2, helper(2, 0), 2, 600., 0., 1, 5, helper(5, 0));
```

## Temporary terrain

[Passage](../../examples/lab-fighters/passage.toml) shows both shapes. Use
`kind = "platform"` for a surface riders can jump through or drop from.
Use `kind = "solid"` with positive integer `half_width`, `half_height` and
`frames` for a rectangular obstacle with sides, top and underside. Both
use the usual helper slots, facing-relative offset and velocity commands.
Both share the 32-place stage budget with existing pass-through platforms.

A solid that would overlap a pawn or stage geometry at service fails with
release 6. A moving solid waits if it would run into another solid or a
pawn. A blocked rider stops the entire deck. The sweeps use conservative
bounds for diagonal movement and polygonal scenery, so tight passages can
stop motion early. Lifetime and movement follow the world clock through
a fighter's local stop. Expiry, dismissal and owner loss detach riders.
Read the slot's phase and generation before issuing another command.

## Paired portals

Each player script has one bidirectional pair. Read `portal(field)` for the
generation (0), remaining world ticks (1), first center X and Y (2 and 3),
second center X and Y (4 and 5), radius (6) and mask (7). Zero ticks means
inactive. During `before_control` issue at most one command.

```rust
let generation = portal(0) as i32;
if portal(1) == 0. {
    gate(generation, 1, x, y, x + 420., y, 64., 360, 3);
} else {
    gate(generation, -1, 0., 0., 0., 0., 0., 0, 0);
}
```

Use world coordinates within ±65535, radius 1 through 1000 and duration
1 through 65535. Both centers must lie inside the blast bounds and be
more than two radii apart. Combine mask bits 1 for the owner, 2 for allies
and 4 for opponents. Add 8 to include their scripted summons. Stale
generations, occupied pairs and invalid placements refuse the transaction.
Closing, expiry, blast shrink past a center or owner loss retires the pair
and advances its generation.

After movement, the earliest swept actor-center contact wins, with ties
in player order then endpoint order. Travel preserves velocity and puts
the pawn at the opposite center if the capsule fits exactly. A blocked
exit leaves the pawn in place and can be retried on the next step. Leave
all overlapping discs before travelling again. Attached pawns, stopped
fighters, invulnerable opponents and projectiles do not traverse.

## Controlling summoned fighters

Use a body when you need fighter movement, hurt shapes, independently timed
attacks, damage and ring-outs. For a projectile or a remote firing point
use a helper instead. [Formation](../../examples/lab-fighters/formation.rs)
is an alternate controller for Squall. Each body uses its owner's base
package, outfit and palette with its own pose, hit reactions, state slots
and move selection. The owner alone runs the guest. The HUD, audio and
roster do not acquire extra player slots. A body cannot summon recursively.

Read `body(slot, field) -> f32` during any callback. Slots 0 and 1 belong to
this owner. Fields 0 through 11 follow `fighter`, with move indices from the
owner's table. Test ID (10) against -1 for absence. Field 12 is the slot
generation, initially zero. Field 13 is remaining lifetime in world ticks
or zero for an empty slot. Read the generation even when spawning. For a
delayed command keep the original generation so a replacement is safe.

During `before_control`, send at most one order per slot. Each costs one
command. The next tick services orders in player and slot order.

- `puppet(slot, generation, 1, x, y, ticks, horizontal, vertical, buttons)`
  requests a body for 1 through 65535 ticks. The offset is from the owner
  at service. Positive x follows facing and positive y goes up. The centre
  must be inside the blast bounds and the capsule must fit the stage both
  at request and at service. This checks placement, not a path.
- `puppet(slot, generation, 0, 0., 0., 0, horizontal, vertical, buttons)`
  sends one tick of input. Each axis is in [-1, 1]. Combine attack (1),
  special (2), jump (4) and dodge (8) as a bit mask. Omission gives neutral
  input. Hold a button by sending it every tick.
- `body_move(slot, generation, move_index)` requests a move by its zero-based
  script index, including script-only attacks. Air or ground requirements,
  stun and attack locks are checked on that body's controller pass. An
  accepted request never guarantees that the attack can start. Read field
  5 to check the active move.
- `puppet(slot, generation, -1, 0., 0., 0, 0., 0., 0)` dismisses a body.

A stale or unavailable slot refuses the whole callback including word
writes. Duplicate orders and malformed arguments fault the guest. A spawn
blocked at service, retirement, expiry or defeat advances the generation.
Owner defeat or script disable releases both slots. Removal happens before
the next fighter list is built. A child ring-out costs no player stock.
Use `team_outcome` even in a duel to observe body hits. Compare event 0
(attacker) and 1 (victim) with body field 10. A child keeps its own ID.

Ordinary custom matches allow four live bodies across all players, including
reservations and pending dismissals. A match permits 32 successful body
spawns before a full reset. Existing attacks and buffs can still refer to
a retired fighter. Retaining those identities until reset prevents stale
references from addressing a replacement. Worlds with a dedicated mode
controller refuse these orders.

## Grabs and placement

[Winch](../../examples/lab-fighters/winch/fighter.rs) imports
`link(op: i32, range: f32, x: f32, y: f32, ticks: i32)` from `mvs_v1`.
Request one operation during control. A call may also write words and consume
buttons. It cannot combine a link with armor, a form change or a move start.
A refusal preserves the old link and discards the call's writes and consumption.

| op | range | x and y | ticks |
| --- | --- | --- | --- |
| 0 drop | 0 | 0, 0 | 0 |
| 1 reel | speed | cast displacement from hand | 1..65535 |
| 2 pull | reach | speed, 0 | 1..65535 |
| 3 grab | reach | grip offset from hand | 1..65535 |
| 4 throw | 0 | release velocity | 0 |
| 5 swap | reach | 0, 0 | 0 |
| 6 ride (explicit teammate only) | reach | seat offset from carrier centre | 1..65535 |
| 7 shift (explicit partner only) | 0 | replacement grip or seat offset | 0 |

All distances use sim units. Speeds are per second. Positive x follows facing,
positive y points up. Numeric arguments are finite with magnitude at most 65535.
Reach is nonnegative, speed positive. Timers use world ticks. Read `input(8)`
for the active link (0 free, 1 reel, 2 pull, 3 hold, 6 ride). `input(9)` reports hand
contact with the linked fighter's capsule. A grab during a pull retains that
target and checks reach again. Use zero reach for contact or positive reach
for remote capture. A throw imparts velocity once and deals no implicit damage.

For an explicit opponent, save the ID and stock from the same event in two
script words (0 and 10 for the attacker, 1 and 11 for the victim). Keep a
separate mark flag since zero is valid. The stock counts that fighter's
falls since reset. In a later `before_control`, call
`link_to(id, stock, op, reach, x, y, ticks)` for pull, grab or swap.
The same limits and claim checks apply. An absent, stale, friendly, unavailable
or out-of-reach target refuses the transaction without choosing another enemy.
A grab during a pull must name the same opponent.

Only `link_to` accepts ride and shift. The rider requests the ride. The
teammate keeps control and the rider follows the teammate's facing and
velocity. Jump or drop to detach. A shift moves the captive relative to
the holder's hand or the rider relative to the carrier's centre. It
preserves the original expiry. A blocked shift leaves the old offset
intact. A solid obstruction during follow releases the attachment.

```rust
let ally = fighter(2, view::ID) as i32;
if ally >= 0 {
    link_to(ally, fighter(2, view::STOCK) as i32, 6, 250., -40., 100., 90);
}
```

By default, `link` uses the shortest distance from the hand to a live, vulnerable
opposing player's capsule. Ties follow player order. Claims are exclusive.
The reel uses a radius-three sweep against rectangular platform boxes and
keeps the first contact relative to the moving box. Movement still collides
with the stage. Damage, KO, loss of a platform, script disable and timeouts
end links. A blocked grip releases its target. A swap exchanges foot positions,
retains each velocity and refuses either endpoint requiring displacement by
the stage. Competing swaps reserve both players through the controller pass.

## Calls and rollback

Compiled code is shared. Up to 16 warm instances belong to a program revision, indexed by
thread and owner. A call takes exclusive ownership, releases the pool lock before running,
then restores the original memory image and written globals even after traps. An internal
failure discards the instance and returns `Unavailable`. Eviction only changes setup cost.
Two worlds on one thread can reuse clean scratch. Concurrent calls cannot share scratch.

The caller supplies a staging slice of at most 1024 words. Reads see earlier writes within
the call. Only a successful callback copies results to that slice. The caller still checks
move indices and availability before accepting words, move starts and consumed inputs
together. Never pass live match storage if the batch could still be refused.

A tick normally begins with 32,768 work units, 256 scalar accesses and 256 commands per owner.
When a selected fighter declares helpers, both attackers and defenders need room for the contact
callbacks. Each owner gets 393,216 units, 2,048 scalar accesses and 256 commands in those matches.
Helpers share that owner's budget. Entry
reserves 512 units for dispatch and 1,024 for the 16 restored blocks. Wasmtime consumes the
remaining fuel. Each scalar read or write debits 8 and each command debits 16 from that
same counter. A failed call still spends work. Changing Wasmtime, its configuration or the
charge schedule can change outcomes at the limit and requires a compatibility review.

Measured on the bundled Spark guest with Wasmtime 52.0.0 (Windows x64, release):

| Callback | Scalar accesses | Commands | Guest fuel | Total work |
| --- | ---: | ---: | ---: | ---: |
| Idle control | 1 | 0 | 5 | 1,549 |
| Gain from 100 damage | 7 | 0 | 73 | 1,665 |
| Start Burst and clear meter | 20 | 2 | 196 | 1,924 |
