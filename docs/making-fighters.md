# Making a fighter

[Modding guide](mods.md) · [Fighter format](fighter-format.md) · [Testing](#testing) · [Common errors](#common-errors)

A custom fighter starts as a folder with one text file. You can make your first one with the game and a
text editor. This guide takes you from an empty folder to a ZIP a friend can install.

- **New to this?** Make [Palm](#quick-start), test a hit and [share the ZIP](#packaging-and-sharing).
- **Starting from a roster fighter?** See [fighter variants](fighter-variants.md).
- **Starting from an example?** Copy [Spark](../examples/lab-fighters/spark) for a scripted meter or
  [Rivet](../examples/lab-fighters/rivet) for a model and animations. Change the ID before installing your copy.
- **Working with animation data?** For sampled poses, ordered attacks, independent objects and event tracks,
  see [full simulation packages](fighter-format.md#full-simulation-packages) and
  [fighter presentation](fighter-presentation.md). You can [split the JSON into files](#split-an-advanced-fighter)
  by move or effect. Palm uses the simpler form.

## What a custom fighter can do

- Give it its own stats, moves, shots, perks, model, animations, sounds and HUD pictures.
  A [script](#scripts) can make decisions during play using the actions the game provides.
- Add it alongside the original roster. A human can pick it in the Lab, Local Play, custom games and
  [online matchmaking](#playing-online). Bots use the original roster.
- Custom fighters are off by default. Players enable them in the launcher.

**Share only what you made or have permission to distribute.** Keep game files out of the ZIP.
For your model, sounds, artwork and text, use original or licensed material.

## Quick start

1. Create a folder named `palm`. Inside it, save the following text as `fighter.toml` in UTF-8.
   Check that the name ends in `.toml` without an extra `.txt`.

```toml
format = 2
id = "mod.yourname.palm"
version = 1
name = "Palm"
creator = "Your Name"

[[moves]]
name = "Palm"
button = "attack"
direction = "neutral"
air = false
slot = "FullBody"
frames = 26
windows = { strike = [4, 8], recovery = [12, 26] }
hits = [{ window = "strike", spheres = [[75, 5, 42]], damage = 7, base = 450, scaling = 80, launch = [1, 1], pause = 4 }]
cancels = [{ window = "recovery", target = "Palm" }]
```

2. Replace `yourname` in the `id` with your own name. Start with a lowercase letter, then use lowercase letters and digits.
3. Open the launcher's **Mods** page, and drop the `palm` folder onto the launcher. The
   launcher checks the package and installs a copy in `data/mods/<id>`.
4. On the **Fighters** tab, turn on **Use custom fighters** and check Palm.
5. Start the game and open the Lab. Pause and choose Palm as your fighter.

You should see a plain robot body, because this fighter has no model yet. It can walk, jump and dodge. Stand next to the
opponent, let go of the stick and press attack. The hit does 7 damage and launches them up and forward. Press attack again during
the recovery to repeat.

## Build it up

Each part below adds to the quick start. In `fighter.toml`, single lines such as `speed = 620` go at the top, above the
first `[table]` or `[[table]]` heading. Moves can go in the same file or in files of their own in a folder named `moves`.

### Stats and movement

Add these just below `creator`. Leave out any you do not want to change.

```toml
speed = 620
jump = 1500
jumps = 2
fast_fall = 2600
```

A distance is in centimetres and a speed in centimetres per second. [All the stats](fighter-format.md#stats).

### Moves and hits

A move starts from a button, a direction and whether the fighter is in the air. Time is in frames, 60 to a second. A
window names a span of frames, and hits, movement and cancels refer to it. Positions are `[forward, up]` from the middle
of the body, and turn with the fighter.

Make a folder `moves` and put this in `moves/rise.toml`. It is a rising attack for up and special in the air, and it can
cancel into a dodge near the end.

```toml
[[moves]]
name = "Rise"
button = "special"
direction = "up"
air = true
slot = "FullBody"
frames = 32
windows = { lift = [2, 3], strike = [3, 10], late = [16, 32] }
movement = [{ window = "lift", kind = "launch", velocity = [150, 1500] }]
hits = [{ window = "strike", spheres = [[25, 70, 46]], damage = 6, base = 300, scaling = 60, launch = [1, 3], pause = 3 }]
cancels = [{ window = "late", target = "@dodge" }]
```

- `spheres` are `[forward, up, radius]`. Use more than one for a long reach.
- `base` is the knockback. `scaling` is how much it grows with the target's damage. `launch` is the direction.
- `pause` is how many frames both fighters freeze on the hit.
- A ground and an air version of a move are two moves with two names.

[All the fields](fighter-format.md#moves), with [movement](fighter-format.md#movement) and
[charged moves](fighter-format.md#sections-loops-and-charge).

### Projectiles

A move makes a shot with `[[moves.actors]]` below it. This is `moves/stone.toml`, for special on the ground:

```toml
[[moves]]
name = "Stone"
button = "special"
direction = "neutral"
air = false
slot = "FullBody"
frames = 30
windows = {}
cooldown = "stone_wait"

[[moves.actors]]
at = 8
socket = "hand"
offset = [30, 0]
frames = 90
radius = 24
motion = { kind = "shot", velocity = [1100, 0], gravity = 0 }
hit = { damage = 5, base = 300, scaling = 50, launch = [2, 1], pause = 2 }
end = { hit = true, ground = true, wall = true, stock_loss = true }
```

`cooldown` names a value the fighter remembers. Declare it at the top of `fighter.toml`. This one is 90 frames, a second
and a half, and the game shows the wait over the fighter.

```toml
state = [{ name = "stone_wait", kind = "cooldown", initial = 0, max = 90, reset = "stock_loss" }]
```

There are also waves, bursts, attached hits and items to throw. [All the actors](fighter-format.md#actors) and
[state](fighter-format.md#state-and-guards).

### Perks

Add your perks at the end of `fighter.toml`. They show as the fighter's own perks, beside the shared ones.

```toml
[[perks]]
id = "second_stone"
name = "Second Stone"
description = "Stone throws a second, slower stone."
```

The text alone does nothing. A guard asks whether the player picked the perk. Put it at the top, next to `state`:

```toml
guards = [{ name = "two_stones", kind = "perk", perk = "second_stone" }]
```

Then use the guard. Add this second shot at the end of `moves/stone.toml`:

```toml
[[moves.actors]]
at = 14
when = "two_stones"
socket = "hand"
offset = [30, 0]
frames = 120
radius = 24
motion = { kind = "shot", velocity = [700, 0], gravity = 0 }
hit = { damage = 3, base = 200, scaling = 40, launch = [2, 1], pause = 2 }
end = { hit = true, ground = true, wall = true, stock_loss = true }
```

`guards` on a move or a cancel works the same way.

To write the Move List yourself, add an entry for each input. Without any, the game fills it in from your moves.

```toml
[[move_list]]
id = "SpecialGroundNeutral"
name = "Stone"
description = "Throw a stone. It comes back after a short wait."
```

### A model with animations

Export a binary glTF 2.0 file from any 3D program, name it `fighter.glb`, put it next to `fighter.toml` and add this at
the top:

```toml
rig = true
```

- One mesh with one skin, textures inside the file as PNG, in metres, with the feet at the origin.
- One clip named `idle` is required. A clip with the same name as a move plays for that move. Others are `run`, `air`,
  `hurt`, `intro`, `victory`, `defeat` and `taunt`.
- Bake the animation at 60 keys a second.
- If the model faces +X, set the file's `extras.yaw_deg` to 90. In glTF, `extras` are custom properties. Check that your
  program exports them: some drop them.

To make the palm strike follow a bone, remove its inline `hits = [...]` line. Place the following table
after that move's `cancels` and before any other tables. Replace `Glove` with a bone in your Palm clip.
The game measures these spheres from that bone.

```toml
[[moves.hits]]
window = "strike"
spheres = [[0, 0, 23]]
track_bone = "Glove"
damage = 7
base = 280
scaling = 40
launch = [2, 1]
pause = 2
```

For a costume, add its model as `fighter.night.glb` and declare it at the end of `fighter.toml`.

```toml
[[costumes]]
id = "night"
name = "Night"
```

For the picture in the fighter select, add `fighter.portrait.png`: square, at most 256 by 256 pixels.
Give each costume its own [menu pictures](fighter-format.md#menu-pictures) for the picker and ready slot.
See the [model guide](../tools/fighter-assets/README.md) for export settings and limits.

### Sounds

In this short form the model clips say when sounds play. Save the sound as `fighter.swing.wav`, 48 kHz 16-bit, at most
five seconds. Then put this in the `extras` of the move's clip:

```json
{ "sounds": [{ "at": 5, "sample": "swing", "gain_percent": 80 }] }
```

`at` is the frame of the clip. [Loops, voices and other triggers](../tools/fighter-assets/README.md#time-a-mesh-or-bone-change).

### HUD pictures

The game already shows a meter, a number of uses or a cooldown over the fighter as text. To draw your own picture, add
`fighter.wait.png` and put this in the `extras` of the whole glTF file:

```json
{ "effects": [{ "image": "wait", "hud": true, "state": "stone_wait", "min": 1, "seconds": true, "offset": [0, 158], "size": [52, 52] }] }
```

It shows while `stone_wait` is at least 1, with the seconds left. This needs a model too.
[Meters and other cues](../tools/fighter-assets/README.md#fighter-hud-and-costume-pictures).

### Scripts

Use a script when the text files cannot say what you want. It is a small WebAssembly program, `fighter.wasm`. It can only
read the match and give orders to the game: it cannot reach files or the network. Rust is the easiest way to make one,
because the project has a small library for it.

This fighter builds heat from the damage it deals. At 30 heat, a grounded special does a burst. It is a new fighter, in a folder of
its own. `fighter.toml`:

```toml
format = 2
id = "mod.yourname.ember"
version = 1
name = "Ember"

[script]
abi = 1
reset = "stock"
words = ["heat"]
moves = ["Tap", "Burst"]
meter = { word = "heat", max = 30 }
```

`moves/main.toml`:

```toml
[[moves]]
name = "Tap"
button = "attack"
direction = "neutral"
air = false
slot = "FullBody"
frames = 20
windows = { strike = [3, 6] }
hits = [{ window = "strike", spheres = [[70, 5, 40]], damage = 6, base = 300, scaling = 50, launch = [1, 1], pause = 3 }]

[[moves]]
name = "Burst"
script_only = true
button = "special"
direction = "neutral"
air = false
slot = "FullBody"
frames = 40
windows = { strike = [10, 16] }
hits = [{ window = "strike", spheres = [[0, 0, 160]], damage = 16, base = 900, scaling = 110, launch = [1, 2], pause = 8 }]
```

`fighter.rs`:

```rust
#![no_std]

mod api;
use api::*;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}

names! {
    words [heat]
    moves [Tap, Burst]
}

#[unsafe(no_mangle)]
pub extern "C" fn hit_given(damage: f32) {
    write_i32(words::heat, read_i32(words::heat) + damage as i32);
}

#[unsafe(no_mangle)]
pub extern "C" fn before_control() {
    let free = input(field::ACTIVE_MOVE) < 0 && input(field::AIRBORNE) == 0;
    if free && pressed(button::SPECIAL) != 0 && read_i32(words::heat) >= 30 {
        start_move(moves::Burst);
        consume(button::SPECIAL);
        write_i32(words::heat, 0);
    }
}
```

1. Copy [api.rs](../examples/lab-fighters/api.rs) into the same folder.
2. Install [Rust](https://rustup.rs/). Open PowerShell in the folder and run the first line once, the second after each
   change:

```powershell
rustup target add wasm32v1-none
rustc --edition=2024 --target wasm32v1-none --crate-type cdylib -C opt-level=s -C panic=abort -C link-arg=-zstack-size=16384 -C link-arg=--initial-memory=65536 -C link-arg=--max-memory=65536 -o fighter.wasm fighter.rs
```

The names in `names!` must match the lists in `[script]`, in the same order. After changing either, build again.
[Script bindings](fighter-format.md#script-bindings) and [every call](../crates/mvs-script/README.md).

## Testing

- **Change and reload.** Keep your own folder outside `data/mods`. To test it directly in the offline Lab,
  open PowerShell in the game's folder and run these lines with the path to your copy of Palm.

  ```powershell
  $env:MVS_LAB_FIGHTERS = 'C:\path\to\palm'
  & '.\MVSC Launcher.exe'
  ```

  Edit your copy and press F9 in the Lab with the menus closed. A good change starts a fresh match.
  With a bad one the game keeps the last working version and says why. Other modes use installed fighters.
- **Read the errors.** An error names the file, the line and the reason, such as
  `moves/main.toml:12: unknown window strike`. A mistake in the numbers may name the move and the field in place of the
  line. With `unknown field` or `missing field`, the line may not be the one in your file: search for the field's name.
  The rest of the errors are in the game's log.
- **Watch the move.** Turn on **Lab Tools** in the Lab's menu, then press F1 or push in the right stick. It can lower the
  game speed and show the hitboxes, so you see when and where a hit is out.
- **Open the inspector.** Set `MVS_LAB_INSPECTOR` before starting the launcher. It shows the move, its frame and windows,
  the state, the guards, the script's words and the last events. A higher number shows the next page.

```powershell
$env:MVS_LAB_INSPECTOR = '1'
& '.\MVSC Launcher.exe'
```

To save the same details to a file, set `MVS_LAB_TRACE` to the folder where you want the file.

### Check a package

From the repository root, use `fighter-check` with one package folder or the parent of several.
This check runs without the imported game files. Substitute the path to your copy of Palm.

```powershell
cargo run --release -p mvs-app --bin fighter-check -- C:\path\to\palm
```

Look for `"ok":true`, then check each entry in `packages` for warnings. For example, a
`missing_move_clip` warning means you should check the move name against the animation in your GLB.
The command exits with 0 for a valid folder, 1 for invalid content and 2 for incorrect usage.
A successful check still needs a playtest. Install the folder and try every costume, attack and perk
in the Lab. Full presentations may refer to assets that are checked only after the game loads the store.

To repeat inputs and compare state after rewinding, run a [fighter trial](../examples/fighter-trials/README.md).
Check hits, misses, interruptions and stock loss. Watch for script failures. Keep your script within
the [runtime limits](../crates/mvs-script/README.md#accepted-profile). An exhausted native stack can
end an online match.

### Test the first hit

If you have the source tree and an imported store, you can check Palm's timing with scripted inputs.
Use the [quick start](#quick-start) package before adding moves or changing stats.
Save this file as `palm-test.json` beside the `palm` folder, replacing the fighter ID with yours.

```json
{
  "schema": 1,
  "fighter": "mod.yourname.palm",
  "cases": [{
    "name": "Strike and repeat",
    "ticks": 175,
    "inputs": [
      {"tick": 40, "duration": 30, "x": 1},
      {"tick": 40, "duration": 30, "player": 2, "x": -1},
      {"tick": 111, "attack": true},
      {"tick": 131, "attack": true}
    ],
    "expect": [
      {"tick": 115, "move": "Palm", "frame": 4, "opponent_damage": 7, "hit_pause": true},
      {"tick": 131, "windows": ["recovery"]},
      {"tick": 140, "move": "Palm", "frame": 0}
    ]
  }]
}
```

From the repository root, adjust the last two paths and run the test.

```powershell
cargo run --profile trace -p mvs-app --bin fighter-trial -- .\content\.store C:\path\to\palm C:\path\to\palm-test.json
```

The fighters walk towards one another. The first attack hits on tick 115. The second press during recovery
starts a new swing. The report should show `"ok":true`. A changed move may need different expectations.

### Common errors

| Message | What to do |
| --- | --- |
| `unknown field` | A name is misspelled, or a single line sits below a `[[` table. Move it to the top. |
| `unknown window` | A hit, cancel or movement names a window the move does not have. |
| `hits or a move effect required` | The move does nothing. Give it a hit, a shot or movement. |
| `expected format = 2` | The fighter is for another version of the game. |
| `Expected one fighter.toml in this package` | The ZIP or folder holds no fighter, or more than one. |
| `differs from fighter.wasm, rebuild the script` | The names in `[script]` changed. Build the script again. |

## Organize your files

For a small fighter you can keep every file beside `fighter.toml`. As it grows, you can move
the artwork, sound and models into folders. For example, move `fighter.portrait.png` to
`icons/portrait.png` and add a text file named `files.toml` beside `fighter.toml`.

```toml
"fighter.portrait.png" = "icons/portrait.png"
```

The left side stays the same when you rename the picture. Change only the path on the right.
Add a line for each file you move. See [the full mapping rules](fighter-format.md#organizing-files)
for examples with animations, audio and gameplay data. Keep the folders intact when zipping.

### Split an advanced fighter

If your `fighter.toml` has `simulation = 1`, you can edit each attack in its own file.
Start with a working fighter and [check the package](#check-a-package). Save its `play_digest`
and `visual_digest` so you can check that the split alone leaves them unchanged.

1. Find the attack in `simulation.json` under `timeline`, then `montages`. A montage is the
   timeline for a move. One attack can use several. Pick one to move first.
2. Copy the complete object after the montage's name, including its opening and closing braces,
   to `gameplay/attacks/neutral.json`. Leave any trailing comma in the original file.
3. Replace that object in the original file with `{"$include":"gameplay/attacks/neutral.json"}`.
   Keep the name and its position in the list. See the [worked example](fighter-format.md#split-json-files).
4. Run the same check. If the digests match, try editing the move in its new file and
   [test it in the Lab](#testing). No separate build step is needed.

You can do the same for movement, specials, projectile definitions, perks and
[presentation effects or sounds](fighter-presentation.md#split-presentation-files).
Keep all referenced files in the ZIP. When an include fails, follow its path from the folder
with `fighter.toml`. Check spelling, capital letters and whether the file contains just one JSON
value. If a check names a move or field, look for it in the file that defines that part.

## Packaging and sharing

Make a ZIP of the folder:

```text
palm.zip
  palm/
    fighter.toml
    moves/
      rise.toml
      stone.toml
```

- Give each fighter its own folder. For one fighter, `fighter.toml` can also go at the top of the ZIP.
- For a collection, put the folders side by side, each with its own ID. Keep any separate cosmetic
  beside the fighter folders. A `.pak` inside a fighter stays with that fighter.
- Use letters, digits, `.`, `_`, `-` and spaces in file names.
- Avoid names starting with a dot. Leave out the launcher's `.mvs-installed` file.
- Leave out what the game does not need, such as `fighter.rs`, `api.rs` and your 3D project.
- Try it: drop the ZIP onto the launcher and play it once.

If you have a download page, add its address to the top of `fighter.toml` before making the ZIP.
Use an HTTPS address of up to 200 bytes without spaces.

```toml
page = "https://example.com/palm"
```

Players drop the ZIP onto the launcher and turn on **Use custom fighters**. A single new fighter
comes checked. If a ZIP contains several mods, choose the fighters you want on the **Fighters**
tab. Updates keep existing choices.

### Updates and backups

For an update, raise `version` by one and keep the `id`. The launcher asks before replacing its copy.
A new `id` is a different fighter. To take a fighter out of the library, choose **Remove** and then
**Move to backup**.

The previous copy of a replaced or removed fighter stays in
`data/mods/.fighter-install/recovered-<number>/<id>/`. To restore it, move the current copy out
of the library first, move the saved `<id>` folder directly into `data/mods` and check its switch.

You can also install manually at `data/mods/<folder>/fighter.toml`. Manage manual copies, older
installs without a launcher receipt and locally edited copies in your file manager. Move the old
folder somewhere safe before dropping an update onto the launcher.

## Playing online

You can enable up to 64 custom fighters for online play. In [Quick play](mods.md#quick-play),
choose an original fighter as backup each time you search with your custom fighter.
You'll play your custom fighter if everyone in the match has it enabled with the same
ID and gameplay digest. Otherwise you'll play your backup and go straight to perks.

To try a new build with a friend, use a custom lobby. Compare your enabled lists on the
launcher's **Fighters** tab. Both of you need the same enabled fighters, even the ones
you won't pick. Share the ZIP yourself. The game never transfers mods between players.

For each ID the game compares `play_digest` in the [check report](#check-a-package).
Check this value when you release an update. Two packages with the same version number can play differently.
A change to the creator name or portrait alone leaves the gameplay unchanged. A change to a bone used for a hit
can change the sampled hit locations and the gameplay digest. Full simulation packages count the assembled
gameplay JSON, the exact bytes of `samples.bin` and any script. Moving a value into a file or changing
indentation leaves the digest alone. [Key order and number spelling still matter](fighter-format.md#split-json-files).

Use `revision` to identify a local build in a trial and `visual_digest` to investigate differences in appearance.
For online play, a fighter matches when its ID and gameplay digest match.

[Replays](mods.md#career-replays-and-highlights) use the exact local revision of each
custom fighter that played. If Quick play used your backup, the replay won't need your
first choice. The game keeps a copy of each required revision so you can test an update
without losing earlier recordings. Share the original ZIP with anyone who needs to watch
a recording made with that build.

## Full reference

- [Fighter format](fighter-format.md) covers the manifest, moves, state, simulation and scripting.
- [Fighter presentation](fighter-presentation.md) covers full models, effects, HUD and sound.
- [Example fighters](../examples/lab-fighters) include small packages to copy and test.
