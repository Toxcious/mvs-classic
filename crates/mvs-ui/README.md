# mvs-ui

Everything the player sees over the 3D picture: the menus, the match HUD, the results screen and the launcher's
screens. The menus and the HUD run the beta's own widget trees (its UMG widget Blueprints, read by the importer into
the store's `ui` kind) through a small Slate of our own: instantiate, lay out, animate, paint into an element list.
The behaviour the Blueprints' graphs had is ported by hand, one Rust controller per widget class. The element list
is drawn on Direct3D 11 with the beta's Slate shaders and UI materials, over the renderer's picture. The text comes
from the beta's own fonts through FreeType (`mvs-freetype`) and its strings from the player's `Game.locres`.
`mvs-app` runs all of it: it owns the window, the frame loop, the sound and the match, and talks to this crate
through `MenuScreen`, `Hud`, `element::Ui` and the launcher's `Model` / `Action`.

## Words you will meet
- **Slate / UMG**: Unreal's UI layers. UMG is the widget Blueprints the beta authored; Slate lays them out and
  paints them. `slate.rs` is our subset of both.
- **Widget class / user widget**: a widget Blueprint (`UI_MainMenu`). A class placed inside another's tree is a
  user widget; it gets its own controller.
- **Slot**: the layout settings a child has in its parent (padding, alignment, size rule, Z order).
- **Visibility**: `Vis::Collapsed` takes no space; `Vis::Hidden` keeps its space and draws nothing.
- **Modal**: a screen shown over the others by `Manager::show_modal` under a string id (`"mapSelector"`); one
  modal per id is up at a time.
- **Fader**: the full-screen black the manager fades in and out during a level transition.
- **`<Blueprint> ubergraph @1234`**, or short forms such as `PM@1234` (`UI_PreMatch`) and `PGI@1234`
  (`PandaGameInstance`): the bytecode offset in that Blueprint where the ported logic is. Comments cite them so a
  reader with the beta can check the port.
- **`H_*` / `D_*` constants**: a controller's own ids for its callbacks (`H_` an event handler, `D_` a delay). A
  base like `0x100` plus an index gives one id per row or card.
- **The oracle**: an earlier TypeScript version of the game the port was checked against. Comments and the tape
  formats name it; it is not in this repo.

## Where to start reading
1. `bundle.rs`: `Bundle`, one entry of the `ui` kind (`hud` or `menu`): widget classes (`ClassData`, a `WData`
   tree each), animations, typefaces, palette, materials, textures, and the menu's data tables.
