# Fighter variants

A variant adds a separate fighter pick. Each player supplies the base fighter through their own import.
Your folder holds the changes you wrote. The original and several variants can fight together.

## Try a second pick

Save this as `data/mods/alternate/fighter.toml`, using your own creator and fighter ID.
Choose a base from the [roster keys](../crates/mvs-protocol/src/roster.rs).

```toml
format = 2
id = "mod.yourname.alternate"
version = 1
name = "Alternate"

[variant]
base = "shaggy"
```

Enable the fighter in the launcher. In Local Play, choose the original and the variant on two
controllers. Both start with the imported fighter's moves, movement, perks and presentation.
Change the ID for each additional variant. A human slot can pick a variant wherever
[custom fighters](making-fighters.md) are allowed.

## Choose another attack

Append these lines to make the neutral ground attack select the up attack.

```toml
[[variant.attacks]]
button = "attack"
air = false
direction = "neutral"
use = "up"
```

Use `attack` or `special`. Both directions must exist in the same button's ground or air table.
The choices are `neutral`, `up`, `down`, `forward` and `back`. Omitting `air` selects the ground table.
The target's usual conditions, cooldowns and branches still apply. Item use, forced attacks
and ability overrides take precedence. Each input is looked up once, so reversing the two
directions in a second row makes a swap. Use at most 20 distinct inputs.

## Find an attack in your import

Start with the unmodified variant above. In a source checkout, save the following as
`trial.json` outside the mod folder.

```json
{
  "schema": 1,
  "fighter": "mod.yourname.alternate",
  "cases": [{
    "name": "Find neutral",
    "ticks": 160,
    "inputs": [{"tick": 100, "attack": true, "duration": 2}],
    "expect": [{"tick": 1, "damage": 0}]
  }]
}
```

From the repository root, adjust the last two paths to your files.

```powershell
cargo run --profile trace -p mvs-app --bin fighter-trial -- .\content\.store C:\path\to\alternate C:\path\to\trial.json
```

The [trial](../examples/fighter-trials/README.md) reports each active montage name in `reached`.
Find the same name in `variant_hit_counts`. Its number is how many direct hits you can edit.
Keep this report local. If a move is missing, try the input that actually starts that move.

## Change one hit

Replace the placeholder with the exact montage name from the trial and append this to the manifest.

```toml
[[variant.hits]]
montage = "REPLACE_WITH_MONTAGE_NAME"
hit = 0
damage = 8.0
```

The first direct hit is `0`, also the default. Count only ordinary and specifically scaled hitframe
notifies, in montage order. Separate projectiles, conditional packets and sweet spots have their own
logic and cannot be changed here. A hit can change `damage`, `base` (initial knockback) and
`scaling` (knockback growth). Supply one or more values from 0 to 65535. Other properties stay as
imported, including charge and damage modifiers. Use at most 512 distinct montage and hit pairs.

Run the trial again. The default move coverage check expects every edited montage to start.
Test actual contact, interruption, respawn and a mirror match in the Lab or Local Play.
`fighter-check` checks the manifest without the store and reports `variant_requires_store_trial`.
Only a store-backed trial or match can check the attack names, directions and hit indices.

## Sharing and limits

Ship only your own changes. Optional creator, page, roster and move list fields work like those
of a [new fighter](making-fighters.md). Add your own `fighter.portrait.png` to distinguish the tile.
Use `[[move_list]]` rows to describe changes to the imported Move List. The variant uses the
imported skins and signature perks. To supply a new model, movement, scripts or original moves,
make a separate [fighter package](fighter-format.md). A variant cannot inherit from another mod.

In [Quick play](mods.md#quick-play), pick your variant and choose a backup from the
original roster before each search. You play the variant if everyone has it enabled
with matching gameplay. Otherwise you play the backup you chose. In a custom lobby, your variant appears
in fighter selection when everyone playing has matching gameplay enabled.

A variant's gameplay digest includes its base key, import compatibility and attack changes.
A different hit value counts as a different gameplay revision, even if the package name
and version are identical.
