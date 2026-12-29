# MVS Classic modding guide

Open **Mods** in the launcher. **Fighters**, **Cosmetics**, **Stages** and **Rules** all use
one folder, `data/mods/`. The launcher sorts each mod into the right tab.

[Install a mod](#install-a-mod) · [Update or remove a mod](#update-or-remove-a-mod) · [Play online](#playing-online) · [Share a replay](#career-replays-and-highlights) · [Make a mod](#creator-resources)

**Only see two tabs?** Use the [0.5.0 guide](https://github.com/Toxcious/mvs-classic/blob/v0.5.0/docs/mods.md) for that launcher.

## Install a mod

1. **Drop the ZIP onto the launcher.** One ZIP can contain several mods. If you already unpacked it,
   choose **Open mods folder** and copy each mod folder or cosmetic `.pak` directly inside.
   If you copy a ZIP there, choose **Install** when prompted.
2. **Choose your mods.** If the switches are grey, choose **Enable all** at the bottom of the tab.
   Turn on the mods you want. The number beside each tab shows how many are active.
3. **Press Play.** Restart the game if it was already running.

| Tab | Example inside `data/mods/` | What you can do | Make your own |
| --- | --- | --- | --- |
| [Fighters](#custom-fighters) | `Palm/fighter.toml` | Add a fighter or a separate version of an existing one | [First fighter](making-fighters.md#quick-start) · [Variant](fighter-variants.md) |
| [Cosmetics](#cosmetic-mods) | `SignalBlue.pak` | Change a model, portrait, colour or sound on your PC | [Portrait tutorial](making-cosmetics.md) |
| [Stages](#stages) | `Landing/stage.toml` | Play on a new map with its own platforms, scenery and music | [First stage](making-stages.md#make-landing) · [Original scenery](stage-scenes.md) |
| [Rules](#rules) | `MeteorShower/mutator.toml` or `HoldTheLine/mode.toml` | Add a hazard or change how a custom game is won | [Try two rules](making-rules.md#try-two-rules-together) |

**Missing a fighter, stage or rule?** Open its folder. You should see its `.toml` file right there.
For example, move `Landing` directly into `data/mods/` if you have `data/mods/Stages/Landing/stage.toml`.
Keep `layout.json` and the rest of the stage files with it. Cosmetic paks can sit loose or one folder down.

Review the switches after installing. New cosmetic paks and a fighter dropped on its own
start selected. Fighters from a mixed ZIP, downloaded stages and rules start unselected.
Fighters are paused by default.

### How large can a mod be?

A ZIP can contain up to 16 GiB of unpacked mods and 4,096 entries, counting folders.
The launcher checks each mod separately. Audio, textures, scripts and other formats
also have their own limits.

| Type | Per file | Total |
|---|---:|---:|
| Cosmetic | 8 GiB per pak | One pak plus its optional signature |
| Fighter | 512 MiB | 4 GiB |
| Stage | 512 MiB | 2 GiB across up to 512 files |
| Rule in a ZIP | 64 KiB manifest, 256 KiB script | 512 KiB |

You can enable stages without a combined size limit. The game checks their revisions
at startup and loads the art and sound for a preview or match when needed. A large
library can still take time to check. Restart after editing a stage and approve the
new version in the launcher.

## Update or remove a mod

- **Pause a tab.** Choose **Disable all**. The switches turn grey and keep their positions.
  **Enable all** restores just the mods you had switched on. Other tabs stay as they were.
- **Turn off one mod.** Use its switch. Its files stay installed.
- **Remove a mod.** Turn it off, choose **Open mods folder** and move its folder or `.pak` out of the
  library, or delete it there. If a pak has a matching `.sig` file, move or delete that too.
- **Update a fighter, stage or rule.** If you installed it through the launcher, drop the new
  version onto the window. Check the name and author before choosing **Replace**. If you copied
  it yourself, back up your edits and replace the folder yourself. Check the switch afterwards.

**Upgrading from an older launcher?** Back up your data folder first. The launcher brings older
fighter and cosmetic folders together and keeps their switches and cosmetic order. If two copies
conflict, check the paths shown in **Mods** and move the unwanted copy outside the library.
On shared drives, some files may stay in their old folders. If the launcher recovers a damaged
cosmetic list, it saves a numbered backup such as `mods.bad-1.json` in your data folder.

## Custom fighters

Turn on the fighter in **Fighters** and try it in a human slot in the Lab or Local Play.
Bots use the original roster. A [variant](fighter-variants.md) gets its own slot alongside
the original fighter. For [Quick Play](#quick-play), choose an original fighter as a backup.

When the launcher replaces a fighter, it saves the previous files in
`data/mods/.fighter-install/recovered-<number>/`.

## Cosmetic mods

Use `.pak` files made for the **2022–2023 Open Beta**. The 2024 game uses a different format.
If a pak has the same file name as one already installed, choose **Replace** to update it
or **Cancel** to keep your copy. The launcher backs up the old pak and its signature, if it
has one, together under `data/mods/.mod-install/`.

The launcher applies cosmetics when you press **Play**. If that fails, choose **Play without cosmetics**.
See [what a cosmetic can change](#what-a-cosmetic-mod-can-change) for details.

### The order of cosmetic mods

When two paks change the same thing, **the lower one wins**. Drag a row to change the order.
Use **Ctrl + Up** or **Ctrl + Down** to move a selected row with the keyboard.
If only part of a mod appears, check the [file warnings](#when-a-file-of-a-cosmetic-mod-does-not-work).

## Stages

Moonbridge comes with the game. Turn it off to hide it. Pick an enabled stage in Local Play or
a custom game. To practise on a stage that supports 1v1, pause in the Lab and open the stage
selector. Quick Play can draw [stages everyone shares](#quick-play).

If someone edits an installed stage, review the changes and turn it on again. Even a change
to a warning light or sound can affect play. When the launcher replaces a stage, it keeps
the previous copy in `data/mods/.mod-install/`.

## Rules

Enable the rules you want in **Rules**. In an offline or online custom game,
the host chooses **Experimental → Custom rules → Mode and mutators**. New online rooms
are public by default. Choose **Private** if you only want invited players to join.

A **mutator** adds an effect, such as a falling hazard. A **mode** changes how you score or win.
Choose up to four rules, including at most one mode. Some rules need a stage with a particular
feature, such as a scoring zone. Quick Play, Local Play and the Lab leave custom rules off.

## Playing online

### Quick Play

Everyone joins the same queue. If you pick a custom fighter or variant, **choose a backup
from the original roster** before each search. You play your first choice if everyone in the
match has it enabled with the same ID and gameplay data. Otherwise you play your backup.

The game checks each choice separately. In 2v2, suppose you pick Spark and your teammate picks
Palm. Everyone has Palm, but one opponent lacks Spark. Only you switch to your backup. Your
teammate still plays Palm.

Quick Play spends up to **10 seconds** looking for a group that can use your custom fighter.
A compatible match can start immediately. If your party partner lacks your fighter, your
backup is eligible right away. Picking an original fighter adds no wait.

The stage draw can include a downloaded stage when everyone has the same revision enabled
and the stage supports the selected mode. This includes matching scenery and sound.
Your cosmetic paks can differ.

### Custom lobbies

You can join friends with different mods. The lobby checks what the people in the player
slots have enabled. Your launcher switches stay as you left them.

**Mods** appears when anyone in the room has gameplay mods enabled. It groups fighters,
stages and rules by whether you can play with them.

- **Match pool** shows mods the host allows and the players share.
- **Blocked** shows mods the host allows but the players can't use together. Look beside
  each player's name to see who is missing a mod or has a different version.
- **Off for this lobby** shows mods the host switched off for this room.

If you're hosting, switch mods **On** or **Off** between matches.
Switching a blocked mod on still requires matching copies. Pick your stages in **Select Maps**
and choose rules in **Experimental** as usual. The switches leave those choices intact.
They stay with the room through leader changes and reset when you create a new lobby.

The list includes up to 64 mods per type per person, plus the host's selections.
A question mark means the list couldn't confirm a copy. The game checks the actual
selection separately. Cosmetic changes stay local.

- **Fighters** are available when everyone playing has matching gameplay files. If you have Palm and Spark
  and your friend only has Palm, you can both pick Palm or any original fighter. Different
  gameplay files for the same fighter make that fighter unavailable. You choose after the
  host starts, so you never need a backup in a custom lobby.
- **Stages** come from the host's selection. If your friend lacks Switchyard, the game
  skips it and draws from the remaining compatible stages. Switchyard returns with its
  weather setting when everyone playing can use it again. If no stages work, the host
  must choose another stage that supports the players and rules.
- **Rules** apply when everyone playing can use the host's chosen version and settings.
  The game skips each unshared rule automatically, then checks the stages again. It keeps
  the host's choices for the next group. If a scoring mode drops out, normal scoring applies.

The roster and rotation stay fixed through rematches. **Winner Stays On** checks each
new pair. People in line and spectators never limit the players' choices. If you're missing
a fighter, you may have to wait for picks to lock. You can watch when you have the fighters
actually picked, the drawn stage and the active rules. Otherwise you stay in the room and
automatically join the next match you can watch.

### If you can't join

- If **Check fighter files** appears when you confirm a mode, the notification tells you what went
  wrong. In the launcher's **Mods** tab, reinstall or turn off a missing or invalid fighter,
  remove duplicate copies and enable at most 64 fighters for online play.
- If the game resets damaged fighter settings, it keeps the old list as `fighters.bad.json` or a numbered
  backup beside it. Your installed fighters stay in place. Turn your selections back on in **Mods**.
- To play an unavailable mod together, get matching files from the author, enable the mod
  and restart the game. The game never transfers mods between players.

### Career, replays and highlights

To share a replay, keep the exact versions of the mods you played with. A `.mvsreplay` file
identifies those versions and contains no mod files. On another PC, install the matching
versions and enable them in **Mods**. Playback never downloads or installs a mod.

The game saves each approved version of a fighter, stage or rule in `data/replay-mods/`
the first time a recording needs it. Recordings share that copy. You can disable or
update the mod and still watch the earlier match. Playback leaves your switches alone.
After you delete the last local recording that needs a revision, the game cleans up its
copy the next time it closes normally.

| Replay format | What the match used |
| --- | --- |
| v2 | Original fighters and an included stage, with no downloaded rules |
| v3 | A downloaded stage with original fighters and no downloaded rules |
| v4 | At least one custom fighter or custom rule used in the match, on any stage |

## Cosmetic reference

### What a cosmetic mod can change

- **Models and skins.** Replace meshes, textures, materials, colours, portraits and effects.
  A new part must use one of the fighter's existing part names. A hidden weapon or prop stays
  hidden until the move that uses it.
- **Sound and scenery.** Replace voices, music and stage visuals. To change platforms or
  collision, [make a stage](making-stages.md) instead.
- **Menus.** Change display names, bios, icons, colours, loading tips, shop tiles, Glossary
  entries and Move List text. A new description does not change how an attack works.
- **Gameplay.** The game ignores moves, stats, hit boxes and collision data in a cosmetic pak.
  To change an attack, [make a fighter variant](fighter-variants.md#change-one-hit). The original
  roster, skin order and unlocks stay the same.

In team matches, the game tints models with team colours. Turn off **Characters use team colors**
in **Settings → Interface** to see a mod's own colours.

### When a file of a cosmetic mod does not work

Check the warning under the mod. A file the game cannot read falls back to the original.
Missing or empty files can leave a grey grid in place of a material, a white texture or
a missing model part. Disable other paks that change the same asset, then test again.

## Creator resources

Use the examples and documentation for the version of MVS Classic you play. Keep a working copy
of your mod outside the installation folder so you can test the same ZIP you plan to share.

### Fighter examples and tools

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

- [Make Landing](making-stages.md#make-landing) to build your first floor and spawn points.
- [Start from Blank](making-stages.md#choose-a-starting-point) to use your own scenery.
  [Export a model from Blender](stage-scenes.md#export-a-glb), [animate a prop](stage-scenes.md#animate-a-prop)
  or [add music and sound](making-stages.md#add-music-and-sound).
- Try [Switchyard](making-stages.md#choose-a-starting-point) for moving platforms. Test it
  with [Meteor Shower and Hold the Line](making-rules.md#try-two-rules-together).
- [Run a trial](making-stages.md#run-a-trial) before you [package the stage](making-stages.md#share-one-stage).

### Cosmetics

Follow the [portrait walkthrough](making-cosmetics.md) to find an asset, prepare your replacement
and build a pak. [Test with the pak on and off](making-cosmetics.md#test-it) before you
[share it](making-cosmetics.md#share-it). If the original still appears, check
[load order](#the-order-of-cosmetic-mods) and [file warnings](#when-a-file-of-a-cosmetic-mod-does-not-work).
