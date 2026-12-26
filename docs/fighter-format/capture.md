# Melee captures

Add `capture` to a [full simulation](../fighter-format.md#full-simulation-packages)
when a melee attack can hold an enemy. Each hold is a status owned by the
attacker's package. The game manages the victim's stun, struggle, attachment,
release sweep and response to interruption.

## Link the catch and release

This example names a sampled track `socket:Hook` and two local montages.

```json
{
  "capture": {
    "holds": [
      {
        "socket": "Hook",
        "offset": [15, -20],
        "stun": 1.5,
        "montages": ["Catch", "Toss"],
        "floor_gap": 2,
        "struggle": {"inputs": 6, "fraction": 0.4}
      }
    ]
  }
}
```

Declare 1–8 holds. Entry zero is `@hold:0`. Use a socket name without the
`socket:` prefix. Include its mirrored sample when the rig has a twin.
The offsets are forward and up in cm, from −2048 to 2048. The optional
`floor_gap` keeps the bottom of the held fighter's capsule this many cm
above the holder's feet during attachment and release, from 0 to 256.
Set `stun` in seconds from 0.3 to 10. An optional struggle allows 1–64 inputs
to shorten the stun by up to `fraction` of its duration, from 0.01 to 0.99.

Inside a listed montage's hit frame, add this to its `p` object.

```json
{
  "OnHitBuffs": {
    "OnHitBuffs": [
      {
        "AppliedBuffs": "@hold:0",
        "ApplyBuffHit?": true,
        "ApplyBuffEnemy?": true,
        "BuffDuration": 1.5
      }
    ]
  }
}
```

Use a normal or scaled melee hit frame. The grant targets a hit enemy only,
has one stack and lasts 0.05–10 seconds. All single-target holds share one
slot. Other opponents caught by the same attack still take its ordinary hit.
Set `multiple` to true on a hold to catch several opponents. A fighter can
be held by only one attacker at a time. Leaving the hold's 1–16 allowed
montages, hitting the holder into stun or exhausting the timer frees the
victim. While held, the holder's melee boxes skip that victim.

In the listed hold montages, queue an instant `@held_hit` to hit all
current occupants. Its `p` takes a `Release` flag and a `Hit` packet.
A true flag detaches first, so the hit can launch the released fighter.
Queue an instant `@release` with empty `p` to let go without dealing damage.

```json
{
  "Release": true,
  "Hit": {"Damage": 4, "KnockBackDirection": {"X": 1, "Y": 0.5}, "BaseKnockBack": 850 }
}
```

A packet requires `Damage` and `KnockBackDirection`. It can also set
`BaseKnockBack`, `KnockBackScaling`, `HitStunMult`, `KBI_Multiplier`,
`HitPauseTime` (0–10 seconds), `HitReaction` (0–6), `AttackDecayType`
(0–5), `AttackDecayName` and `OnHitSound`. Use direction components in
−65535 to 65535 and the remaining numeric values in 0–65535.

## Carry and throw

The optional `capture.carry` selects a hold by index. The branch condition
`@holding` checks for occupants of that hold. Without `carry`, the condition
checks all local holds. A carry hides its occupants' models, so provide a
visible part representing them. For the example below, add `Turn` and
`Swing` to the hold's montage list. Keep the exit montage outside that list.

```json
{
  "hold": 0,
  "enter": "Catch",
  "after": 0.6,
  "turn": "Turn",
  "exit": "PutAway",
  "continue_in": ["Swing"],
  "pause_in": ["Swing", "Toss"]
}
```

The loop begins `after` seconds into `enter`, from zero up to but excluding
the montage length. In each of `pause_in` and `continue_in`, use distinct
names from the hold's list. Exclude `enter` and `turn` from `continue_in`.

Facing changes on the ground
play `turn` in that loop or during a turn. An empty loop plays `exit` on
the ground and stops in the air. Losing the last occupant also ends the
carry during the entry, turn or any `continue_in` montage. A `pause_in`
montage pauses `BuffDuration` and resets struggle progress for up to 600
ticks in total per continuous carry. The separate `stun` timer keeps
running. A bound victim gets free when it expires, even during a swing.
For a temporary speed multiplier set `capture.slow` to
0.01–1 and use a timed `AnimNotify_ApplyBuff_C` with `Buff` set to
`@carry_slow`, `BuffSelf` and `DestroyBuffsOnNotifyEnd` true and
`BuffDuration` in 0.01–10 seconds.

Add an optional `flight` object to a hold to turn the last released
occupant into a moving hitbox. Supply `hit` in the same format as `Hit`,
`radius` in cm (1–2048), `minimum` and `maximum` stun fractions
(0.01–1, in ascending order) and a positive `damage` threshold (0.01–65535).
Each other enemy in reach takes this hit once. The window lasts for a share
of the launch stun, interpolated from `minimum` at zero damage to `maximum`
at the threshold. Landing, bouncing, defeat or failing to launch within
half a second ends the window.

## Draw carried parts

In `presentation.json`, use `view.part_curves` to control up to 64 skin parts
with clip curves. Each part can appear once. The active curve shows the
part at or above `threshold` (−65535 to 65535, default 0.5). Set `strict`
true to require a value above the threshold. Missing curves read as zero
unless `keep_missing` is true, which keeps the normal visibility.
During a carry's flight,
`view.carried_part` forces the named part visible and translates its prop
bone to keep the specified descendant socket on the thrown fighter.
Choose a prop bone below the skeleton root for `root` and a socket
strictly below that bone. Every skin needs the named parts and bones.
See [pose and equipment](../fighter-presentation.md#pose-equipment-and-actors).

```json
{
  "view": {
    "part_curves": [{"part": "Crate", "curve": "show_crate"}],
    "carried_part": {"part": "Crate", "root": "CrateRoot", "socket": "Hook"}
  }
}
```
