# Scripted body and shot components

In a [full simulation package](../fighter-format.md#full-simulation-packages),
declare each actor once in `objects.bodies`. Define what it can do in
`decisions`. Spawn it from a notify or an existing actor's response.
[Scripted actors](actors.md) covers the declarations, event numbers,
guest callback, target selection and response limits.

## Launch a bouncing body

Merge these entries into the corresponding sections of `simulation.json`.
Choose an unused role if 0 is taken. Use it throughout the example,
including the spawner and script.

```json
{
  "objects": {
    "bodies": {
      "@body:0": { "settings": { "MaxLifetime": 2 }, "components": {} }
    }
  },
  "decisions": {
    "body_motion": {
      "0": {
        "radius": 12, "half_height": 18, "gravity_scale": 1,
        "bounciness": 0.55, "friction": 0.25, "pass_rising": true
      }
    },
    "events": [
      { "role": 0, "kind": 1,
        "choices": [[{ "do": "launch", "velocity": [600, 750] }]] }
    ]
  }
}
```

Set `p` on an `AnimNotify_Spawner_C` state to `{"ActorClass":"@body:0"}`.
In `on_actor`, call `act(0)` for role 0 on begin (kind 1). That response
supplies the initial velocity when the move spawns the body. The
engine then sweeps the capsule each tick. No step response is needed for gravity
or bounces. To set the velocity at spawn instead, supply `speed` and
`degrees` in a [child](#spawn-a-child) and omit the launch response.

## Reading the settings

- Each per-role component is an optional map under `decisions`. Use the role
  number as a JSON key (`"0"` through `"52"`). Only `spread` and `blasts`
  use full shot keys such as `"@shot:3"`. One role identifies one local
  declaration across both actor types.
- Fields marked `?` below are optional. Omit the question mark in JSON.
  Ranges include both ends. Use finite numbers, world units, speeds per
  second and angles in degrees. Times are seconds unless specified as ticks
  or frames. Pairs are horizontal then vertical, with positive vertical up.
  Capsule half height includes the caps and must be at least the radius.
- Use the same checked hit properties as `HitBoxDamage` for `hit` records.
  Names of montages, sections, sockets, submeshes, roles and ability slots
  refer to the current package. Unknown fields and incompatible component
  combinations fail at load time.

## Body movement and pickup

`body_motion` runs on the world clock before pickup. Set `radius` and
`half_height` in 0.1–2048, `gravity_scale` in 0–32, `bounciness` in
0–1 and `friction` in 0–16. Set `max_speed?` in 0–65535 (0 means
uncapped) or change it with `speed_limit`. `pass_rising?` lets a rising
body pass through one-way platforms. To change the response after a number
of bounces, supply `after_bounce?` with `count` (1–255), `bounciness` and
`friction`. To change gravity, supply `after_ticks?` with `ticks` (1–36000)
and `gravity_scale`.

`follow` lets the creator retrieve a body and optionally lets a teammate
carry it. Set `radius`, `half_height` and optional `pickup_box?` (two half
extents) in 0.01–65535. Set `standing_z` and `crouching_z` in ±65535
for the carried offsets. `mesh?` identifies a declared submesh for the
actor's animation. Lookup uses its lowercase name.

- Pickup tests a new overlap with either shape. The creator must enter
  after `owner_delay?` frames. Staying inside through the delay does not
  start a second contact. `settle_frames?` and `owner_delay?` default to
  zero and each allow up to 36000 frames.
- `ally_pickup?` enables teammate pickup. `ally_after_bounce?` also
  requires `body_motion` and gates teammate pickup on a bounce. Scripted
  transfers use `attach`, `release` or `pickup`. End the response with
  `pickup` because retrieval removes the body.
- `grant_status?` requires a follow status. `forward_damage?` enables
  damage forwarding. `equipment?` connects retrieval and loss to the
  creator's [attachment](#owner-attachment) and requires a cooldown slot.

## Owner attachment

Place `attachment` alongside `decisions`. Its `tag` must name a declared
lowercase submesh. The owner starts attached. `set_equipment` sets
`attached` and updates the mesh. Use `@attached` and `@detached` in move
conditions. A visibility notify can temporarily hide the mesh while the
part remains attached. See [slot graphs](slots.md) for visibility and pose
inputs.

- `cooldown_slot?` names an existing ability index. `cooldown` triggers it.
  Completion restores the attachment. `cues?` requires this slot, sampled
  `socket` and sound names `started` and `complete`. Optional `effect?` can
  take `scale?` in 0.01–64. Retrieval posts at the creator's capsule centre.
- `taunt?` overrides a move while the part is hidden. Supply `priority`
  (−65535–99), `aerial` and a local `attack` row with button 4, direction
  0–9, no conditions and no ability slot (or −1).
- `wall?` uses two sampled sockets, `anchor` and `probe`, and a `reach`
  of 41–65535 for wall avoidance.

## Body attacks and health

### Strike

`strike` gives a moving body an attack. It requires `body_motion`.
Set `enabled` for the initial state, `radius` and optional `plane_radius?`
in 0.01–65535. Include `hit.Damage` and leave `HitOnlyOneFighter` false
or absent. `attack_type?` is 0–2. `clank?` enables projectile clanks.
`initial_facing?` accepts −1 or 1.

- `sustain_bounces` (0–255) controls how many rebounds keep the attack.
  A `bounce_montage?` must be a declared actor montage and needs at least
  one sustained bounce. `bounce_sound?` also needs a sustained bounce.
  `land_sound?` plays on landing. `stop_speed?` is a cutoff in 0–65535.
- `falling?` supplies `base_knock_back` and `knock_back_scaling` in
  0–65535 for descent. `direction_ticks?` samples post-move velocity for knockback
  direction and `disable_ticks?` closes attack collision. Both run after
  pickup at actor ages in 1–36000. `elemental_proof?` requires both
  iceproof and fireproof entries in `status.shared`.

### Life

`life` makes a body damageable. Set `health` (0.001–65535), `radius`,
`half_height` and optional `pickup_box?` half extents (0.01–65535).
For a separate projectile hurt capsule, supply `projectile?` with `radius`,
`half_height` and `scale` (0.01–64). Size limits apply before and after
scaling. `invulnerable_frames?` allows 0–36000. `counter_on_break?`
requires `strike`.

`reaction?` takes `choices` (1–16), `seconds` (0.001–60), `flash_frames`
(0–3600) and optional `effect?` and `sound?`. `defeat?` needs at least
one of `effect`, `voice` and `sound`. Supply each effect as `[name, scale]`
with scale 0.0001–1000. Local effect names use `$fighter_id/part`.

### Hazard

`hazard` places an independent trap. Leave off `follow`, `life` and
`strike`. Set `trigger_radius`, `hit_radius` and `hurt_radius` in
0.01–65535. Supply `hit` with the same restrictions as for `strike`.

1. `arm_delay` (0–600) must end at least one simulation frame before
   `timeout` (0.001–600) after conversion to frames.
2. The hazard reports contact (15) and snap (16). `trigger_delay`
   (0–60) controls the wait from snap to detonation (17).
3. From detonation, `hit_duration` controls damage and `destroy_delay`
   controls removal. Both are 0.001–60. Destruction must be at or after
   the end of damage.

`ground?` replaces free movement. Omit `body_motion` and provide `carry`
and a downward box probe with `start_depth`, `end_depth`, `half_width`
and `half_depth`. Values are 0.01–65535 except that the start can be zero.
The end must be deeper than the start. `bait?` requires the follow status
and sets `damage`, `base_knock_back` and `knock_back_scaling` in 0–65535.
`sounds?` accepts `contact?`, `timeout?` and, if bait is configured, `bait?`.

## Launching shots from a follower

`supply` requires `follow`. Supply `shot` as a full local shot key.
Set `initial` and `reload` ammunition (0–1024), `open` for the initial
gate and `delay` (0.001–60) between launches. A closed initial gate
waits for interruption. The creator ticks this delay even while a teammate
carries the launcher. Both the `forward` and `toward` actor montages
must contain the named `release` section.

Use `{"do":"supply","action":"forward"}` on activation (3) to start in
the creator's facing direction, or `toward` to aim back at the creator.
Use `release` on activation to jump to the section. On montage cues (10)
use `charge` to record the start time and `fire` to spend ammo and launch.

- `charge_seconds` is an increasing pair in 0–60. Interpolate between
  the two `launch_speed` values over that interval. Both speeds must lie
  inside the increasing `speed_range` pair in 0.001–65535. The time
  and speed ranges each need a gap of at least 0.001.
- `carrier_limit` (0–65535) caps inherited horizontal momentum. `slope`
  is a pair in ±1, interpolated over `speed_range`. `height` is in ±65535.
- `sounds?` takes optional `hit`, `impact`, `returned` and `reflected`
  events. Supply entries using the same shot must agree on each event.

To use `spent`, include an arming choice on the same shot's begin event,
for example `{"do":"spent","shot":{"kind":"arm","slope":0.2}}`.
Select it on begin to enable later responses. On hit or bounce use
`pop` to turn it inert once with `gravity`
(0–100), `velocity` (two signed values in ±65535) and `seconds`. On
reflection use `return` with `scale` (0.01–10), `seconds`, `damage`,
`base`, `scaling` (each 0–65535) and `slope`. Both times are 0.001–60,
both slopes in ±1.

## Spawn a child

Use `spawn` in an event response. Here a parent launches a shot from the
owner along the direction recorded on the parent. Declare `@shot:3` first.

```json
{
  "do": "spawn",
  "child": {
    "role": "@shot:3", "at": "owner", "offset": [25, 45],
    "aim": "stored", "speed": 900, "max_speed": 1400,
    "replace_latest": { "limit": 2 }
  }
}
```

Only `child.role` is required. The child begins before the next operation.

- `at` defaults to `source`. `owner` uses the current owner's position and
  facing. `offset` is a forward and upward pair in ±65535. An owner shot
  can use a sampled `spawn_socket` for the origin.
- `aim` defaults to `forward`. Choose `stick` for owner input, `motion`
  for source velocity, `target` for the resolved target or `stored` for
  the source's recorded aim. For `aim: "target"` supply a target beside
  `child` unless the event can provide one. A fighter marker can use
  `"owner"` or `{"latest":1}` (role 0). With `stored`, `aim_socket` uses
  an actor's saved point to aim again from a sampled socket. Fighter
  markers cannot use `aim_socket`.
  Supply the full lowercase socket name, for example `socket:grip`.
  `degrees` rotates the resulting direction relative to facing (±360).
- `speed` defaults to zero. `max_speed` defaults to `speed`. Both allow
  0–65535 with the maximum at least the initial speed. Any positive
  speed or maximum on a child body requires `body_motion`.
- For bodies, `creator_owner: true` retains the creator as owner after a
  reflection. A negative `attack_tag` (−32768..−1) gives a body an attack
  identifier independent of the current fighter attack count.
- For shots, `replace_latest` evicts the newest eligible shot when the pool
  reaches `limit` (1–32). Include up to 31 distinct other local shot keys
  in `also?` to share the limit. Use socket placement and replacement
  while the creator still owns the shot. If the newest shot is the
  source itself, the engine skips this spawn.

## Aim, launch and steer

`steer` acts on the live source. Put the target selector beside `steering`.
For example, after saving a live reference in slot 0, steer a shot toward
a point 25 units above that actor.

```json
{
  "do": "steer", "target": { "saved": 0 },
  "steering": { "kind": "home", "offset": [0, 25], "magnitude": 2300 }
}
```

Each kind below runs when selected. Only `home` continually samples the
target during movement. Use one response to initialize and a separate
step response to update. `aim`, `target` and `arc` share stored direction
and timing fields. Finish using that state before switching modes.

`bounce`, `return` and positive-magnitude `home` need a target.
So do `capture` without `point` and `target` without `ahead`. Only event
kinds 4–7, 15 and 16 can supply the default target.

### Bodies and shots

- `capture` stores the selected target or its absence in `slot` (0–3).
  `point?` supplies an initial world point in ±65535.
- `aim` starts from facing-relative `start` (vector length 0.01–2).
  Supply `limits` as two angles relative to that vector and `speed` as
  degrees per second (0–65535). Use `reset: true` to initialize, then
  omit `reset` while following the stick. Optional `trace?` holds
  `[near, far, low, high]`, distances in 0–65535. The wall probe runs
  from near to far. Its weight falls from low to high and is zero on a
  miss. Require near < far and high − low ≥ 0.001.
- `target` records a direction to a root plus `offset` (±65535 per axis).
  `socket?` changes the origin to a sampled owner socket. `ahead?` supplies
  a fallback distance in 0.001–65535. `speed?` launches immediately.
  `aim?` takes `[base, low, high]` to drive the owner's pose.
- `launch` uses `speed` and the recorded direction. `from_target: true`
  reads a live actor of the same creator. Use a saved or latest actor,
  or an event that can supply an actor. A fighter owner, reflection
  target or tether hit target cannot supply stored aim.
  `socket?` aims again from a current socket toward a stored point.
  Both launch speeds are 0–65535.
  On bodies, either way of applying a speed requires `body_motion`.
- Body only, `retire` checks the creator's montage at exactly `at_age`
  (1–65535, counting the first body step as 1). Run it last on each step. The
  body survives that check only in one of 1–16 distinct fighter montages
  in `unless`. `include_blend_out?` also accepts a fading montage.

Use angles in ±180 for aiming. Equal limits let `aim` turn freely. Otherwise
separate limits by at least 0.001. `aim` turns toward the stick octant
and holds on neutral or opposite input. The owner's last pose sample
persists after the aiming actor ends.

### Shots only

- `drive` applies `acceleration` (±65535). Supply `turn?` (0–65535)
  to steer with the stick. `aim?` is `[low, high, full_speed]` where
  full weight is reached at a speed in 0.001–65535.
- `arc` samples a cubic curve from 2–64 `keys` of
  `[seconds, value, arrive_tangent, leave_tangent]`. Begin at time zero,
  increase by at least 0.000001 and end by 600. Values are in ±16,
  tangents in ±65535. `reset: true` captures facing and samples time zero.
- `home` uses `offset` (±65535) and `magnitude` (0–1000000). A positive
  magnitude enables homing even if the selected target is missing.
  Acceleration requires a live target other than the shot itself.
  Zero magnitude clears homing and the target.
- `return` uses `lift` above the target displacement and `gravity` (zero
  or 0.001–100) to estimate flight time. Subtract `lead` from horizontal
  distance and floor horizontal speed at `minimum`. Each of `lift`,
  `lead` and `minimum` is in 0–65535.
- `bounce` uses `speed` as a pair, horizontal toward the target (0–65535)
  and signed vertical (±65535). Both `bounce` and `return` clear homing
  and accept `disable_hitbox?` and `flight?`. That pair sets actual gravity
  scale (0–100) and bounciness (0–1) for a bouncing projectile.

## Shot deadlines and impact

Use `{"do":"flight","flight":{"kind":"tick"}}` on step to apply deadlines.
The clock is projectile movement age. Pauses delay those deadlines.

- `arm` initializes once. Supply `open`, `bounces` (1–1024), `ticks`
  (1–3600) and `gravity` (0–100). At expiry the gate opens and gravity
  changes. `count_bounce` decrements the count only while open.
- `reflect` restores the count, applies `gravity` and schedules `delayed`
  gravity after `ticks` using the same bounds. Another reflection keeps
  any pending deadline and value. `aimable` sets `enabled` for aimed
  reflection. `lifetime_once` sets `seconds` (0.001–60) once.
- `block` saves the event target in reference 3 on kinds 4–7.
  `disable_collision` turns
  collision off. `end_bounce` marks a bounced projectile ended.
  `stop_and_destroy` must run last. End sees the incoming velocity.

`spread` maps a full shot key to a `child` shot key and 1–8 `launches`.
Each row has `degrees` (±360) and `rise` (±65535). `fan` fires the group
in order once, preserving speed. Children from `fan` cannot fan again.

`blasts` maps a full shot key to at most eight radial hit alternatives.
Each has `radius` (0.001–65535), a nonzero `direction` (along travel and
up, both components in ±1) and `hit`. Omit `KnockBackDirectionVector`.
`blast` selects a zero-based `index`. Use `ignore: true` to spare a saved
blocker.

Use `fuse` with a numeric shot key for feedback tied to a thrown
projectile. Include at least one of `looping`, `bounce`, `impact` (event
names) and `explosion` (an array with the effect name and two scales,
before and after reflection, from 0.0001 to 1000). The loop belongs
to the individual projectile and ends when that projectile goes away.

## Specialized shot behavior

Choose at most one of `fuse`, `pilot`, `relay`, `tether` and `volley` per shot.
Each uses the numeric role key. Keep ordinary shot settings such as
movement, bounce and reflection in the [declaration](actors.md).

### Pilot

`pilot` steers automatically after movement and before the guest step
while the creator plays any of 1–32 distinct fighter montages in
`control`. Reflection releases control. Supply `turn` (positive, at most
65535), `acceleration` and optional `aim?` as in `drive`.
`accelerate_after` and `sphere_after` are delays in 0–3600 ticks.
`lifetime` (0.001–60) runs independently of reflection. `radius` is
0.01–65535.

- `collision?` reacts to a new owner overlap after `after` (0–3600 ticks).
  Give it a fighter `montage` outside `control` and a `hit` with
  `ForceKnockback` true and `BaseKnockBack` present.
- `reflected?` requires a reflectable shot. Supply a triple of damage,
  base knockback and scaling in 0–65535. It updates clanks and area
  hits while direct contact retains the parent's scaled hit.

### Relay

`relay` runs automatically after begin operations. Set the home target
during begin if using `guidance?`. At `aim_tick` the shot aims down.
At `boost_tick` homing changes to `magnitude` in 0–1000000. A missing
initial target ends the shot at `missing_tick`. All three are ages in
1–3600. Set `pause_ticks?` (0–3600), `reflect_scale?` (0.01–100) and
`reflect_sound?` as `[event, delay_ticks]` with a delay of 1–3600.

Use `{"do":"pulse"}` on end (9) for an area hit of `radius` 0.1–4096.
The default uses the shot hit and skips its last direct victim. Choose
at most one override.

- `impact` uses overlaps, a supplied `hit` and incoming direction with
  `minimum_vertical` in 0–1.
- `contact` checks a `radius` of 0.1–4096 against `bodies`, a map from
  1–32 local body numbers to one or two `[radius, half_height]` capsules
  each (0.1–2048). Supply `damage` as a triple like `pilot.reflected`,
  `effect_scale` in 0.01–100 and optionally an actor `montage?`.

Both `pilot` and `relay` accept `feedback?` with optional `launch` and
`impact` sound names, `explosion` as `[effect, scale]` (0.0001–1000)
and `looping` as `[tag, start_event, stop_event]`. Use different start
and stop events, both package events or both indexed. Labels must be
nonblank, up to 192 bytes, without `#` or controls. Use only ASCII
letters, digits, underscores and hyphens for the tag and for package
event names starting with `pkg_` (5–96 bytes including prefix).

### Tether

`tether` responds to activation once when condition 0 is set. With
condition 0 clear, condition 1 requests destruction instead. A successful
activation applies the impact, stops movement and schedules return.

- Set `health` and `grab_radius` (0.01–65535), `gravity` (±1000),
  `launch_speed` (0–65535), `pull_exit_speed` and `return_height`
  (±65535). Set `damage_delay`, `gravity_delay`, `arena_delay`,
  `pull_seconds` and `return_delay` in 0.001–60.
- Name a fighter montage `section`. List distinct numeric roles in
  `bodies`. Each needs both `follow` and `body_motion`. A nonempty
  list or `recover_attachment` set to true requires `attachment`.
- `return_range` and `impact.range` are distance pairs in 0–65535
  increasing by at least 0.01. `return_seconds` is a nondecreasing pair
  in 0.001–60. Return time extrapolates outside the range and must be
  positive at distance zero.
- `impact` needs `radius` (0.01–65535), `range`, `scaling` (two values
  in 0–65535), `far_at` and `close_damage` (0–1), `close_knockback_loss`
  (0–65535), `hit` and `pull_hit`. Both hit records need `Damage` and
  `BaseKnockBack`. Optional cues are `close_audio`, `end_audio`,
  `bounce_audio` as `[event, speed]` (0–65535), and `shock_fx` and
  `end_fx` as `[effect, scale]` (0.01–64).

### Volley

`volley` links a rally to 1–32 distinct follower roles in `bodies`.
To use the operation, include `{"do":"volley"}` in a begin choice on
the same shot. Select that choice on begin. To set a receiver, put
`home` before `volley` in the choice and select a follower with `latest`.
Use `volley` again on fighter hit (6), bounce (8) and end (9) to handle
contact and cleanup. `idle_homing?` sets the initial homing flag when
there is no target. An initial range check uses `spawn_reach` (0–65535)
separately from later physical overlaps.

- `windows` names a `racket` and optional distinct `serve?` window in
  actor montages. Shots sharing a follower must use identical windows.
  Declare `loop_montage` and `swing_montage` as actor montages.
- Set `contact_box` half extents, `capsule` as `[radius, half_height]`
  and `swing_radius` in 0.01–65535. `swing_z` is in ±65535.
- `swing` and `reflected` each need `damage`, `base`, `scaling` in
  0–65535 and a `direction` pair of length 0.01–2.
  `returning` and `rebound` are steering records with `kind` set to
  `return` and `bounce` respectively. Supply `max_bounces` and
  `reflected_bounces` in 0–255.
- `scale`, `carried_scale` and `carried_hit_scale` are in 0.01–16.
  Optional events are `bounce_sound`, `return_sound`, `reflected_sound`
  and `hit_sound`.
