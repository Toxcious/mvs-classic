# MVS Classic modding guide

**[Install a mod](#install-a-mod)** · **[Creator resources](#creator-resources)** · **[Play online](#playing-online)**

| I want to… | Start here |
| --- | --- |
| Give a new fighter its own moves, stats, model and sounds | [Make your first fighter](making-fighters.md#quick-start). One text file gives you a playable robot. |
| Change a portrait, skin, stage background, voice or menu colour | [Make a cosmetic](making-cosmetics.md). Replace a visual or sound in an Open Beta pak. |
| Find out what a pak can change | [Supported changes and limits](#what-a-cosmetic-mod-can-change) |
| Give an existing fighter a different attack or change a stage's collision | A cosmetic cannot do this. For your own moves, add a separate fighter. There is no stage layout package in the Mod Library. |

## Install a mod

**Already have a ZIP?** Open **Mods** in the launcher and drop the ZIP on either tab. The launcher
uses the contents to pick the tab. Enable the mod and its tab's top switch, then press **Play**.
Keep fighter and cosmetic downloads in separate ZIPs.

**Already unpacked it?** Choose the matching tab and select **Open mods folder**. Copy in the
fighter folder or cosmetic pak. The list updates automatically.

On startup the launcher moves existing fighters from `fighters/` to `mods/fighters/` and cosmetic paks
from `mods/` to `mods/cosmetics/`. It keeps your switches and load order. If a destination already exists,
the launcher leaves both copies in place and shows a warning.

Turning off the top switch dims that list. Turn it back on to restore your previous selections.

| What you have | Where to install it | What changes |
| --- | --- | --- |
| A folder or ZIP containing `fighter.toml` | [Custom fighters](#custom-fighters) | Adds a playable fighter with its own moves. |
| A `.pak` or ZIP of paks for the 2022–2023 open beta | [Cosmetic mods](#cosmetic-mods) | Changes what you see or hear locally. |

## Custom fighters

1. Choose **Open mods folder**. Copy in one folder per fighter with `fighter.toml` directly inside it.
   For example, use `mods/fighters/palm/fighter.toml`. You can also drop one fighter ZIP or folder onto the launcher
   to have it check and install a copy.
2. Turn on **Use custom fighters** and check the fighters you want to use. You can turn the whole collection
   off without uninstalling it.
3. Start the game. Try your fighter in a human slot in the Lab or Local Play before going online.
   Bots use the original roster.

For a manual installation, update or remove the folder you copied in Explorer. Turn off the fighter before
removing it. For a launcher installation, drop the updated package onto the launcher and choose **Replace**.
Back up local edits first. To delete an installed copy, choose **Remove** and then **Delete files**.

To create one, see [Making a fighter](making-fighters.md).

## Playing online

Quick play pairs people who enabled **exactly the same set of custom fighters**. The same check applies
when you join a custom lobby. It compares each fighter's ID and gameplay data. The version number alone
doesn't guarantee a match. Everyone needs the same set even if nobody picks a custom fighter.
A match with custom fighters enabled stays out of career statistics.

For example, if you have Palm and Spark enabled and your friend only has Palm, turn off Spark or
have your friend install and enable it. If Palm differs, get the same package from the creator.
The game never transfers fighters between players. Make changes in the launcher and restart the game.

You can enable up to 64 fighters online. Cosmetic paks can differ. Disable **Use custom fighters** to play
with people who have no custom fighters enabled. You can keep your cosmetic mods.

## Cosmetic mods

To make your own, see [Making a cosmetic](making-cosmetics.md).

Choose **Open mods folder** and copy an Open Beta `.pak` file into `mods/cosmetics/`. A pak one folder down also works.
Alternatively, drag a `.pak` or `.zip` onto the launcher window. From a ZIP the launcher extracts only paks
and accompanying `.sig` files.

The launcher enables a new pak and applies your choices automatically when you press **Play**.
If that fails, the launcher explains why and offers **Play without cosmetics**.

To remove a cosmetic mod, choose **Remove** and confirm. The launcher moves the `.pak` to a numbered
folder in `removed-mods` beside `mods`. To restore it, move the file back into `mods/cosmetics/`.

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

When two mods change the same thing, the one lower in the list wins; the page marks both and names the winner. Drag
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
| Publish an update | [Package one fighter per ZIP](making-fighters.md#packaging-and-sharing). Keep its ID and raise its version. |

### Cosmetics

Follow the [portrait walkthrough](making-cosmetics.md) to find an asset, prepare your replacement
and build a pak. [Test with the pak on and off](making-cosmetics.md#test-it) before you
[share it](making-cosmetics.md#share-it). If the original still appears, check
[load order](#the-order-of-cosmetic-mods) and [file warnings](#when-a-file-of-a-cosmetic-mod-does-not-work).
