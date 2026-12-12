# Reading the beta's Blueprints

The fighters' behaviour is Blueprint bytecode in the beta's packages. These tools turn your own copy of it into text
you can read and search. Everything they write goes under `extract/`, which git ignores: it is the game's material
and never committed (AGENTS.md "Never commit the game's material").

You need Python 3, Node and, for the dumper, the .NET 10 SDK. `cargo dev setup <paks dir>` must have run.

## From a package to pseudo-code

1. Find the package. `cargo dev dump list <regex>` lists the paths in your paks that match:

   ```
   cargo dev dump list "Characters/Shaggy/.*\.uasset$"
   ```

2. Dump it as JSON. The plain dump holds an asset's properties; with `CUE4_SCRIPT=1` it holds the bytecode too. The
   tools look for the two in these folders:

   ```
   cargo dev dump json "Characters/Shaggy/.*\.uasset$" extract/json
   $env:CUE4_SCRIPT = "1"; cargo dev dump json "Characters/Shaggy/Blueprints/.*\.uasset$" extract/json-bytecode
   ```

3. Render the bytecode as pseudo-code, one file a package, under `extract/pseudo/<area>/`:

   ```
   python tools/analysis/render_missing.py extract/json-bytecode/<path>/<Package>.json <area>
   ```

   `python tools/analysis/kismet_pseudo.py <file.json> [function ...]` prints a render without writing it.
   `python tools/analysis/rerender.py --write` renders again what a change to `kismet_pseudo.py` made stale.

`cargo dev dump` reads the paks' key from your own exe, as the importer does, and hands it to the dumper. It is never
printed and never stored.

## Reading the result

| Tool | Answers |
|---|---|
| `xref.py <name>` | who defines, calls, writes or reads a name, across `extract/pseudo` |
| `bp_class.py <Asset>` | one Blueprint: its parent, components, defaults, binds and latent links |
| `kismet_flow.py <bp.json> <function> <offset>` | the statements reachable from one entry of an ubergraph |
| `uber_follow.js <pseudo.txt> <function> <offset>...` | the statements from an offset, through plain gotos |
| `latent_links.js <bytecode json or class>` | each latent call (a Delay and its like) and where it resumes |
| `notify_uses.py <notify class> [folder ...]` | the montages that use a notify, with times and properties |
| `abp_sm.js`, `abp_node.js`, `abp_handlers.js` | an Animation Blueprint's state machines, nodes and handlers |
| `bt_tree.js`, `bt_inject.js` | a Behavior Tree as an indented tree; its dynamic subtrees |
| `ue_prop_offsets.py <exe> <name>...` | where the exe keeps a reflected property (for native code reading) |

The header of each says how to run it.

## What a decode is worth

A render is a lead, not a fact: check a rule against the bytecode's own offsets and the data it reads before porting
it, and mark what you could not check with `// Unverified:` in the code (AGENTS.md "What the game is").
