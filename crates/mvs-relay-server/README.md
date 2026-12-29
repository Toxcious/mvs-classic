# mvs-relay-server

The `mvs-relay` program: `src/main.rs` and nothing else. It reads a config file, loads or makes the relay's key,
starts the relay from `mvs-relay` (`start_relay`), prints a log line per player, and stops on Ctrl+C or SIGTERM. It is
a package of its own so the game's build compiles none of it. To run a public relay (the release's zip, the Linux
build, a service, backing up the key, the config's limits) read `docs/relay.md`; this page is for the developer who
needs a relay on their own PC.

`mvs-relay --help` lists the options:

```
mvs-relay [--port <n>] [--host <ip>] [--config <file>] [--version]
```

- `--port <n>`: the port, TCP and UDP (default 7777, or the config's).
- `--host <ip>`: listen on that address alone. `127.0.0.1` makes a local test relay that no other PC can reach, and
  Windows asks for no firewall rule.
- `--config <file>`: another config file. The key (`mvs-relay.key`) goes beside it.
- `--version`: prints the version, the relay's wire version and the game protocol it serves.

With no `--config` the config and the key are beside the program, which for `cargo run --release` is `target/release/`.
They are made on the first run. A config without its key beside it stops the relay: the key is the relay's id.

## Where to start reading
1. `main.rs` `main`: arguments, key, config, `start_relay`, the start line, the stop signal.
2. `read_config` and `defaults_text`: the config's shape (`port`, `host`, `limits`). The limits are named by
   `RelayLimits::fields_mut` in `mvs-relay`; an unknown or non-positive one stops the start with a message.

## Run online play on one PC
Two games, one relay, all on `127.0.0.1`. Make the scratch folders first (`.scratch/` is ignored by git).

1. Start the relay in its own terminal:
   ```
   cargo run --release -p mvs-relay-server -- --host 127.0.0.1 --port 7790 --config .scratch/relay/mvs-relay.json
   ```
   Its start line gives the version, the wire and protocol numbers and the relay id:
   `mvs-relay <version> (wire 7, game protocol 47), relay id r<32 hex>, port 7790 (TCP and UDP)`.
   Rebuild and restart the relay after changing the game protocol or relay wire. The game skips queues and
   custom lobbies hosted by a relay running an older game protocol. A server used solely to
   referee matches for another host may keep running 0.5.0 while match format 2 is unchanged.
2. Write an online config, say `.scratch/relay/online.json`, with the id the relay printed:
   ```
   { "relay": "127.0.0.1:7790", "relayId": "r<the id>", "eos": false, "lan": null, "direct": false }
   ```
   A game started with `--online-config` takes the relay from this file alone, whatever its player saved.
3. Make two data folders, `.scratch/p1` and `.scratch/p2`, each holding a `settings.json` with a player's name:
   `{ "profile": { "name": "Host" } }` (and `"Guest"` in the other).
4. Start the host. `--online-config` is a test flag: it mutes the game and hides its window, so add `--foreground`
   (and `--sound` if you want audio). `--play` opens the menus, and needs the store `cargo dev import` makes:
   ```
   cargo dev run --play --store content/.store --data .scratch/p1 --foreground \
     --online-config .scratch/relay/online.json --direct-loopback --online-open host
   ```
5. The host's terminal prints a line `mvs: online connected=true session=... code=<code> ...` once its lobby is open.
   Take the last `code=` and start the guest in a second terminal with the other data folder:
   ```
   cargo dev run --play --store content/.store --data .scratch/p2 --foreground \
     --online-config .scratch/relay/online.json --direct-loopback --online-open join:<code>
   ```
6. Play from the two windows. Stop the relay with Ctrl+C.

To test matchmaking, use `--online-open queue:1v1` for both games. The relay's default limit of four
connections per address is enough for two games.

Protocol 45 matches players with the same base game even if their enabled mods differ. Each player sends
fighter and stage IDs and revisions. The relay keeps only fighters with matching gameplay and stages with
matching revisions that every player can use in that mode. A player missing their chosen fighter uses
their original backup. Only a missing choice without a backup requires new picks. The shared selection
lasts through rematches. The next search takes a fresh list. The relay
never needs the mod files. Protocol 46 extends sharing to custom lobbies. Seated humans determine
the fighter roster, eligible stages and which of the leader's rules apply. Spectators need just
the fighters, stage and rules actually used. The referee still uses match format 2.

Flags that make the link bad, for testing rollback and recovery (all on `mvs`, see its header in
`crates/mvs-app/src/bin/mvs.rs`): `--online-lag <ms>` delays this side's match packets; `--net-delay <ms>`,
`--net-jitter <ms>`, `--net-loss <share>` and `--net-cut <s> [--net-cut-at <s>]` act on this side's relay link;
`--online-desync-at <tick>` makes this side's state hash wrong, to see a desync report (`crates/mvs-net/README.md`).

A quicker pair of games with no menus: `mvs --relay 127.0.0.1:7790 --host` and `mvs --relay 127.0.0.1:7790 --join
<lobby>` start a default 1v1 on the relay (`mvs-app` `online/dev.rs`); the host prints the lobby id.

## Traps
- The relay must be the build you are testing. The start line shows the numbers; check them against
  `mvs-protocol`'s `version.rs` and `relay_wire.rs`.
- Without `--config`, the relay writes `mvs-relay.json` and `mvs-relay.key` into `target/release/`. Delete them when
  you are done, or a later run starts as the same relay.
- A relay's id is its key. A game pinned to an id refuses any other relay at that address.

## Check your change
- `cargo dev check -p mvs-relay-server`
- `cargo run --release -p mvs-relay-server -- --version` and `--help` print without starting a relay.
- The server's behaviour is tested in `mvs-relay` (`crates/mvs-relay/README.md`).
