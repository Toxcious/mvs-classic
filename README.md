# MVS Classic

A fan-made port of the 2023 MultiVersus open beta, rewritten from scratch as one native Windows program in Rust.
It plays like the beta did: the same characters, moves, stages and menus, read from your own copy of the beta.
It doesn't include any of the game's files.

<p>
  <a href="https://github.com/Toxcious/mvs-classic/releases/latest"><img src="https://img.shields.io/github/v/release/Toxcious/mvs-classic?label=Download&style=for-the-badge" alt="Download the latest release"></a>
  <a href="https://discord.gg/gb7eUUNyS"><img src="https://img.shields.io/badge/Discord-Join-5865F2?logo=discord&logoColor=white&style=for-the-badge" alt="Join the Discord server"></a>
</p>

> [!IMPORTANT]
> MVS Classic contains nothing from the original game. To play, you need your own copy of the 2023 MultiVersus
> open beta, which the launcher builds the game from. The [install guide](#install) shows how to download it.

## Contents

- [What's in it](#whats-in-it)
- [Screenshots](#screenshots)
- [What you need](#what-you-need)
- [Install](#install)
- [Online](#online)
  - [How it works](#how-it-works)
  - [Host your own relay](#host-your-own-relay)
- [Notes](#notes)
- [For developers](#for-developers)
  - [Build from source](#build-from-source)
  - [Check a release's programs](#check-a-releases-programs)
  - [Check a change](#check-a-change)
  - [Release your own version](#release-your-own-version)
- [Disclaimer](#disclaimer)
- [Licence](#licence)

## What's in it

- The open beta's roster, stages and match rules, with the beta's numbers and timings
- Local matches against friends or bots, the Lab, and the tutorials
- Online play with rollback netcode: quick play, custom lobbies and parties
- The beta's menus, HUD, effects and sound, drawn with Direct3D 11
- Built to run well on a wide range of PCs. The game keeps the beta's fixed 60 Hz tick rate, while the frame rate is
  uncapped and frames between ticks are interpolated, so high refresh rate displays get smooth motion

### Added by the port

The port also has a few features of its own. None of them change the characters or how a standard match plays.

- **[Mods](docs/mods.md).** Drop fighters, cosmetics, stages and custom rules into `data/mods/` or
  drag a ZIP onto the launcher. Each mod has its own switch. Open **Modding guide** at the bottom
  of any Mods tab for [examples, format references and testing tools](docs/mods.md#creator-resources).
- **[Lab Tools](docs/lab-sandbox.md).** Turn it on in the offline 2D Lab, resume, and tap F1 or press the
  right stick to open the editor. Place bots and items, change attacks, inspect hitboxes, record inputs,
  load checkpoints, and save setups. Turn Lab Tools off and resume to return to the original fight.
- **Experimental settings.** Optional rules for custom lobbies, off by default and set by the lobby leader for
  everyone in it. Stock Mode gives each player a number of lives, and the last player or team with lives left wins.
  Mutators apply one of the beta's own mutators, such as Big Head or Low Gravity, to the whole match.
- **Text chat.** Messages in custom lobbies and online matches, sent to your team or to everyone.
- **Social.** A list of players who are online, invites, parties, and join links and short codes for
  custom lobbies.

## Screenshots

<p>
  <a href="docs/images/main-menu.jpg"><img src="docs/images/main-menu.jpg" alt="The main menu" width="49%"></a>
  <a href="docs/images/custom-games.jpg"><img src="docs/images/custom-games.jpg" alt="The custom games list" width="49%"></a>
</p>

<p>
  <a href="docs/images/pre-match.jpg"><img src="docs/images/pre-match.jpg" alt="The pre-match screen" width="24%"></a>
  <a href="docs/images/arcade.jpg"><img src="docs/images/arcade.jpg" alt="An Arcade match on Sky Arena" width="24%"></a>
  <a href="docs/images/character-select.jpg"><img src="docs/images/character-select.jpg" alt="The character select" width="24%"></a>
  <a href="docs/images/podium.jpg"><img src="docs/images/podium.jpg" alt="The podium after a match" width="24%"></a>
</p>
<p>
  <a href="docs/images/lab.jpg"><img src="docs/images/lab.jpg" alt="The Lab" width="24%"></a>
  <a href="docs/images/custom-lobby.jpg"><img src="docs/images/custom-lobby.jpg" alt="A custom game lobby" width="24%"></a>
  <a href="docs/images/launcher.jpg"><img src="docs/images/launcher.jpg" alt="The launcher" width="24%"></a>
  <a href="docs/images/launcher-setup.jpg"><img src="docs/images/launcher-setup.jpg" alt="Locating the open beta" width="24%"></a>
</p>
<p>
  <a href="docs/images/launcher-build.jpg"><img src="docs/images/launcher-build.jpg" alt="Building the game" width="24%"></a>
</p>

## What you need

- **Windows 10 or 11, 64-bit**, with a graphics card that supports Direct3D 11
- **Or Linux, 64-bit** (experimental and community-maintained: a Steam Deck, or a desktop distribution with glibc
  2.31 or newer), with a Vulkan driver for your graphics card
- **MultiVersus in your Steam library.** The open beta is downloaded through Steam, which only works for accounts
  that have MultiVersus.
- **About 16 GB of disk space:** about 8 GB for the open beta and 8 GB for the game the launcher builds from it

## Install

1. **Download MVS Classic.** Download the zip from the
   [latest release](https://github.com/Toxcious/mvs-classic/releases/latest) and unzip it into the folder where you want
   the game. On Linux, download `MVS-Classic-<version>-linux.zip` from the same release instead and unzip it the
   same way. On both, the game keeps its settings and saves in a `data` folder beside the launcher.
2. **Download the open beta.** It's still on Steam and is downloaded through the Steam console, about 8 GB. The
   launcher shows these steps too.
   1. Start Steam and sign in.
   2. Open the Steam console: enter `steam://open/console` in your browser's address bar or in the Windows Run
      dialog.
   3. Paste this into the console and press Enter:

      ```
      download_depot 1818750 1818751 8780239795816477473
      ```

   4. Wait for the message "Depot download complete", which names the folder it was saved to. The console shows no
      progress while it downloads.
3. **Set up the game.** Run `MVSC Launcher.exe` (on Linux, `MVSC Launcher`) and follow its three steps:
   1. Choose where to install the game.
   2. Find your open beta: press **Auto detect**, or **Choose Open Beta folder** and pick the `depot_1818751` folder
      Steam created.
   3. Build the game. The launcher builds it from your copy of the beta. This happens once and needs about 8 GB of
      free space. Your copy of the beta is only read, never changed.
4. **Play.** Press Play in the launcher. Each time it opens, it checks this repository's releases for a newer
   version and offers to update. On Linux, Update opens the new version's download page: close the game and the
   launcher, then unzip the new version over the folder you have. Your `data` folder is kept. The Linux launcher of
   0.1.15 and earlier doesn't check for updates, so download the next version yourself from the
   [latest release](https://github.com/Toxcious/mvs-classic/releases/latest).

## Controllers

Start the game from the launcher. Xbox, PlayStation, Nintendo Switch Pro and other SDL3 gamepads can
connect directly. Pair a Bluetooth controller in your operating system first. Up to four gamepads can
play at once.

Open **Settings > Controller Setup** and use the arrows to pick a device.

- **Test inputs** shows both sticks, triggers and buttons. Press Esc to finish. **Test vibration**
  sends a short pulse on supported controllers.
- **Button icons** changes the prompts without changing your bindings. Use it if an adapter reports
  the wrong controller.
- **Nintendo A, B, X, Y** sets how a Nintendo controller plays, in menus and matches. **Match letters**, the
  default, makes A the game's A wherever it sits. **Match position** makes the bottom button, B, act as
  an Xbox controller's A. A layout you made with **Map buttons** stays as you mapped it. A single left
  Joy-Con has no letters and always goes by position.
- **Controller slot** moves a pad to another slot. If a remapper shows the same controller twice,
  disable the extra device under **Use this controller**. Keep your mouse handy to turn it back on.
- **Map buttons** teaches the game an unfamiliar controller layout. Release the controls first, then
  follow each prompt. Press Space to skip a missing control, Esc to cancel or Enter to save at the end.
  The layout applies to controllers of the same model on this platform. **Reset layout** restores the
  original mapping. Change individual actions separately in **Controls**.

## Offline rematches

After a Local Play or offline Custom Game match, Player 1 can choose **Rematch** on the results screen.
The next round uses the same stage, players, controllers, fighters, perks and rules. Select the red cross
or go back to change the setup. If a controller is missing, reconnect it before choosing Rematch.

## Online

### How it works

Online matches use rollback netcode. Each player's game runs the whole match locally and exchanges inputs
with the other players. When an input arrives late, the game rewinds to that moment and replays the match with it.

Quick play keeps everyone in the same queue. When you pick a custom fighter or variant, choose
a backup from the original roster before each search. If everyone has your pick enabled with
matching gameplay, you play as that fighter. Otherwise you play as your backup. Everyone goes
straight to perks. The stage draw can include downloaded stages the whole group shares.

In custom lobbies you can join friends with different mods. Choose from the fighters everyone
playing shares. The game draws from the host's selected stages that everyone playing can use.
The lobby skips unshared rules automatically. Hosts can turn off individual mods for the
room. Spectators only need the fighters, stage and rules in use.
Cosmetic mods stay local. See [playing online with mods](docs/mods.md#playing-online).

Matches with mods follow the usual rules for career credit, KO Cam, Play of the Match and
[replays](docs/mods.md#career-replays-and-highlights). The game saves the mod versions your
recordings need so you can still watch after an update.

Players find each other through a relay server. It hosts custom lobbies, parties, invites and the quick play queue,
and passes a match's inputs between the players. It runs no game rules and holds no game files, and players never
see each other's IP addresses. Everyone uses the project's own server, in Europe, for this. Each match then runs on
the server with the lowest ping for the players in it.

New online custom games appear in the browser. Choose **Room Settings > Privacy > Private** to hide yours.
Anyone with the code can still join unless you turn on **Invited Players Only**.

The launcher's Settings > Online has the other ways to connect:

- **Match servers:** the servers a match may run on, with your ping to each. Turn off any you do not want to use, or
  add one that a friend or a community runs. A match runs on an added server only when every player in it has added it.
- **Epic Online Services:** one more way to run a match, over Epic's network. It also carries custom games, party
  invites and matchmaking when the project's server is not available.
- **Local network (LAN):** host and join custom games with players on the same network.
- **Direct connections:** connect straight to friends in a custom game when both networks allow it. This can lower
  the lag. It's off by default.

### Host your own relay

Anyone can run a relay, on a PC at home or on a rented server:

1. Download the relay's zip from the same release: `mvs-relay.exe` for Windows and `mvs-relay` for Linux (x64).
2. Put it in a folder of its own and start it. On its first start it writes its config and its own key beside it;
   keep a backup of the key.
3. Open port 7777 for TCP and UDP: forward it on your router for a home PC, or open it in the server's firewall.
4. Give players the address. They add it in the launcher under Settings > Online > Add server, for example
   `relay.example.org` or `203.0.113.5:7777`. Their matches can then run on it; lobbies, matchmaking and the player
   list stay on the project's server.

Whoever runs a relay can read the traffic that passes through it and sees the addresses of the players who connect.
[docs/relay.md](docs/relay.md) has the full guide: running it as a Linux service, the config, backing up the key and
what players' games check.

## Notes

MVS Classic started out as a browser game written in TypeScript with three.js, later wrapped in Electron as a
desktop app. It got the matches playing, but a browser holds a game like this back: it ran heavier than it should,
the beta's own shaders had to be translated for WebGL, and the whole thing sat on a stack of web tools. So it was rewritten
as one native Rust program, piece by piece, with its own Direct3D 11 renderer, to run well across a wide range
of hardware, lower-end PCs included.

The TypeScript version is not published. While porting, it served as the reference: the Rust sim was checked
against its recorded matches tick by tick until they matched exactly. That's what code comments mean when they
mention "the TS" or "the oracle". [crates/README.md](crates/README.md) has more.

## For developers

Everything is one Cargo workspace in [`crates/`](crates/README.md): the game, the launcher and importer, the
renderer, the UI, audio, the online code and the relay. Where to read first:

- [docs/development.md](docs/development.md): building, importing your beta into a dev store, running and checking
  a change, starting with a four-command quick start
- [crates/README.md](crates/README.md): what each crate does and the rules the match code follows
- [AGENTS.md](AGENTS.md): the rules for any change, by hand or with an AI agent
- [docs/code-style.md](docs/code-style.md): how code and comments are written
- [docs/experimental.md](docs/experimental.md): the opt-in custom lobby rules, the place for rules of your own

### Build from source

You need Rust through [rustup](https://rustup.rs) (the repo pins its compiler) and the Visual Studio C++ build
tools. `cargo dev doctor` checks the machine and names the next step.

```
cargo build --release -p mvs-app
```

This builds `target\release\mvs-launcher.exe`, the launcher that builds the game from your copy of the beta, and
`target\release\mvs.exe`, the game. A release names them `MVSC Launcher.exe` and `game\MVS Classic.exe`.
For day-to-day work, `cargo dev play` (or `play.bat`) builds both and opens the launcher on your dev store.

### Check a release's programs

A release's zips are packed on GitHub's own machines ([release.yml](.github/workflows/release.yml)), which attests
each one: where it was made and from which commit. With the [GitHub CLI](https://cli.github.com/), check a zip you
downloaded. The two options name the workflow that signed it and the tag it ran for, so a file made by another
workflow of the repo, or for another ref, is refused:

```
gh attestation verify MVS-Classic-<version>.zip --repo Toxcious/mvs-classic \
  --signer-workflow Toxcious/mvs-classic/.github/workflows/release.yml --source-ref refs/tags/v<version>
```

The programs inside were built on GitHub too, by [build.yml](.github/workflows/build.yml), which attests them when it
built them for a push to the default branch ([test.yml](.github/workflows/test.yml) runs the tests). The release's
notes say whether they were attested. If they were, check a program from the zip the same way, with build.yml as the
signer and the default branch (`main`) as the ref:

```
gh attestation verify "game\MVS Classic.exe" --repo Toxcious/mvs-classic \
  --signer-workflow Toxcious/mvs-classic/.github/workflows/build.yml --source-ref refs/heads/main
```

The same works for `MVSC Launcher.exe`, the Linux game's `MVSC Launcher` and `game/MVS Classic`, and both relays.
Each zip has its SHA-256 beside it, in the release: check a download with `sha256sum -c <file>.sha256`. The rest of
the zip is text you can read (licences, small JSON files) and Epic's SDK, which Epic signs. Releases made before the
release workflow was added have no attestations.

### Check a change

- **Never commit the game's files.** Assets, data tables, decoded dumps, text and keys from the beta stay out of the
  repo; players bring their own copy and the importer reads it. `content/` is ignored by git for this reason.
- `cargo dev check` runs the format check and Clippy as the checks on GitHub do; add the tests of the crates you
  touched.
- The match is deterministic: the same inputs give the same match on every machine, which rollback relies on. Match
  code does its math through `mvs-math`, with no platform float routines, no std `HashMap` and no `unsafe`.
- A change to the match code is checked with `cargo dev baseline` before it and `cargo dev trace` after it: matches
  recorded from your own store are replayed tick by tick. A change not meant to change how a match plays leaves every match `same`.

### Release your own version

A fork that hands out builds of its own to players changes two things:

- **Updates.** A build checks for updates only when `MVS_UPDATE_FEED` is set at build time, to the GitHub API
  address of a repository's latest release (`https://api.github.com/repos/<owner>/<repo>/releases/latest`). Point
  it at your fork's releases, or leave it unset and the build never checks. The launcher's patch notes are the
  text of the same repository's releases.
- **Online.** [`online.json`](online.json) holds the server that runs lobbies, matchmaking and the player list
  (`relay`), the id of its key (`relayId`) and the servers a match may run on (`matchServers`). If your fork plays
  differently online, change all three to servers of your own ([docs/relay.md](docs/relay.md)), so its players
  don't meet players of this one. One server can do both jobs. Epic Online Services needs
  credentials of your own; without them it stays off and the relay and LAN still work.

## Disclaimer

MVS Classic is not affiliated with or endorsed by Warner Bros. Games or Player First Games. MultiVersus and its
characters are trademarks of their owners.

## Licence

The code is under the [MIT licence](LICENSE). Third-party code keeps its own licence: see the `NOTICE` and `LICENSE`
files in the crates that hold it.
