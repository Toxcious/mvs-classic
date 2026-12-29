# MVS Classic modding guide

**[Install a mod](#install-a-mod)** · **[Play online](#playing-online)** · **[Replays](#career-replays-and-highlights)** · **[Creator resources](#creator-resources)**

| I want to… | Start here |
| --- | --- |
| Give a new fighter its own moves, stats, model and sounds | [Make your first fighter](making-fighters.md#quick-start). One text file gives you a playable robot. |
| Change a portrait, skin, stage background, voice or menu colour | [Make a cosmetic](making-cosmetics.md). Replace a visual or sound in an Open Beta pak. |
| Find out what a pak can change | [Supported changes and limits](#what-a-cosmetic-mod-can-change) |
| Change an attack on a separate playable fighter | [Make a fighter variant](fighter-variants.md) |
| Make a stage with your own models, music, platforms and hazards | [Make a stage](making-stages.md) |
| Add a custom game rule or scoring mode | [Make a rule](making-rules.md) |

## Install a mod

Open **Mods** in the launcher. Drag a ZIP onto the window, or choose **Open mods folder** and
copy your mods there. All four tabs open the same folder. The launcher checks what each file
contains and shows it on the right tab. You can also put a ZIP in the folder and accept the
installation prompt. To return to this page, choose **Modding guide** at the bottom of any tab.

```text
data/mods/
  SignalBlue.pak
  Rivet/
    fighter.toml
  Feint/
    fighter.toml
  Landing/
    stage.toml
    layout.json
  MeteorShower/
    mutator.toml
  HoldTheLine/
    mode.toml
```

| Tab | What goes there | When it takes effect |
| --- | --- | --- |
| [Fighters](#custom-fighters) | One folder per fighter or variant, with `fighter.toml` | Adds a playable character. In [Quick play](#quick-play), choose an original fighter as backup |
| [Cosmetics](#cosmetic-mods) | Open Beta `.pak` files, loose or one folder down | Changes how the game looks or sounds on your PC |
| [Stages](#stages) | A folder with `stage.toml` | When you play that stage |
| [Rules](#rules) | A folder with `mutator.toml` or `mode.toml` | When the host selects it for an offline or private online custom game |

Keep each manifest in its own folder with the files it uses. You can put several of those
folders side by side in one ZIP. Each gets its own switch and can be updated or removed
separately. Select the mods you want and turn on the switch at the top of each tab you use.
Turning off a whole tab remembers its switches. The game loads your choices when you press **Play**.

Review new gameplay mods before enabling them. A single new fighter dropped onto the launcher
comes checked after it passes inspection. New fighters from a mixed download, downloaded
stages and rules start off. New cosmetics start on. If you copied a folder into `data/mods`
yourself, use your file manager to update or remove it.

**Upgrading an older installation.** Keep a copy of the old data folder if you plan to use
the old launcher again. The new launcher brings earlier fighter and cosmetic folders together
when it can do so without replacing files. It keeps existing switches and cosmetic order.
If two copies conflict, check the paths shown in Mods and move the unwanted copy outside
the library. A shared drive may keep its old folders in place. If the launcher finds a
damaged cosmetic list, it saves a numbered backup such as `mods.bad-1.json` in your data
folder. Review your choices before turning cosmetics back on.

## Stages

Moonbridge comes with the game. Turn it off to hide it. To build your own version,
start with the [Moonbridge example](making-stages.md#choose-a-starting-point).
For a stage with original art, start with **Blank**. You can [export animated
models from Blender](stage-scenes.md#export-a-glb), add lights and particles,
and give the stage its own looping soundtrack.

Turn on **Use custom stages** and check the stages you want. Pick a compatible stage in
Local Play or a custom game. To practise on a stage that supports 1v1, pause in the Lab
and open the stage selector. Quick play can draw stages [everyone shares](#playing-online).

If someone edits a stage in place, check it and turn it on again. A change to a warning
light or a sound can matter during play. To update a launcher installation, drop in the
new version and check the name and author before confirming. The previous copy stays in
`data/mods/.mod-install/`. [Replays](#career-replays-and-highlights) keep their own copies.

## Rules

Turn on **Use custom rules** and check the rules you want. In an offline custom game or
a private online lobby, the host picks **Custom rules** under **Experimental**. A mutator
adds an effect, such as a falling hazard. A mode changes how you score or win. Choose up
to four rules, including at most one mode. Check each stage for required features such as
a scoring zone. Rules you install stay inactive in Quick play, Local Play and the Lab.

## Custom fighters

1. Choose **Open mods folder**. Copy in one folder per fighter with `fighter.toml` directly inside it.
   For example, use `data/mods/palm/fighter.toml`. You can also drop one fighter ZIP or folder onto the launcher
   to have it check and install a copy.
2. Turn on **Use custom fighters** and check the fighters you want to use. You can turn the whole collection
   off without uninstalling it.
3. Start the game. Try your fighter in a human slot in the Lab or Local Play before going online.
   Bots use the original roster.

For a manual installation, update or remove the folder you copied in Explorer. Turn off the fighter before
removing it. For a launcher installation, drop the updated package onto the launcher and choose **Replace**.
Back up local edits first. Use **Remove** to move an installed copy to a backup.
Look under `data/mods/.fighter-install/recovered-<number>/` for the previous files.

To create one, see [Making a fighter](making-fighters.md).

## Playing online

### Quick play

Everyone searches together, even players with no mods. Pick an original fighter to search
as usual. If you choose a custom fighter or variant, **pick a backup from the original
roster** before each new search. Your first choice stays on screen while the game searches.

When a match is found, the game checks each player's first choice separately. You play
your custom fighter if everyone has the same fighter ID enabled with matching gameplay.
Otherwise you play your backup. Everyone goes straight to perks. For a rematch, choose
from the group's shared roster as usual.

In 2v2, all four players need your fighter enabled, including your party partner.
For example, you pick Spark, your teammate picks Palm and both opponents pick original
fighters. Everyone has the same Palm, but one opponent lacks Spark. Only you switch to
your backup. Your teammate still plays Palm.

For the first **10 seconds**, Quick Play looks for a group that can use your custom
fighter. A compatible match can start immediately. If your party partner lacks your
fighter, Quick Play skips the wait for that pick. Once the window ends, your backup
is eligible without restarting your search. You still need enough players for a match.

To keep your first choice, Quick Play can accept up to 10 ms of extra one-way delay
at the start, 12.5 ms after 5 seconds and 15 ms from 10 seconds onwards. The normal
connection limit still applies. Choosing an original fighter adds no wait, even if
you have custom fighters or stages enabled.

Each player offers up to 64 enabled downloaded stages that support the selected modes.
The draw adds a stage to the regular pool only if everyone offers the same revision for
that mode, including scenery and sound. Cosmetic paks stay local. Quick play never selects
a downloaded rule.

### Custom lobbies

Everyone needs the **same enabled custom fighters**, including fighters nobody picks.
If you have Palm and Spark enabled and your friend only has Palm, turn off Spark or have
your friend enable it before joining.

The host chooses a stage rotation and any custom rules. Everyone playing needs matching
versions of those stages and rules and the same rule settings. Other installed stages and
rules can differ. Use **Keep shared stages** to remove unavailable stages from this rotation.
If no stages remain, choose a regular stage. Fix a rule mismatch separately. Spectators
need the drawn stage and the active rules.

### If you can't join

- **Checking fighters...** means the game is still reading your files. The list updates when it finishes.
- **Check fighter files** opens the local error. In **Mods**, reinstall or turn off a missing or invalid
  fighter, remove any duplicate copies and enable at most 64 fighters for online play.
- If the game resets damaged fighter settings, it keeps the old list as `fighters.bad.json` or a numbered
  backup beside it. Your installed fighters stay in place. Turn your selections back on in **Mods**.
- If a lobby needs a different set, the game lists the fighters to install, turn on, update or turn off.
  Get matching files from the author. The game never transfers mods between players.

### Career, replays and highlights

A match with mods earns the same career credit as any other match in that mode.
KO Cam and Play of the Match follow the usual settings and conditions. The game records
Versus, Local Play, Custom Games and online matches, including matches you watch. The Lab,
tutorials, Arcade, Waves, Gauntlet and layouts supplied through `--stage-layout` are excluded.

The game saves each approved version of a fighter, stage or rule in `data/replay-mods/`
the first time a recording needs it. Recordings share that copy. You can disable or
update the mod and still watch the earlier match. Playback leaves your switches alone.
After you delete the last local recording that needs a revision, the game cleans up its
copy the next time it closes normally.

**Sharing a replay?** A `.mvsreplay` file identifies the mods the match used. It contains
no mod files. Playback never downloads or installs anything. If the game couldn't save
a copy or you're watching on another PC, get the exact missing version from the author
and enable it in **Mods**. Keep the original ZIPs if you move recordings outside the game.

| Replay format | What the match used |
| --- | --- |
| v2 | Original fighters and an included stage, with no downloaded rules |
| v3 | A downloaded stage with original fighters and no downloaded rules |
| v4 | At least one custom fighter or custom rule used in the match, on any stage |

## Cosmetic mods

To make your own, see [Making a cosmetic](making-cosmetics.md).

Choose **Open mods folder** and copy an Open Beta `.pak` file into `data/mods/`. A pak one folder down also works.
Alternatively, drag a `.pak` or `.zip` onto the launcher window. Keep each `.sig` file beside its matching pak.
Assets inside a fighter, stage or rule folder stay private to that mod.

The launcher enables a new pak and applies your choices automatically when you press **Play**.
If that fails, the launcher explains why and offers **Play without cosmetics**.

To remove a cosmetic mod, choose **Remove** and confirm. The launcher moves the `.pak` to a numbered
folder in `removed-mods` beside `mods`. To restore it, move the file back into `data/mods/`.

### What a cosmetic mod can change

- Looks and sound work: models, textures, recolours, materials, portraits, effects, stage looks, voices and music.
- A pak cannot change moves, stats, hit boxes or stage collision. The launcher lists gameplay files such as
  Blueprints and collision data as ignored. The visual changes can still work.
- A fighter's character data and skin data give their looks only: the fighter's and the skin's names, the franchise
  and bio, the colours, the portraits and icons, and the skin's meshes and materials (a mesh at a new path too, and
  a sub-mesh only the mod's skin lists). The rest stays as the beta had it: the list of skins and its order, unlocks,
  ids and everything a match reads.
- A sub-mesh only the mod's skin lists shows only when its name is one of the fighter's own model parts. A part the
  beta keeps hidden until a move uses it (a weapon, a prop) starts hidden for the mod too. Any other name never shows.
- A name a mod gives shows as the mod wrote it.
- Data tables only the menus read are taken whole: the loading-screen tips, the button icons, the menu colours, the
  class icons and names, the shop's tiles, the Glossary and each fighter's Move List.
- Mods made for the 2024 game are refused: they are a different format.
- `.sig` files are not needed.
- In a team match, team colours tint a model mod. Turn off "Characters use team colors" (Settings, Interface) to see
  the mod's own colours.

### The order of cosmetic mods

When two mods change the same thing, the one lower in the list wins. The page marks both and names the winner. Drag
a mod to change the order. Switch **Use cosmetic mods** off to test a problem without
any paks. That switch leaves your custom fighter selection alone.

### When a file of a cosmetic mod does not work

A file the game cannot read keeps the beta's own in its place, so a mod may show partly (its model with the beta's
texture, say). A part a mod names but does not hold, or holds empty, is left out and the rest of the mod still
shows: a material draws as the engine's grey grid, a texture as plain white, a sub-mesh, a prop, a piece of
a stage or a picture is not drawn. The list marks affected mods and shows how many files failed or were left out.

## Creator resources

Use the examples and documentation for the version of MVS Classic you play. Keep a working copy
of your mod outside the installation folder so you can test the same ZIP you plan to share.

### Custom fighters

| Task | Where to start |
| --- | --- |
| Make a first move | [Palm](making-fighters.md#quick-start) is a complete one-file fighter. Test its punch in the Lab. |
| Adapt an example | [Spark](../examples/lab-fighters/spark) has a scripted meter. [Rivet](../examples/lab-fighters/rivet) has a model and animations. [Browse all examples](../examples/lab-fighters/README.md). |
| Define moves and stats | The [fighter format](fighter-format.md) describes the fields in `fighter.toml` and how to split moves across files. |
| Add a scripted ability | Start with the [script walkthrough](making-fighters.md#scripts), then check the [available calls and limits](../crates/mvs-script/README.md). |
| Add art and sound | [Prepare a GLB model](../tools/fighter-assets/README.md) or look up [animations, effects, HUD and sound](fighter-presentation.md). |
| Organize files | [Move assets into folders](making-fighters.md#organize-your-files) and use [`files.toml`](fighter-format.md#organizing-files) to point to them. |
| Edit one attack or effect at a time | [Split a full fighter into JSON files](making-fighters.md#split-an-advanced-fighter). The game puts them together when it loads the fighter. |
| Check a package | Run [`fighter-check`](making-fighters.md#check-a-package) on the folder. Review warnings and [common errors](making-fighters.md#common-errors). |
| Verify gameplay | [Test in the Lab](making-fighters.md#testing) or replay the same inputs with [`fighter-trial`](../examples/fighter-trials/README.md). |
| Publish an update | [Package your fighter](making-fighters.md#packaging-and-sharing). Keep its ID and raise its version. |

### Stages and rules

Start with [Landing](making-stages.md#make-landing) to build a floor and spawn points, or
use [Switchyard](making-stages.md#choose-a-starting-point) to try moving platforms.
[Run a trial](making-stages.md#run-a-trial) before sharing the stage. To change how a
match scores or add an effect across stages, [make a rule](making-rules.md).

### Cosmetics

Follow the [portrait walkthrough](making-cosmetics.md) to find an asset, prepare your replacement
and build a pak. [Test with the pak on and off](making-cosmetics.md#test-it) before you
[share it](making-cosmetics.md#share-it). If the original still appears, check
[load order](#the-order-of-cosmetic-mods) and [file warnings](#when-a-file-of-a-cosmetic-mod-does-not-work).
