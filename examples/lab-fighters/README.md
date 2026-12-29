# Trying Spark, Relay, Prism, Winch, Orbit, Eclipse, Rally, Squall and Rivet in the offline Lab

To play without building anything, open **Mods** in the launcher. Drop one fighter folder, such as `spark`,
onto the launcher. Choose the folder that contains `fighter.toml` directly. In **Fighters**, choose **Enable all**
if the switches are grey. Turn on Spark and press **Play**. To [install several fighters](../../docs/mods.md#custom-fighters),
copy their folders side by side into `data/mods/` and check each one you want to try.
See [Making a fighter](../../docs/making-fighters.md) to start from a text file instead.

Spark adds a damage meter to a fighter with two ground attacks. You can play the checked-in
example without a WebAssembly compiler. The game reads the [format 2](../../docs/fighter-format.md) folder. Keep its layout intact.

- [spark/fighter.toml](spark/fighter.toml) declares the fighter, the script interface version and 18 private
  integers that reset on each stock.
- [spark/moves/main.toml](spark/moves/main.toml) sets the timing, hitboxes and damage of Tap and Burst.
- [spark/fighter.wasm](spark/fighter.wasm) runs the meter logic compiled from [spark/fighter.rs](spark/fighter.rs).
  The game ignores the Rust source. Build only code you trust.

## Trying two summoned bodies

[Formation](formation.rs) is an alternative script for Squall. Copy the
Squall package to a private test folder, then compile this file from the
`examples/lab-fighters` directory. Set `$copy` to that copy's folder.

```powershell
rustc --edition=2024 --target wasm32v1-none --crate-type cdylib -C opt-level=s -C panic=abort -C link-arg=-zstack-size=16384 -C link-arg=--initial-memory=65536 -C link-arg=--max-memory=65536 -o "$copy/fighter.wasm" formation.rs
```

Load only one Squall folder. Press Special with both slots empty to call
two copies for ten seconds. Normally they return to opposite sides of the
leader. Hold Special and steer to move them in opposite directions.
Jump commands both copies. Attack requests Sweep and Gust on the ground
or Tuck in the air. Hold Special while attacking to let the copies attack
alone. See the [body commands](../../crates/mvs-script/README.md#controlling-summoned-fighters)
for timing and limits.

## Trying gates and terrain

[Passage](passage.rs) is a second alternate Squall script. Start with a
fresh private copy of Squall. In its `fighter.toml`, add
`helpers = ["Ferry", "Wall"]` under `[script]`. Copy
[passage.toml](passage.toml) into the copy's `moves` directory. Run the
Formation command above with `passage.rs` in place of `formation.rs`.

| Input | Effect |
| --- | --- |
| Special | Open a pair for six seconds and travel forward. Walk clear and re-enter to return. |
| Up + Special | Make a moving one-way platform overhead for nine seconds. |
| Down + Special | Place a solid wall in front for six seconds if there is room. |

Repeat the same input to remove its effect early. See the
[terrain and portal rules](../../crates/mvs-script/README.md#temporary-terrain).

## Trying selective time and rewind

[Echo](echo.rs) uses the same Squall package as Formation. Run the
Formation command above on a fresh copy with `echo.rs` in place of
`formation.rs`. Move for a second or two before trying the rewind.

| Input | Effect |
| --- | --- |
| Special | Stop the nearest opponent for 90 world steps. |
| Up + Special | Slow the nearest opponent to half speed for 180 world steps. |
| Down + Special | Return to your position, velocity and facing up to 60 local steps ago. |

While a clock is running, Special or Up + Special cancels it. The meter
counts full seconds of stored movement, up to three at normal speed.
Damage remains after a rewind. See [selective fighter clocks](../../crates/mvs-script/README.md#selective-fighter-clocks).

## Trying another fighter's moves

[Mirror](mirror.rs) is an alternate Squall guest. Use a fresh copy of
Squall and run the Formation command above with `mirror.rs` in place of
`formation.rs`. Add a copy of Spark beside it. In Spark's `moves/main.toml`,
add `export = 1` directly below the name of Tap and `export = 2` below the
name of Burst. Keep both package IDs unchanged. Enable both and play as
Squall against Spark with two human players in Local Play. CPU slots
use the base roster. The trials below also work solo.

| Input | Effect |
| --- | --- |
| Attack | Local Sweep on the ground or Tuck in the air |
| Special | Borrow the nearest opponent's first offer |
| Up + Special | Borrow the nearest opponent's second offer |
| Down + Special | Borrow the nearest teammate's first offer |

The meter fills when the selected offer matches your air or ground state.
An unavailable offer uses the local attack. The same Squall clip plays
when borrowing. Compare the damage, timing and reach against Attack.
Run [Mirror's trials](../fighter-trials/mirror.json) against this two-package
folder with [fighter-trial](../fighter-trials/README.md).
See the [borrowing rules](../../crates/mvs-script/README.md#lending-and-borrowing-moves).

## Portraits

Place a square, static RGB8 or RGBA8 PNG beside the manifest, for example
`spark/fighter.portrait.png` next to `spark/fighter.toml`. Use at most 256 × 256 pixels and 512 KiB.
Leave some space around the face for small HUD slots. The picker, Lab card and HUD
can share the same image. [Costume pictures](../../docs/fighter-format.md#menu-pictures) can
supply alternative portraits. Missing roster images use the robot. An unreadable image also
produces a warning in the Lab and fails the strict folder check.
Portraits are local presentation and do not change the gameplay revision.

## Play

Use your imported store. If you have the
repository, follow the [build and import instructions](../../docs/development.md) first.
In PowerShell, from the repository root, run

```powershell
$env:MVS_LAB_FIGHTERS = (Resolve-Path .\examples\lab-fighters).Path
$env:MVS_LAB_INSPECTOR = '1'
cargo run --profile trace -p mvs-app --bin mvs -- --play --store content/.store
```

The folder override only applies to the offline Lab. For [online play](../../docs/mods.md#playing-online),
install your package through the launcher and check the enabled list.

Open the offline Lab, pause and select Spark as your fighter. Approach the opponent,
release the stick and press attack on the ground to use Tap. The bar above Spark turns gold when Burst is ready. Watch the inspector's row
starting at 16. The **second number** is the meter. Each point of damage dealt adds 100
to that number. The script keeps the last 16 damaging hits, caps each at 100 damage and
drops fractions of a hundredth. The first number tells you which of words 0 through 15
the next hit will replace.

At **10,000** or more, stand still on the ground, wait for Tap to finish and press special.
Burst spends the meter, then earns damage back if it connects. Pressing special while
airborne, in hitstun or mid-attack leaves the meter intact. Release and press again to retry.

## Make your first change

To try a shorter charge, open `spark/fighter.rs` in a text editor. Change `10_000` on the
`const FULL` line to `500` and save. Also change `meter.max` in `spark/fighter.toml` to `500` so the bar
fills at the new five-point threshold.

If you have no Rust tools, install [rustup](https://rustup.rs/) and open a new PowerShell
window. The repository pins Rust 1.99.1 in `rust-toolchain.toml`. From the repository root
in a **second** PowerShell window, run

```powershell
Push-Location .\examples\lab-fighters
try {
    rustup target add wasm32v1-none
    if ($LASTEXITCODE -ne 0) { throw 'Could not install the WebAssembly target' }
    rustc --edition=2024 --target wasm32v1-none --crate-type cdylib `
        -C opt-level=s -C panic=abort -C link-arg=-zstack-size=16384 `
        -C link-arg=--initial-memory=65536 -C link-arg=--max-memory=65536 -o spark/fighter.wasm spark/fighter.rs
    if ($LASTEXITCODE -ne 0) { throw 'Spark build failed' }
} finally {
    Pop-Location
}
```

The target install is needed once per compiler. Without it, rebuilding fails and the
source comparison test requires installation. Playing the committed module still works.
No Cargo project is needed for Spark. The command reserves 16 KiB for the stack in a
fixed 64 KiB memory page. To verify an unmodified checkout, run this test from the
repository root. It rebuilds all eight scripted examples and compares each module
byte for byte with the committed file.

```powershell
cargo test --profile trace -p mvs-sim --features custom-fighters --test all -- package_script::committed_spark_matches_source --exact --ignored
```

Return to live Lab play with menus closed and press **F9** with the key unbound.
A successful reload starts a fresh match and clears review history. Land one Tap and
try special. If validation fails, the Lab reports the problem and keeps the previous
revision. Fix the file, rebuild and press F9 again. Changes to `spark/moves/main.toml` alone need
only F9. To return to the original meter, restore `10_000` in Rust and `10000` in `spark/fighter.toml`, rebuild and reload.

## How it works

The host calls `hit_given` with actual credited damage. It calls `before_control` to
let the script react to a new special press. The names must match the script lists. Reordering move definitions is safe.
Its `script_only` flag prevents an ordinary button binding from bypassing the meter.
The host checks import signatures at load and validates indices and commands at runtime.
Starting Burst, consuming the press and clearing the words succeed or fail together.
A disabled script leaves the ordinary Tap binding available. See the
[scripting reference](../../crates/mvs-script/README.md) for the interface and its limits.

## Relay

Select Relay with the same Lab settings. Its [script](relay/fighter.rs) chooses among the
moves in [relay/moves/main.toml](relay/moves/main.toml). Try the following with a second fighter nearby.

| Input | Result |
| --- | --- |
| Hold neutral attack, then release | Charge Hammer with 16 armor for the first 12 ticks. |
| Side attack | Slide forward. Press special during Slide to switch to Needle. |
| Ground special | Fire Needle. Move the stick to aim before the shot leaves. |
| Air special | Launch upward with Rise. |
| Hold down while idle on the ground | Counter a close hit or send back an eligible enemy shot. |

For a mirror test, land Slide against an idle Relay. Inspector words 1 and 2 show
outgoing and incoming base damage in hundredths. Both scripts read 600. The attacker
adds two damage and pierces armor. The defender sets damage to one below the original
value, so words 3 and 4 on the respective fighters show 500. Word 0 is guard, words
5 and 6 show outgoing and incoming [outcomes](../../crates/mvs-script/README.md)
and word 7 counts them. To rebuild Relay, use the Spark command with `relay/fighter.rs` and
`relay/fighter.wasm`. The source check above rebuilds all eight modules.

## Prism

Use the same Lab settings and pick Prism. The meter works with the inspector off.
Land a grounded attack to earn charge. Ten points of actual damage fill the bar
and turn it gold. Press special in open space to spend it and draw a card.
The number above Prism identifies the card and the thin gold bar shows time
remaining. Each card lasts 300 match ticks. You can earn the next charge while
transformed. The deck deals all three cards before shuffling again.

| Card | Body size | Walk speed | Ground attack |
| --- | ---: | ---: | --- |
| 1 | 125% | 160% | Dash moves into a quick strike. |
| 2 | 150% | 100% | Lift launches upward. |
| 3 | 175% | 60% | Crush has a slow, wide hit. |

Try a special below a low solid ceiling. If the new form would overlap it, the
meter stays full. Move clear and press again to get the same card. The deck,
meter and active form reset on respawn. Each player has their own deck.

[prism/fighter.toml](prism/fighter.toml) declares the meter and form profiles. [prism/fighter.rs](prism/fighter.rs)
shuffles cards, counts damage and selects a [move](prism/moves/main.toml) by the current
form. The six inspector words are charge in hundredths, random state, three cards
and cards remaining. Use the same build command as Spark with `prism/fighter.rs` and
`prism/fighter.wasm` to change the example.

## Winch

Select Winch in the offline Lab. Use a second fighter on the opposing team.
Try the following from the ground or in midair.

| Input | Result |
| --- | --- |
| Hold neutral special with a rival nearby | Pull them toward the hand. A grab starts only when the hand reaches their capsule. |
| Hold side attack | Grab a rival directly from up to 480 units away. |
| Release both attack and special during a grab | Throw forward and up. A hold expires after 90 ticks if you keep holding. |
| Hold up and special | Cast diagonally up and forward to reel toward a rectangular platform. Aim from below a platform, facing it. |
| Down and special | Swap foot positions with the nearest rival in range. Both destinations must fit. |
| Neutral attack on the ground | Use Tap. |

Release special before the grab to stop pulling, or during a reel to let go.
There is no rope graphic. Watch the fighter's motion, or check the three
inspector words for successful casts, link at the last control call (0 free,
1 reel, 2 pull, 3 hold) and successful throws. Try a mirror match and grab
on the same tick. The first valid claim in player order wins.

[winch/fighter.rs](winch/fighter.rs) chooses contact or remote capture, the pull speed, grip
offset and throw velocity. [winch/moves/main.toml](winch/moves/main.toml) supplies the regular attack.
Use the Spark build command with `winch/fighter.rs` and `winch/fighter.wasm` to change the example.

## Dodging

Every Lab fighter uses the standard Dodge button. A neutral press on the
ground dodges in place. Press toward either side to travel that way, aim
in the air to steer, or dodge down on a pass-through platform to drop.
The host handles protection, meter, air uses, landing and recovery. The
timing and movement come from the imported default fighter's ordinary
evades. Your package keeps its own body, attacks and appearance.

A locked attack needs an explicit cancel window to dodge early. For
example, to allow dodging during Palm's existing repeat window in
[cairn/moves/main.toml](cairn/moves/main.toml), replace the first move's `cancels` line with

```toml
cancels = [
  { window = "link", target = "Palm" },
  { window = "link", target = "@dodge" }
]
```

A cancel normally buffers the input until its window ends. Add
`immediate = true` to an entry to act on a press inside the window.
Use `target = "@jump"` for a native jump. Both options also work in
airborne moves. Normal jump and dodge resource limits still apply.

The same `guards` as other cancels can restrict the dodge. Direction is
chosen from input. The dodge occupies no scripted move index. A guest
can still request a fresh attack during recovery once the native lock
clears. For a chord that replaces Dodge, consume the new edge with
`consume(button::DODGE)` only when `pressed(button::DODGE)` is set. See [Orbit](orbit/fighter.rs).

Optionally add `dodge.spot`, `dodge.ground` and `dodge.air` clips to
your rig. Each follows the dodge montage clock at 60 frames per second
and holds its last frame if shorter. Air directions and platform drops
share the air clip. Omitted clips use normal locomotion. Animation length
does not determine the invulnerability window. Inspect it with
[fighter-trial](../fighter-trials/README.md).

## Orbit

Choose Orbit in the offline Lab. All three summons share 32 slots. Start with
neutral Special, then steer the pair with the stick. Each drone bobs on its own
timer. Tap Attack to arm both for one tick. Without drones, neutral ground
Attack is a short palm strike.

| Input | Result |
| --- | --- |
| Neutral Special | Fill the first two slots with drones. |
| Side Special | Send a pulsing zone across the arena in the chosen direction. |
| Down Special | Make a moving platform overhead. Jump through it to ride it. |
| Up Special | Fill every free slot with a drone for a stress test. |
| Hold Dodge and press Special | Retire the current summons. |

Try the zone and platform before filling all the slots. They use slots 30
and 31 respectively. The drones expire after six seconds, the platform after
four and the zone after two and a half. Relay can reflect a drone while it
is armed, taking it out of Orbit's control.

[orbit/moves/main.toml](orbit/moves/main.toml) defines collision, damage, lifetime and platform
geometry. [orbit/fighter.rs](orbit/fighter.rs) reads the controls and directs all the
summons together. Use the Spark build command with `orbit/fighter.rs` and
`orbit/fighter.wasm` to change the example.

## Eclipse

Choose Eclipse with an opposing fighter in the offline Lab. The bar above
Eclipse fills over 24 local fighter ticks. The super includes a short blue
flash and a sound on the exchange beat.

| Input | Result |
| --- | --- |
| Neutral ground Attack | Sundial, a short palm strike. |
| Special with a full meter | Stop all fighters for six ticks. Pull the nearest eligible enemy twice and trade places on the third tick. |
| Down Special with a full meter | Slow all fighters to half speed for 60 world ticks. |

For the stop, stand within 1,600 cm of an opponent with clear space at
both ends. The meter stays full if the cast cannot find a target. If a
destination becomes blocked later, the swap fails and the stop still
expires. Try the stop next to Orbit's moving platform to see the two
clocks running independently.

Edit [eclipse/moves/main.toml](eclipse/moves/main.toml) to change timing, rate, exchange and
presentation. [eclipse/fighter.rs](eclipse/fighter.rs) chooses the timeline and spends
the meter. Rebuild with the Spark command using `eclipse/fighter.rs` and
`eclipse/fighter.wasm` after changing guest code.

## Rivet

Rivet is a small boxing robot with an articulated model, a piston punch,
an expanding spark effect and a synthesized sound. Load the folder as
above and pick Rivet in the offline Lab. Run, then stop and press neutral
ground Attack. The glove reaches furthest on the eighth animation frame.

Keep [rivet/fighter.toml](rivet/fighter.toml), [rivet/moves/main.toml](rivet/moves/main.toml), [rivet/fighter.glb](rivet/fighter.glb)
and [rivet/fighter.wav](rivet/fighter.wav) together. No guest module is needed. The
[model guide](../../tools/fighter-assets/README.md) explains how to
edit the GLB and bake a bone track for the attack.

### Independent hit spheres

For a strike with several moving parts, put one offset track per sphere in
`sphere_tracks`, in the same order as `spheres`. Each track has one
`[forward, up]` pair per move frame, in whole centimetres relative to that
sphere's listed center. Use either `track` for one shared offset or
`sphere_tracks`. All spheres in the hit share its contact history. For
example, in a three-frame move with a window named `strike`:

```toml
[[moves.hits]]
window = "strike"
spheres = [[50, 0, 20], [80, 0, 20]]
sphere_tracks = [
  [[0, 0], [10, 5], [20, 10]],
  [[0, 0], [5, -5], [10, -10]]
]
damage = 2
base = 200
scaling = 40
launch = [1, 1]
pause = 2
reaction = 1
stun_mult = "1.5"
kbi_mult = "0.5"
vacuum = { offset = [50, 90], duration_ms = 200, strength = "0.9" }
```

The optional `reaction` is a native hit reaction index (0 to 6).
`stun_mult` and `kbi_mult` scale hitstun and knockback influence and
default to 1. For a pull into a follow-up hit, `vacuum` aims at a point
relative to the attacker's center at impact. The offset uses the same
axes as the tracks. Duration must be positive. Strength blends toward
the pull velocity and distance from 0 to 1.

### Follow-up attacks

Use `both_sides = true` on a forward move to start it from either
horizontal direction. Set `allow_ground_control` or `allow_air_control`
on a move to let the player steer while its attack lock is active.

To keep a finisher out of the regular attack table, give it
`branch_only = true`. It can start through a cancel in the matching
ground or air state and keeps the facing of the preceding attack.
For example, the opener can use two named windows and link to a
grounded attack named Finish with these entries.

```toml
cancels = [
  { window = "confirm", target = "Finish", direction = "neutral", on_hit = true, immediate = true },
  { window = "late", target = "Finish", direction = "neutral", on_hit = false, immediate = true }
]
```

Omit `on_hit` for an unconditional link. The optional direction replaces
the destination's input on this link only. It accepts the five attack
directions plus ForwardUp, ForwardDown, BackUp and BackDown. Give each
accepted direction its own entry. The normal stick input resolves to a
cardinal direction or neutral. An input on a buffered link resolves
when the window ends.

A cancel to a move can also override the input button with
`button = "attack"` or `button = "special"`. For example, two links can
start the same finisher from either button. Jump and dodge use their
own buttons.

On a hit entry, `on_hit = true` requires a previous hit in the same move.
Use `false` for a miss. Omit the field for an unconditional strike.
A strike with a sweet spot cannot use this condition.

Manifest guards can read `grounded` and `holding_down` (stick Y at or
below -0.1) at the time of the check. For tiered shots, a guard such as
`{ name = "half", kind = "charge_at_least", percent = 50 }` passes only
after release, while that move's charge is active. Use an integer from
1 through 100. At 100 this is equivalent to `charged`.

### Throwing and recovering

The movement rule `{ kind = "recover", window = "exit" }` lets the
player walk out of the attack during that window. A cancel into another
attack accepts `turn = true` to let a back press turn a finisher around.
By default a move reached only through a branch keeps its facing.

A move can give its user a throwable item. This example replaces a held
item at frame 10. A dropped item lasts up to 480 idle frames. Use a zero
offset. The item manager takes care of the hand position, pickup and
release. Gravity and throw speed are percentages. Bounce is a speed in
centimetres per second.

```toml
[[moves.actors]]
at = 10
frames = 480
offset = [0, 0]
radius = 40
model = "Disc"
motion = { kind = "item", speed_percent = 110, gravity = 100, bounce = 300 }
end = { stock_loss = true }
hit = { damage = 4, base = 500, scaling = 10, launch = [1, 1], pause = 2 }
```

Add held attacks for each direction you want to support, separately
for ground and air. The forward entry also handles back and, for an
item without a use action, neutral. A throw uses a direction relative
to facing in thousandths. Each component ranges from -1000 to 1000.
Use `[0, 0]` to drop the item. These moves use the same override table
when the fighter picks up someone else's item.

```toml
[[moves]]
name = "Toss"
air = false
button = "attack"
direction = "forward"
branch_only = true
frames = 20
slot = "FullBody"
windows = {}
throw = 6
held_throw = [980, 160]
```

Trials can check `holding_item` and the number of live `items`.
Shots and items can name a rigid `model` from the creator's rig.
The optional `props` object maps up to 128 names to models. Each
model has `vertices` (3 to 1024 XYZ points in centimetres relative
to the actor, each coordinate within ±2000), `triangles` (1 to 512
pairs of three zero-based indices and three RGB bytes), and `orient`.
Use `fixed`, `velocity` (point +X along the flight path), or `spin`
(two turns per second around the vertical axis). An absent model
uses the default marker.

### Sweet spots

To change the result of a strike by where it lands, add a
`[moves.hits.sweet]` table after a `[[moves.hits]]` entry. Supply its
own spheres and power fields using the same syntax as the normal hit.
It can have its own tracks, pull and reaction. Both regions use the
parent window and share the list of opponents already hit. Only the
parent specifies `window`. Either region can set `mirror = true` for
native mirrored knockback.

## Rally

On the ground, Special serves a delayed shot ahead of you and toggles
the volley stance. Press Attack three times in stance, waiting for each
swing to recover. Hold up during the third recovery for a lob or leave
the stick neutral for a drive. Three swings always lead to a finisher
if uninterrupted. Each volley that connects adds two points of damage
to the finisher. Missing costs a swing. The serve scores nothing.

[Rally's script](rally/fighter.rs) reads the [combat event](../../crates/mvs-script/README.md#reading-a-move-and-a-hit)
to count each volley once regardless of how many opponents it hits.
Leaving stance with Special keeps points and resets the swing count.
A finisher spends the points. Losing a stock resets both.

## Squall

Special toggles a three-second form. The movement capsule stays the
same size. In this form Squall falls more slowly, steers harder in the
air and presents a smaller target. The meter counts up to three hits
per stock. The form itself is available at any time between attacks.

- Ground Attack normally uses Sweep. Its striking radius doubles during
  one active window without clearing the list of opponents already hit.
- In the form, Ground Attack launches Gust. It slows from 1,200 to 240
  cm/s and grows from 24 to 60 cm in radius. An early return to base
  leaves the shot in flight.
- Air Attack uses Tuck. The vulnerable body contracts to a ball during
  the strike and then returns to whichever profile is still active.

Keep `squall/fighter.toml`, `squall/moves/main.toml`, `squall/fighter.wasm`, `squall/fighter.glb`,
`squall/fighter.wav` and `squall/fighter.1.wav` together. See the [manifest](squall/fighter.toml),
[moves](squall/moves/main.toml) and [guest source](squall/fighter.rs).
The [GLB example](../../tools/fighter-assets/README.md#rebuild-the-examples)
uses a textured bird rig. Press Special to unfold the wing, then Ground
Attack to see the Gust attachment, flash and ring and hear both samples.
Inspect collision shapes separately from the animated model.
