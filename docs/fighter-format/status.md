# Status effects and perks

Use `status` in a [full simulation](../fighter-format.md#full-simulation-packages)
to declare effects before granting them. Include `shared` even when empty.
List the shared classes you use from the
[accepted set](../../crates/mvs-sim/src/package/full/status.rs).
The optional `perks` map accepts up to 64 local perk IDs of 1–80 ASCII
letters, digits, underscores or hyphens. Give each perk one entry in
`buffs` and set `spawnOnAllies` to false. The examples below show the
contents of `status` unless they specify a nested field.

## Local statuses and conditions

Use `status.markers` for personal state shared by attack selection, notifies,
projectiles and perks. The keys are `@mark:0` through `@mark:63`, in decimal
without leading zeros. Each marker has a single stack and clears on defeat.
Use its class in a self-only grant or removal notify, a self-only contact of a
non-reflectable shot, or a perk's one owner-only grant.

```json
{
  "shared": [],
  "markers": {
    "@mark:0": {"blockers": ["@mark:1"]},
    "@mark:1": {"breaks": ["@mark:0"], "replace": true, "charge": 1.25}
  },
  "perks": {"opening": {"buffs": ["@mark:0"], "spawnOnAllies": false}}
}
```

By default reapplying a live marker leaves its timer alone. `replace` removes
the old instance first. `refresh` uses the ordinary longer-duration refresh rule
when replacement is off. `blockers` prevent the grant and `breaks` lists the
local markers to remove on grant. A blocked grant can still clear the listed
markers, for example when a perk grants it. Keep each list free of duplicates.
Declare up to four `speed` factors and four `charge` factors, each in 0.5–2.
All boolean options default to false.

Use `@has:N` and `@lacks:N` for presence or absence of that live marker,
`@visible:tag` and `@hidden:tag` for a declared submesh, and
`@equipped:tag` and `@unequipped:tag` for equipment membership independent
of visibility. Equipment tags need no corresponding submesh. Tags use
1–64 lowercase ASCII letters, digits or underscores. `@hold_full` checks the
active hold's full flag. `@last_not_item:N` is true unless the last live
actor in this fighter's spawn list is its own pickup `@item:N`. This includes
an empty list. Share these conditions with the
[HUD](../fighter-presentation.md#hud-and-menus) to display current state.

## Timed effects on another fighter

Declare `status.effects` under `@effect:0` through `@effect:15`. An effect
on another fighter is scoped to the granting package. In a melee hit's
`OnHitBuffs.OnHitBuffs`, set `AppliedBuffs` to the role, enable the hit and
enemy flags, and disable self and ally flags. A plain timer needs
`BuffDuration` in 0.001–60 seconds. `refresh` opts into the ordinary longer
refresh rule. `blocked_by` may name one other enemy effect in the same table.

```json
{
  "shared": ["Buff_Fire_C", "Buff_ApplyConfetti_C"],
  "markers": {"@mark:0": {"burst": true}},
  "counter_icon": "confetti",
  "effects": {
    "@effect:0": {"burn": 1, "blocked_by": "@effect:1"},
    "@effect:1": {"refresh": true},
    "@effect:2": {"ally_speed": 1.1}
  }
}
```

A `burn` value of 0.01–10 sets damage per pulse. Declare `Buff_Fire_C` in
`shared` for the store's pulse interval, stack limit, decay and hit properties.
Pulse damage stays constant. Zero duration uses stack decay alone. One
standalone `ally_speed` effect can instead grant a team speed bonus of 1–1.2
via an ally-only `AnimNotify_ApplyBuff_C` for 0.001–60 seconds. It replaces its
own previous bonus. Use no other options on that effect.

Shared grants also include `Buff_Ice_C`, `Buff_Damage_Electric_C` and
`Buff_ApplyConfetti_C`. The latter runs the shared count. It ignites the
target at the cap or selects an area burst if the sender had a live
`burst` marker on application. Its optional `counter_icon` accepts
`ignite` or `confetti` for the regular count.

## Charged protection

In `status.empower`, declare a fixed shield with
`{"duration":4,"health":[6,6]}`. This example of `status.empower`
also gives nearby allies a separate pack and spends the owner's
protection on one attack.

```json
{
  "duration": 4,
  "health": [4, 12],
  "armor": {"amount": 30, "resist_pierce": true, "suppress_pause": true},
  "resist_holds": true,
  "cooldown_slot": 0,
  "allies": {"duration": 2, "radius": 150, "health": 3},
  "attack": {"duration": 1, "damage": 2, "knockback": 1.5}
}
```

All durations are seconds in 0.001–600. Health and armor amounts are in
0.001–65535. The health pair gives the minimum and maximum. At grant time
the fighter's current charge interpolates between them. Optional flags
default to false.

Use these queued state notifies on fighter montages. Supply an empty
property object unless a property is listed.

- `@empower` grants protection at the beginning of the window. An active
  guard prevents another grant. Its end time is independent of the window.
  Every declaration needs a grant window.
- `@empower_attack` spends an active guard on the next such window. Damage
  and knockback use the declared multipliers in 0–100 until this window
  ends or the bonus expires. Closing or interrupting the window also ends
  the original guard. If the guard breaks early the attack keeps its bonus.
  Declare the window and `attack` together.
- `@empower_consume` spends an active guard at the end of the window. It
  does not shorten an attack bonus already in progress.
- `@self_damage` accepts `{"PerSecond":6}` in 0.001–65535. Each live tick
  applies that rate times the fixed tick length as ordinary direct damage.
  Temporary health absorbs it first. A newer window replaces the earlier
  rate. Closing the newer window stops the drain. This notify also works
  without a guard.

Use `@empowered` or `@unempowered` to test for the owner's guard. Bind
[particle effects](particles.md#curves-and-attachments) to `@guard`.
Optional `armor` prevents hitstun and launch while the pack holds, with full damage
to health. It can resist piercing hits and suppress both sides' hit pause
on absorbed hits. `resist_holds` blocks the held state while the hit still
lands. Depleting the owner's temporary health or breaking armor ends the
guard. On guard removal, an optional `cooldown_slot` starts the cooldown of
a declared ability.

An optional `allies` grant reaches living teammates within the given radius
(0–65535) at the instant of the grant. It grants health only. Its timer and
pack are independent of the owner. Another grant from the same package
leaves that pack unchanged while active.

## Rescue and teleport perks

The optional `status.rescue` object accepts `step`, `window` or both.
Each action needs its own owner-only entry in `status.perks`.

```json
{
  "shared": [],
  "perks": {
    "return": {"buffs":["@rescue"], "spawnOnAllies":false},
    "cross": {"buffs":["@step_behind"], "spawnOnAllies":false}
  },
  "rescue": {
    "window": {"duration":3, "pull_time":0.4, "team":true, "hidden":true},
    "step": {"reach":640, "height":180, "gap":30, "max_travel":740}
  }
}
```

`@rescue` replaces one ring-out per life of the perk owner with a pull
to the stage centre at the mean respawn height. Set `team` to allow a
teammate to use that save. The first eligible owner in player order
spends the save. Respawning restores it for that owner. `hidden` hides the
fighter during the pull. Both flags default to false. The pull takes
at most `pull_time` seconds (0.01 to 10). An existing pull keeps its own
destination and end action. On completing a rescue pull the fighter has
`duration` seconds (0.05 to 600) before a knockout at its current position.
Starting a rescue releases grabs. During the pull the fighter cannot be
held or spend a second save. Temporary knockout immunity defers expiry
until the first eligible ring-out check. An earlier knockout clears the
timer. No second save can occur while the timer runs.
Optional `appear_fx`, `vanish_fx`,
`appear_sound` and `vanish_sound` name effects and sounds. An optional
`icon` enables a countdown and may include a `pop_text` key.

For `@step_behind`, set `blast_margin` and a nonempty `guarded` list in
[travel](../fighter-format.md#travel-and-landing). Queue an `@step_behind`
state notify with empty properties on a fighter montage to
teleport across the nearest eligible enemy ahead, face back toward it
and take its footing. Use positive `reach` and `max_travel` for the
horizontal distances to the enemy and the landing point. `height` bounds
the vertical difference. `gap` is the clearance between capsules and must
be smaller than `max_travel`. All distances are nonnegative and at most
65535. If no eligible landing point fits inside the margin, travel
continues unchanged.