2. `slate.rs`: `Tree` (a class instantiated; widgets by `WidgetId`), `Widget`, `layout`, `apply_anim`, `paint`.
3. `element.rs`: `ElementList` (what a paint produces) and `Ui`, which draws it on D3D11.
4. `text.rs`: `Fonts` (faces, shaping, the glyph atlas) and `GameText` (the player's localized strings).
5. `menu/view.rs`: `MenuView`, the one tree of a menu screen, its layers, controllers, animations, delays,
   input routing and paint. `TREE_OF` and `OWN_TREES` at the top list the port's own screens.
6. `menu/controller.rs`: the `Controller` trait (the Blueprint's events as methods), `Cx` (what a controller may
   touch), `Handler`, `Event<T>`.
7. `menu/registry.rs`: `make`, the widget class to controller table. A class with no arm is a plain tree.
8. `menu/manager.rs`: `Manager`, the UI manager: focus and navigation over the interactors, the modal stack,
   dialogs, notifications, timers and level transitions.
9. `menu/screen.rs`: `MenuScreen`, a view plus its input and pads; `frame` is the menus' frame.
10. `hud.rs`: `Hud`, the match HUD. Its parts are in `hud/`.
    `hud/replay_bar.rs` draws saved matches' playback controls using the timeline and
    device prompts in `hud/replay_ui.rs`.
11. `launcher/mod.rs`: the launcher's `Model` (what to show), `Action` (what the player chose), `LauncherUi`.
12. `menu/lineup.rs` lays out the fighter and perk cards shared by spectators, late joins and
    player lineups that outgrow the standard pre-match scene.
13. `spectator.rs` handles local camera cuts, shortcuts and visibility. The controls in
    `menu/screens/spectator_hotkeys/` share their placement with pointer hit testing.
    `hud/split.rs` projects match markers into the two camera views.

Controller Setup lives in `menu/widgets/preferences/setup.rs`. Its diagram uses the painted transform
of a Slate Image to draw a mesh, like the colour picker. `controllers::Device.model` selects the physical
shape, independently of the prompt override. For a new controller, classify it in the app's `pad_sdl.rs`,
place the controls in `setup/diagram.rs`, then add its case profile to `diagram/art.rs`. Exercise the
layout in `tests/settings_pages.rs` with `MVS_CONTROLLER_SHOTS` pointing to an existing preview folder.

The menu folders: `menu/widgets/` holds the controllers of widget classes used across screens (the home screen,
the settings pages, the shop, the lobby pages), `menu/widgets/controls/` the shared controls (buttons, drop menus,
toggles, tooltips, the interactor every focusable control is), and `menu/screens/` the screens a level opens with
their own widgets (the Lab, the pre-match screen, results, the stage select screen). `menu/lobby/` is the custom
lobby's state. The rest of `menu/` is the services the controllers share (`session.rs` what the menus keep between
screens, `scene.rs` and `online.rs` the commands they send the program, `prefs.rs` the settings pages' rules).

The [Lab Tools editor](src/menu/screens/sandbox/mod.rs) builds its rows from the offline Lab world.
Each row has a control used by pointer, keyboard and pad navigation. `paint.rs` owns drawing and hit
geometry. The app applies the selected actions. The menu's words are in `menu/custom_text/sandbox.rs`.

[Package HUD settings](src/hud/package.rs) bind pictures and meters to a fighter's
ability slots. The selected package's atlas stays with the match through a reload.

## How a menu frame flows
1. At start the app loads `Bundle::load(store, "menu")`, `GameText::load` and `Fonts::new`, makes a `MenuView`,
   gives it its scroll bars and rich text (`MenuView::set_parts`; `mvs-app` `menus.rs` `give_parts`), and wraps it
   in a `MenuScreen`.
2. A screen opens with `MenuView::create(cx, class)`: the class's tree is built, every widget whose class has a
   `registry::make` arm gets its controller, and `on_initialized` runs. `MenuView::add_to_viewport` (or
   `Manager::show_modal`) puts it on screen and runs `pre_construct` / `construct`.
3. Each frame the app calls `MenuScreen::frame(run, input, now, list)`: the input goes to the view and the manager
   (focus, navigation, clicks), then `MenuView::tick` runs the manager, the due delays (`Controller::resume`), the
   timers, the widget animations and each visible controller's `tick`, then `MenuView::paint` fills the list.
4. The app draws the list with `Ui::draw` after the renderer's frame, then reads what the menus asked for:
   `MenuView::take_scene_cmds`, `take_online_cmds` and the `MenuExit` that `frame` returned.

A controller reaches its own widgets with `controls::find(cx, "Name")` and `cx.view.tree_mut()`, another
controller with `cx.visit::<T, _>(w, ..)`, and announces things through an `Event<T>` field others add a `Handler`
to (`cx.emit` fires it). `cx.view.delay(seconds, Handler { owner: cx.w, id })` calls `resume(id)` later.

## How the HUD flows
`Hud::new(bundle, text, world, setup)` builds it from the `hud` bundle for one match. After each sim step the app
calls `Hud::observe(world, events, hud_time, real)`; each frame it calls `Hud::draw(&HudFrame, fonts, list)`, then
`Ui::draw`. The port's own parts (the Chaos Wheel card, the replay bar, the Gauntlet HUD) get their state through a
setter the app calls each step (`set_wheel`, `set_gauntlet`) and draw in their place inside `Hud::draw`.

## The launcher
The launcher is immediate mode and does not use the widget trees: each frame the app hands `LauncherUi::frame` a
`Model`, the screens (`launcher/screens.rs` `page`, and `launcher/screens/`) draw it on a `Canvas`
(`launcher/draw.rs`) and return the player's choices as `Action`s. `mvs-app` `launcher.rs` handles each `Action`.
Its own fonts are in `launcher/fonts/` (open licences, `OFL.txt`).

## How to ...

### Add a menu screen or modal
1. Write the controller: a struct with `impl Controller` and a `make(cx) -> Box<dyn Controller>`, in
   `menu/widgets/<name>.rs` or `menu/screens/<name>/`, plus its line in that folder's `mod.rs`. For a modal, hold a
   `widgets::common::ModalBase` and return yourself from `Controller::as_modal` (`impl Modal`).
2. Add an arm for the class name in `menu/registry.rs` `make`.
3. Pick where its widgets come from:
   - a beta class: nothing more to do;
   - the port's own screen drawn on a beta class's tree: add `(name, beta class)` to `TREE_OF` in `menu/view.rs`
     (template: `widgets/custom_settings.rs`);
   - widgets built in code on an empty canvas: add the name to `OWN_TREES` (template: `screens/stage_select/`);
   - a page cloned from another page's nodes: `Tree::create_node` (template: `widgets/preferences_classic.rs`).
4. Open it: `Manager::show_modal(cx, CLASS, MODAL_ID, "", "")`, as `screens/stage_select/mod.rs` `open` does.
5. Put every word the player reads in `menu/custom_text.rs` (below).
6. Test it like `tests/stage_select.rs`: a `MenuScreen` on the dev store's menu bundle, frames stepped with input.

### Add a setting
1. Add the field to `mvs-settings` (`Settings` and its groups); a change the program has to act on is applied in
   `mvs-app` `apply.rs`.
2. An on/off setting of the port's own goes on the Classic page, `menu/widgets/preferences_classic.rs`: a variant
   of `OwnRow`, its line in `OWN_ROWS` (widget name, label, tip) and its arm in `own_field`.
3. The label and tip go in `menu/custom_text.rs`.
4. A row of the beta's own pages follows the rules in `menu/prefs.rs`.

### Add a lobby option's row
A lobby option is shared state, so most of it lives outside this crate:
1. `mvs-protocol` `lobby_rules.rs`: an `OptionKey` variant and its place in `OptionKey::ALL`, the `LobbyOptions`
   field with its `get` / `set` arms, and the `LobbySetup` field `match_setup` fills. Raise `PROTOCOL` in
   `mvs-protocol` `version.rs`.
2. Its wire name, in `mvs-protocol` `OptionKey::wire_name` (the game and the host both read it there), and the key
   in `OptionKey::ALL`.
3. `menu/lobby/mod.rs` `LocalLobby::match_setup`: copy the new `LobbySetup` field into the `MatchSetup`.
4. Add the row to `experimental_page` in `menu/widgets/custom_settings.rs`. For an on/off rule use
   `on_off_row(OptionKey::X, text::X)` with a section header if it starts a group. For rules available
   in Lab Tools, add the live control in `menu/screens/sandbox/match_rules.rs` as well.
5. The label in `menu/custom_text.rs`; the rule itself is described in `docs/experimental.md`.

### Add a HUD element
1. A file `hud/<part>.rs` and its `mod` line in `hud.rs` (templates: `hud/wheel.rs` for a small tree built in
   code, `hud/replay_bar.rs` for elements drawn directly, `hud/gauntlet.rs` for a mode's HUD).
2. Its state in `struct Hud`: made in `Hud::new` from `HudSetup`, or given each step by a setter like
   `Hud::set_wheel` that the app calls (in `mvs-app` `run.rs`, next to `set_wheel`).
3. A part that reacts to the sim's events reads them in `Hud::observe`.
4. Draw it in `Hud::draw`, at its place in the paint order (later is on top).
5. Its words in `hud/custom_text.rs`.
6. `Hud::painted` and the `Part` enum list the trees the HUD tape records; add yours only if it is a `Tree`.

### Add a word a player reads
- The beta's own text is never typed into the code: it comes from the player's `Game.locres`, through
  `GameText::get(namespace, key)` or `MenuView::game_text(key)`.
- Words of the port's own features go in one of three modules: `menu/custom_text.rs` (menus),
  `hud/custom_text.rs` (HUD), `launcher/words.rs` (launcher). A `const` for fixed words, a `fn` for words with a
  value in them. `menu/online_text.rs` maps the online codes to `custom_text` constants.
- Keep them short and plain: `docs/code-style.md` "Words a player reads".

### See a screen without playing
All of these need the dev store (`cargo dev import`) and, except `--tree`, Direct3D 11.
- One widget class as the beta authored it (no controller runs):
  `cargo dev tool ui-frame --class <class> --bundle menu --out <file.png>`. `--anim <name>@<seconds>` applies an
  animation; `--tree` prints the class's widgets and their names, which is how you find a name for `find`.
- The launcher's screens: `cargo dev tool launcher-shots --out <dir>`, `--only <prefix>` for some of them. Add a
  case to the `shots` list in `src/bin/launcher-shots.rs` for a new screen or state.
- A menu, driven by an input script (the format is at the top of `mvs-app` `src/script.rs`):
  `cargo dev run --input-script <s.jsonl> --shot-frames <f>,.. --out <dir>` writes those frames as PNGs.
- A before / after check of a menu change: run the same script with `--menu-tape before.menutape.zst` on the old
  code and `--menu-tape after.menutape.zst` on the new, then `cargo dev tool menu-tape-diff before.menutape.zst
  after.menutape.zst`. It prints the frames and widgets that differ and exits 1 when anything does.
- The HUD in a match: `cargo dev run --bots 1 --shot <tick> --out <dir>` (with `--wheel` for the Chaos Wheel card).
- `examples/hud-check.rs` compares the HUD with a HUD tape the oracle recorded; it needs such a tape.

## Traps
- `MenuView::new` makes a view without scroll bars or rich text; scroll boxes and rich text then do nothing until
  `set_parts` installs them. The app always does (`give_parts`); most tests do not.
- A class name with no arm in `registry::make` gives a plain tree and no error: a typo shows as a screen that does
  nothing. `MenuView::create` panics on a class the bundle does not have.
- A controller is taken out of the view while its own method runs. A call that comes back to it in that time
  (through another controller) is deferred until the method returns, so it reads the state from before
  (`controller.rs` header).
- `Manager::show_modal` returns `None` when a modal with that id is already up.
- `TREE_OF` and `OWN_TREES` are fixed-length arrays: change the length in the type when you add a line.
- The host's side drops an option name it does not know without an error. `LocalLobby::match_setup` names every
  field of `LobbySetup`, so a rule added there does not build until the offline match takes it.
- Custom fighters use the same stage pass as the built-in roster. The UI draws their cues and pictures.
- The menu blur and launcher painter shaders compile to DXBC blobs committed in `shaders/` with
  their keys in `shaders/keys.txt` (`src/shaders.rs`). After editing any of these shaders,
  run the crate's tests with `MVS_WRITE_DXBC=<dir>`, copy the written blobs and `keys.txt` into `shaders/`, and run
  the tests again.
- Tests that need the dev store print that they skipped and pass without one.

## Check your change
`cargo dev check -p mvs-ui --tests` (without `--tests`: format and Clippy only). The UI only reads the sim, so no
trace run is needed unless you changed `mvs-sim` too. A change you judge by eye: a picture before and after.
