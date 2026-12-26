# Scripted actors

Use a scripted actor for a projectile or an independent body in a
[full simulation](../fighter-format.md#full-simulation-packages). The game
owns movement, collision and lifetime. An optional `fighter.wasm` can use
events to select responses listed in `simulation.json`. All roles, moves,
montages and script bindings belong to this package. You need no other
fighter's data or code.

## Example

Add these entries to `objects.bodies` and `decisions`. A shot leaves one
short-lived body where it ends. The body remembers its first activation
in a word, then destroys itself on the next activation.

```json
{
  "objects": {
    "bodies": {
      "@shot:0": {
        "settings": {
          "MaxLifetime": 1.5, "EnableProjectileMovement": true,
          "HitBoxOn?": true, "HitBoxDamage": {"Damage": 3}
        },
        "components": {
          "Capsule": {"BodyInstance": {"CollisionProfileName": "ProjectileNavPlatform"}},
          "HitBox": {"AttachParent":"Capsule", "ComponentTags":["HitBox"], "SphereRadius":16},
          "HitBox2D": {"AttachParent":"Capsule", "ComponentTags":["HitBox2D"], "CapsuleRadius":16},
          "HurtBox": {"AttachParent":"Capsule"},
          "ProjectileMovement": {"ProjectileGravityScale":0},
          "Comp_Actor_Destructible": {"IsProjectile":true}
        }
      },
      "@body:1": {
        "settings": {"MaxLifetime": 4, "Die With Instigator": true},
        "components": {}
      }
    }
  },
  "decisions": {
    "events": [
      {"role":0, "kind":9, "choices":[[{"do":"spawn", "child":{"role":"@body:1"}}]]},
      {"role":1, "kind":3, "choices":[
        [{"do":"word", "index":0, "value":1}],
        [{"do":"destroy"}]
      ]}
    ]
  }
}
```

Put a state notify `AnimNotify_Spawner_C` on a fighter montage with
`p` set to `{"ActorClass":"@shot:0","InitialSpeed":900}`. Give a later
move an `AnimNotify_ActivateSpawned_C` state with
`{"SpawnedActorClass":"@body:1","ActivateLastObject":true}`.
Use the following imports and callback in your [ABI 1 script](../fighter-format.md#script-bindings).
This Wasm text excerpt assumes the regular exports and name bindings.

```wat
(import "mvs_v1" "actor" (func $actor (param i32) (result i32)))
(import "mvs_v1" "act" (func $act (param i32)))
(func (export "on_actor") (param $kind i32) (param $role i32) (param i32 i32)
  (if (i32.and (i32.eq (local.get $role) (i32.const 0))
               (i32.eq (local.get $kind) (i32.const 9)))
    (then (call $act (i32.const 0))))
  (if (i32.and (i32.eq (local.get $role) (i32.const 1))
               (i32.eq (local.get $kind) (i32.const 3)))
    (then (call $act (call $actor (i32.const 12))))))
```

## Declare and spawn roles

Use `@shot:N` or `@body:N`, with N a decimal integer from 0 to 52 without
leading zeros. Give each number to one role across both kinds. The loader
scopes names to your package. Leave out class paths, suffixes and
interface lists. A role's optional `parent` must be another declared
role of the same kind. The chain must be acyclic. A child matches its
parent's spawn limits and activation queries, and keeps its own settings
and callbacks. Keep the existing `actions` table for the
fixed roles only. A local shot or body requires `decisions`. Use
`"decisions": {}` for actors controlled entirely by their settings.
Only a nonempty `decisions.events` list requires an `on_actor` export.

Both kinds need `settings` and `components`. Shared optional settings include
`MaxLifetime` (0.001–60 seconds), `NumberOfActorsAllowed` (1–32),
`Die With Instigator`, `DestroyOnExitedArena?`, `ForceSpawnPositionInsideBlastBox`
and `ReceiveChargeValuesFromInstigator`. To spend an ability on spawn,
set `TriggerAbilityOnSpawnIndex` true. `TriggerAbilityIndex` requires
that flag and a declared slot in `motion.abilities` (0 to 63). It defaults
to slot 0.

A body can leave `components` empty. Its optional
`Comp_Pawn_PassiveBuffManager` takes ordered `Buffs` rows with `BuffSelf`
true and `Buff` set to `Buff_Elemental_Fireproof_C` or
`Buff_Elemental_Iceproof_C`. Set `RoundExitClock` in the body's settings
to round the interval timer to a 32-bit float after every arena check.
Placed hazards use their own timer. Add movement or collision with
[components](components.md) keyed by role number in `decisions`,
for example `decisions.body_motion["1"]`.

A shot needs `Capsule`, `ProjectileMovement` and the three settings
`HitBoxDamage`, `HitBoxOn?` and `EnableProjectileMovement` shown above.
An inert timer may use an empty damage object with both flags off.
Include `HitBox` for attacks other than `PointHit`, `HitBox2D` with `Supports2DHitboxes`,
and both `HurtBox` and `Comp_Actor_Destructible` with `TakesDamage` or
`CanBeReflected`. The
[property list](../../crates/mvs-sim/src/package/full/objects/scripted.rs)
and [hit fields](../../crates/mvs-sim/src/package/full/objects.rs) give
the accepted names and ranges. Unknown fields and undeclared buff grants
fail loading.

- Radii and half heights run from 0.01 to 65535. `CapsuleRadius` and
  `CapsuleHalfHeight` default to 22 and 44 on the root. Keep the half
  height at least the radius. `ProjectileNavNoPlatform` requires
  `"CollisionResponses":{"ResponseArray":[{"Channel":"Platform","Response":"ECR_Ignore"}]}`
  inside `BodyInstance`. Pair `NoCollision` with
  `"CollisionEnabled":"ECollisionEnabled::NoCollision"`.
- Attach both hit shapes and the hurt shape to `Capsule`. They use
  fixed collision profiles. Give each hit shape only its own name as
  a tag. Only the Z offset of `HurtBox` may be nonzero. Keep `IsProjectile`
  true. Enabling `TakesDamage` requires `Health` from 0.001 to 65535.
- `ProjectileGravityScale` accepts −1000 to 1000. `Bounciness`, `Friction`
  and `MinFrictionFraction` accept 0 to 1. Use `bShouldBounce` to bounce.
- Only a shot with `CanBeReflected` true can set `InitialLifeSpan`
  (0.001–60 seconds on reflection) or reflection angles. Supply
  `CanAimReflect`, `MinReflectAngle` (−180 to 0) and `MaxReflectAngle`
  (0 to 180) together.
- Set `PointHit` and `HitBoxOn?` to true for a zero-radius hit at the
  shot's origin. A point can hit inside another actor's hurt shape.
  Omit both hit shapes, `HitForward` and `HitBoxScale`. Leave `GrowRadius`
  and `Supports2DHitboxes` off.
- Other options include `PolymorphScaleUp?`, `ProjectileAttackType`
  (0–4), `AllyDeflectBufferDuration` (0–600 seconds), `Ak Death Location`
  (event name), `Death VFX Offset` (XYZ) and `DeathVFXRotation`
  (`Pitch`, `Roll`, `Yaw`). Use uniform XYZ values from 0.0001 to 1000
  for `HitBoxScale` and `DeathVFXScale`.

Use `ActorClass` on a spawner or conditional spawner. Bodies take only
a YZ translation, unit scale and zero initial speeds and direction. Omit
the socket, attachment and aiming. Shots take speeds from 0 to 65535,
a planar `InitialMovementDirection` (X zero, Y and Z from −1 to 1) and
uniform scale from 0.001 to 1000. A named socket must exist. An attached
shot follows that socket or the fighter when the socket is omitted. Leave
aiming and reflection off while attached. On the spawner, `LifetimeSeconds`
overrides the shot lifetime for this launch only (0.001–60 seconds).

### Shot timing and end spawns

An independent shot with `GrowRadius: true` samples both collision radii on
the existing cubic curve from 20% to full size over 0.35 seconds. The
first sample runs on the first projectile tick. Scaling is relative to
the current base radii. `HitVoice` (an alias) and `HitVoiceChance` (0–1)
together request one voice roll on enemy contact before destruction,
using the current owner's random stream. Omit `HomingCallsAbility` when
setting these two fields.

Set `HitDelay` (0.001–60 seconds) on an independent shot to delay arming
its active hit box. Set `EndOnOwnerKnockback` true to end the shot after
movement when its owner takes knockback. A reflection starts tracking
the new owner. `HitForward` offsets the hit box along the shot's
facing (−65535 to 65535 units). Set `DurationToGravity` in seconds and
`Projectile Gravity Scale` together for a delayed gravity change. A true
`QueueEndSound` places the `Ak Death Location` cue after pending owner
sounds. `DeathVFX` names the end effect.

An optional `end_spawn` beside `settings` can launch one local shot or
drop one local pickup. For example, use
`{"role":"@shot:2","chance":0.5,"direction":[1,0],"offset":[0,20],"speed":300,"max_speed":600}`.
The shot starts at the source's final position plus the world XY offset.
Direction is forward and up (each −1 to 1). Speeds are 0–65535 and each
offset is −65535 to 65535. Omitted values default to zero. A pickup uses
a fixed impulse and accepts either `inherit_scale:true` or a uniform
`item_scale` from 0.0001 to 1000 (default 1). A reflected shot can launch
a child for the new owner with the original package's class and creator.
Only the creator can receive a pickup or a child with owner-local markers.

Both `role` and `chance` are required. The spawner's `EndSpawnChance`
overrides the probability for one launch. Both values are 0–1. Zero
skips the random draw. Positive chances use the shared death roll after
the shot's end effects. Chains must be acyclic and at most four launches
long. The same limit applies to nested end spawns per creator. All
launches count against the usual live actor budgets.

For a timer that rolls on its first actor tick, set `first_step` to true
inside `end_spawn`. Movement runs first. The timer then ends and the
child takes its first step in the same pass. A normal one-frame
`MaxLifetime` expires one pass later. Use an independent shot with
`NoCollision`, no active hit box, damage, reflection or owner knockback
trigger, and a local shot as the destination. Omit `LifetimeSeconds`
on this timer's spawners. `EndSpawnChance` still overrides the roll.

### Activation and aiming

To activate an existing role, set `SpawnedActorClass` and enable
`ActivateAllObjects`, `ActivateFirstObject` or `ActivateLastObject`.
`ActivationConditions` writes up to eight distinct slots before the event,
for example `[{"ConditionNumber":2,"ConditionValue":true}]`.
Use `Conditions` for the notify's guards.

`ProjectileAimer_C` is a special activation target for a queued begin
inside an earlier, still active `AimOn` shot spawner with `AimType` 0 or 3.
Use all or last there. One later `AnimNotify_ConditionalSpawner_C` with
a guard in `Conditions` may override that shot. In this case queue both
spawners and keep both windows open through activation. The later shot
takes priority if its guard passed at begin. Use
`ChargeAffectsInitialSpeed` with `ChargeSpeedMultiplier` for a shot whose
speed increases or decreases with charge.

### Single target homing

On an unattached moving shot, set `components.ProjectileMovement.bIsHomingProjectile`
to true, and add `HomingAccelerationMagnitude` there and `LocalMinDistance` in
`settings`, both in 0–65535. After one movement tick the shot selects the
nearest living enemy strictly inside that distance from the owner. Ties use
fighter order. `TargetFrontOnly` in settings rejects targets behind the owner.
The movement component's `MaxSpeed` sets the speed limit after the search,
including a search with no target. An ally hit or reflection clears the lock.
The regular shot lifetime still applies.

To slow an independent shot briefly after launch, set both
`ProjectileMovement.StartSpeedFactor` (0.125 to 1) and
`StartSpeedSeconds` (0.001 to 60). The shared speed effect restores
the speed by the inverse factor when it ends. For a delayed reversal
instead, use `ProjectileMovement.ReverseAfterPause` (0.001 to 60
seconds) on an independent shot. The reversal pauses its motion and
lifetime while the timer runs. The two launch options are exclusive.

Optional `HomingCallsAbility` requests the owner's generic ability voice
on enemy hit with probability 0.1.

### Projectile sounds

On a homing shot, `settings.HomingLoop` starts a loop at spawn and stops
it on the first enemy hit or when the shot ends. The optional `HomingStop`
event plays on that first hit.

On any shot, set `settings.FlightLoop` to a [sound event](../fighter-presentation.md#sound)
to play a loop from spawn through impacts until the shot ends. The optional
`FlightStop` event plays at that point. Choose at most one loop per
shot across `FlightLoop`, `HomingLoop` and `decisions.fuse[N].looping`.

Use `SpawnSound` and `EndSound` for one-shot events at spawn and final cleanup.
`BounceSound` plays at a bounce, optionally with a second event in `BounceLayer`.
Set `BounceDelay` to wait 0–255 actor ticks. A subsequent bounce restarts the
delay. Both sounds play at the shot's current position when the delay expires.

### Pickup items

Add up to eight [items](../../crates/mvs-sim/src/package/full/items.rs)
to the root of `simulation.json`. Use `@item:0` for the first entry.
For example, set a shot's `end_spawn` to `{"role":"@item:0","chance":1}`
to drop this pickup when the shot ends. Only the creator can consume it.

```json
{
  "items": [{
    "life": 6, "radius": 35, "damping": 4, "gravity": 1,
    "reach": 50, "offset": 10, "limit": 2,
    "armor": [3, 2], "refill": 0
  }]
}
```

Set the idle `life` to 3.01–60 seconds, collision `radius` to 1–500 cm,
linear `damping` to 0–50 and `gravity` multiplier to 0–10. Give the
pickup sphere a `reach` of 1–600 cm and a vertical `offset` of −600 to
600 cm. Set `limit` to 1–32 live pickups of this kind.

Optional `armor` replaces this pickup's temporary health with 0.001–100
points for 0.001–60 seconds. `refill` restores a charge and restarts the
ammo timer of a declared ability slot, numbered from zero. Set
`velocity_buffs` to true for projectile speed and reversal effects on
the item. With those effects enabled, `launch_speed` sets its speed
along the initial direction, from 0 to 65535 cm/s. Omit it for the
usual speed effect or set it to zero to cancel the initial impulse.
`reverse_after_pause` sets how long the item stays still before
reversal, in seconds from 0.001 to 60.
`expire_sound` names a sound event.

### Sticky explosives

Declare `@satchel` in `objects.bodies` to launch a sticky explosive.
It can attach to a fighter and detonate on a hit, on activation or after
five seconds. This example shows the required fields.

```json
{
  "@satchel": {
    "settings": {
      "BlastRadius": 240, "MaxKnockBackY": 350, "MaxKnockBackZ": 450,
      "GravityIncrementRate": 0.1, "GravityIncrementValue": -35,
      "TerminalVelocity": -2000, "HitBoxDamage": {"Damage": 1}
    },
    "components": {
      "radius": 25, "attach_radius": 30, "hurt_radius": 20,
      "exit_radius": 24, "root_scale": 2, "attach_scale": 0.5
    }
  }
}
```

- Use a blast radius of 0.01–65535 cm and maximum knockback of 0–65535
  per axis. The gravity increment runs every 0.001–60 seconds. Its value
  and terminal velocity each range from −65535 to zero.
- Set all four radii in cm from 0.01 to 4096 and both scales from 0.001 to
  16. The hurt radius uses `root_scale`. The attachment radius uses both
  scales. Keep each scaled radius at or below 65535.
- Pair `TriggerAbilityOnSpawnIndex` set to true with a declared
  `TriggerAbilityIndex`. Enabling `CanProjectileClank` requires
  `ProjectileClankHitbox`. See the [complete list](../../crates/mvs-sim/src/package/full/objects/satchel.rs).
- Spawn it with `ActorClass` set to `@satchel` and leave `AttachToActor`
  off. Activate it with `SpawnedActorClass` set to `@satchel` and omit
  `ActivationConditions`. Bind its [mesh](../fighter-presentation.md#pose-equipment-and-actors)
  and [effects](particles.md#curves-and-attachments) in `presentation.json`.

## Choose a response

Each `decisions.events` entry binds one `role` number and one `kind`.
Omit `role` only for fighter markers of kind 10 or 11. The script sees
`on_actor(kind, role, slot, generation)`, with four signed 32-bit integers.
The last two identify the source in its arena. A fighter marker uses
role −1 and the fighter's handle. Use the generation with the slot.

| Kind | Event | Event target |
| --- | --- | --- |
| 1 | Begin | None |
| 2 | Actor step | None |
| 3 | Activation | None |
| 4 | Shot reflected | New owner, if any |
| 5 | Blocked | Blocker |
| 6 | Hit | Actor hit. Tethers and active volleys use the enemy player hit callback |
| 7 | Damage received | Causer |
| 8 | Shot impact or strike rebound | None |
| 9 | End | None |
| 10, 11 | Marker point or window start, window end | None |
| 12, 13, 14 | Actor montage blend out, completion, interruption | None |
| 15, 16, 17 | Hazard contact, snap, detonation | Other actor, optional trigger, none |

Kind 4 needs a reflectable shot. Kind 8 needs a shot or a body with
`strike`. On an actor, kinds 10–14 need at least one actor montage and
kinds 15–17 need `hazard`.

Bind up to 512 distinct pairs. Each listener accepts up to 256 choices
of 1–8 operations each. Omit `choices` to observe only. Read `actor(field)`
and update private script words in the callback. Return without calling
`act` to do nothing else, or call `act(index)` once. Zero selects the
first choice. The index must exist on this listener. Other commands,
duplicate choices, invalid indices and using these imports outside
`on_actor` fault the script.

For named events, list up to 256 distinct nonempty names in
`decisions.cues` (up to 256 bytes each, no control characters).
Use `NotifyName` on a `BranchingPoint` notify of class
`AnimNotify_PlayMontageNotify` or `AnimNotify_PlayMontageNotifyWindow`.
Each montage allows 32 marker events, counting a window twice.
`timeline.actor_montages` has its own names, even if a fighter montage
shares one. Set `blendIn` to zero. Use up to 128 actor montages with up
to 128 notifies each, 4096 total. Besides markers, actor montages accept
only queued `Ak_OneShot_C` and `AnimNotify_PlayVFX_C`.

## Write operations

Put each operation in an object with a `do` string. The
[component guide](components.md) covers nested payloads, including child
spawn, steering, flight and equipment. The [validator](../../crates/mvs-sim/src/package/full/decisions.rs)
checks each choice even if the script never selects it.

| `do` | Other keys and requirements |
| --- | --- |
| `word` | `index` 0–5 and signed 32-bit `value` on this actor |
| `remember`, `forget` | `slot` 0–3. Store the event target or clear a reference |
| `spawn` | `child` with a declared `role` string, optional `target`. Allowed on fighter markers and at end |
| `steer` | `steering` with a supported `kind`, optional `target`. Needs a live actor. Body `retire` goes last |
| `flight` | `flight` with a supported `kind` on a live shot. Put `stop_and_destroy` last |
| `launch`, `speed_limit` | `velocity:[x,y]` within ±65535 per axis, or `speed` from 0 to 65535. Needs a live body with `body_motion` |
| `attach`, `release`, `pickup` | Live follower. Attach to the fighter event target, detach or retrieve. Put `pickup` last |
| `set_equipment`, `cooldown` | Boolean `attached` for the first, no argument for the second. Require equipment or its cooldown respectively |
| `play` | `montage` from `timeline.actor_montages` on a live actor |
| `fan`, `blast` | Shot with `spread` or `blasts`. Blast takes a zero-based `index` and optional `ignore:true` to exclude its blocker |
| `volley`, `pulse` | Matching volley on kinds 1, 6, 8 or 9, or relay on kind 9 |
| `supply` | Follower supply `action` of `forward`, `toward` or `release` on kind 3, `charge` or `fire` on kind 10 |
| `spent` | Shot payload `shot` with `kind` of `arm` on 1, `pop` on 6 or 8, `return` on 4 |
| `destroy` | Live actor, last operation only |

A live actor operation cannot run on kind 9. Each `target` resolves when
its operation runs. The default `"event"` passes the event target.
Only kinds 4–7, 15 and 16 can supply one. Use `remember`, `attach`
and flight `block` only on such events. For `spawn` and `steer` on
other events, select a target explicitly if the operation needs one.
`"owner"` means the script's fighter, even after reflection.
`{"saved":2}` uses reference 2 on this actor. Fighter markers have
no saved references. Gone bodies and shots
resolve to none. A saved fighter must still be a player and can span
stocks. `{"latest":5}` scans the creator's spawn list newest first for
a live actor it created in role 0 or 2. Use a nonzero unsigned 53-bit
mask with bit N for each declared role N you want to match. A missing
target can prevent an operation that needs it.

## Read the snapshot

Each actor starts with six zeroed words and four empty references.
These stay with the instance, separate from the fighter's script words.
`actor(i)` returns a signed 32-bit integer frozen at callback entry.
Flags are 0 or 1. Read fields marked *bits* with `f32.reinterpret_i32`
in Wasm. Missing component values start at zero. Fighter markers have
no actor state and leave fields 9–31 zero except the hitstun bit.

| Field | Value |
| --- | --- |
| 0, 1, 2 | Target type (0 fighter, 1 projectile, 2 world actor), slot and generation. All −1 for absent or other types |
| 3 | Zero-based cue index of the marker name or actor montage name, −1 if unlisted or absent |
| 4 | Creator's fighter slot |
| 5 | Creator's equipment attached |
| 6 | Creator's pull perk active |
| 7 | Split perk active for the shot's current owner, otherwise for the creator |
| 8 | Creator's facing override active |
| 9 | Actor age in actor steps |
| 10 | Last damage amount stored on the actor, *bits* |
| 11 | Activation conditions in bits 0–7 and creator in hitstun in bit 8 |
| 12–17 | This actor's six writable words in index order |
| 18, 19, 20 | Steering direction X, Y and axis, *bits*. With supply these become ammo, delay ticks (−1 closed, 0 ready) and side |
| 21 | Steering control flag |
| 22, 23 | Steering start or captured point X and Y, *bits* |
| 24, 25 | Steering clock and trace alpha, *bits* |
| 26, 27, 28 | Flight gate open, bounces left, reflected. On hazards these are baited, gated, active |
| 29 | Body bounce count or shot child flag |
| 30 | Body grounded or shot spread used |
| 31 | Body carrier's fighter slot or shot owner's fighter slot, −1 if absent |

## Order, limits and cleanup

The fighter's spawn requests run before the projectile pass, then the
body pass and projectile hit detection. Each actor advances its mesh
after its own step. A moving shot delivers step after movement. Hit pause
can skip the step. Bodies run strike preparation, motion, strike contact,
following, delayed strike work, life and hazard before step, then check
expiry. Components may handle a contact or end the actor first.

The callback returns before the host runs any chosen operations.
The host applies them in order. A spawn runs the child's begin hooks
immediately. A child can step this tick if its pass still reaches it.
A refused spawn or missing target leaves earlier operations in effect.
Ending the source stops its remaining ordinary operations. End runs at
most once, with the last transform available.

With two responses already running for one creator, further ordinary
events wait in order for that fighter's next service pass. The queue
holds 64 events and drops excess entries. Service skips stale sources
and dead targets. End stays synchronous while the actor still exists.
At three active responses the host skips further end callbacks.

Each fighter has 32 live slots shared by shots, bodies and spawned
items. Items count against their spawner. A scripted actor still runs
its creator's script after reflection and counts once for each distinct
creator and current owner. If either budget is full, the game refuses a spawn or
transfer that needs another slot. A lower `NumberOfActorsAllowed` limit removes the oldest
matching actor in the owner's spawn list when exceeded.

A package with empty `decisions` can set `settings.ContactProbe: true`
on a stationary shot to sense contact. Each owner has 64 additional
live slots and 64 queued requests for these shots only. Ordinary
requests stay capped at 32. The usual hit order, destruction, marker
rules and lifetime still apply. Use the following restricted settings.

- Set `MaxLifetime` to 0.001–0.02 seconds, `NumberOfActorsAllowed` to
  1–16 and `HitBoxOn?` to true. Set `EnableProjectileMovement` and
  `CanBeReflected` to false. Use only `Damage: 0` and
  `HitEachActorOnlyOnce: true` in `HitBoxDamage`.
- Provide one `On Hit Buffs.OnHitBuffs` row for a local marker without
  speed, charge or burst. Set `ApplyBuffSelf?` true, the hit, ally,
  enemy and require-hit flags false, `StackCount` 1 and
  `BuffDuration` 0.001–60 seconds.
- Use only a `NoCollision` capsule with explicit radius and half-height
  up to 100, a `HitBox` sphere of radius up to 100 and stationary
  `ProjectileMovement`. Use a direct `AnimNotify_Spawner_C` with
  zero speed, no socket or attachment and uniform scale up to 8.
  Probes cannot have a parent, children, activation or launch overrides.

All callbacks share the fighter's tick budget. With any selected
scripted actor role or helper, each script gets 393,216 work units,
2,048 scalar accesses and 256 commands. Otherwise the limits are
32,768, 256 and 256. A marker-only binding does not raise them.
A failed call consumes work and discards its staged writes and choice.
Three overrun ticks in 60 ticks disable the script. A trap or invalid
call disables it immediately.

Rollback restores actor state, handles, words, budgets and queued
events with the match. Stock reset clears pending decisions and applies
the script's word reset policy. `Die With Instigator` cleans up actors
in the resetting fighter's spawn list. Disabling a script blocks new
scripted spawns, clears pending events and schedules its surviving
actors, including reflected shots, and follower grants for cleanup.
A full reset suppresses end responses and starts a fresh script.
