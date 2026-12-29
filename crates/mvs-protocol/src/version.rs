//! The online protocol's version.

/// Bumped by hand by every change to what crosses the wire (a message's name or shape, a packet's layout). The
/// server's first message carries it and the game's hello repeats it; either side closes on another number.
/// The port's own numbers start at 23: the host core's player-facing texts travel as codes
/// (`messages`), an input carries the right stick's Y (`mvs_sim::input`, 22 bytes), a match's slots are told away
/// and back (24), a queue join carries the round trip to the relay (25), and a match's path (26): the hello's Epic
/// id, round trip and Direct setting, the path's reports and choice, the in-app referee's messages and the path pings.
/// 27: a custom lobby's mutators are a set (`lobby_rules::MutatorSet`, the option `mutators`), not one mutator.
/// 28: a custom lobby's Chaos Wheel (the option `wheel`, the set-up's `wheel`).
/// 29: a custom lobby's style is its own (`lobby_rules::LobbyStyle`: 0 Versus, 1 Free For All), no longer the
/// build's ETeamStyle.
/// 30: the Chaos Wheel option is its choices (`lobby_rules::WheelOptions`: window, warning, Chaos rate, two at once,
/// pool), and the set-up's `wheel` carries the rate and two at once.
/// 31: a match of up to eight slots: an input packet's header holds an ack per slot of the match
/// (`match_wire::input_header`), and the referee's ref.go and start carry the match's slot count; a custom lobby takes
/// eight (four a Versus team, `lobby_rules::MAX_LOBBY_PLAYERS`), its start's `lobby.startMatch` names the `maps` that
/// hold a lobby of more than four, and a set-up player's `team` is sent where it is not the slot's own.
/// 32: the Chaos rules Flood and Storm Flood (`Chaos_Flood`, `Chaos_StormFlood`) in a lobby's mutators; a lobby's
/// weather pick per enabled map (`lobby.setMaps`' `weathers`, the lobby's `mapWeathers`) and its match start's
/// `weather`, the pick of the map it starts on.
/// 33: spectators of a custom game: a lobby's `spectators`, a match set-up's `spectators`, the watcher's
/// `MSG_WATCH_ACK` and the referee's streams to its watchers.
/// 34: a weather pick is its time of day and its sky (`weather::Weather`, the object `{"time","sky"}`) in a lobby's
/// `mapWeathers`, `lobby.setMaps`' `weathers` and a match start's `weather`.
/// 35: a lobby's KO cam and play of the match options (`koCam`, `playOfMatch`) and its match start's `highlights`.
/// 36: a weather pick's time of day `rave` (`weather::TimePick::Rave`).
/// 37: a lobby's Parry option (`parry`) and its match set-up's `parry`.
/// 38: a lobby's dodge rules (`dodge`) and its match set-up's `dodge`.
/// 39: a match set-up's `teams` (3 or 4 teams of a custom game) and `friendlyFire`, and the lobby options that set
/// them; the lobby's Winner Stays On rule (`rotation`, a row's `sitsOut`, the lobby's `stop`, `lobby.sitOut`); the
/// wheel's Blackout (`Chaos_Blackout`, a new last bit of a wheel's left-out set).
/// Not bumped by a custom game's name (the lobby's optional `name`, the message `lobby.setName`, a listing's optional
/// `title`): an older core drops the message and an older game ignores the fields, so both still list and read each
/// other's lobbies.
/// 40: the custom lobby and its match set-up carry KO Zoom (koZoom), which changes the match clock.
/// Not bumped by the matches on other servers (`crate::match_server`): the hello's `servers`, the srv.* messages and
/// `pm.path`'s `server` are passed over by a side that does not know them, whose matches stay on its own server.
/// 41: a custom lobby's Custom Fighters option (`customFighters`), `lobby.fighters`, `lobby.fighterList` and the
/// pre-match's `fighters` (`crate::fighters`).
/// 42: lobby.enter, lobby.join and queue.join carry the entire enabled fighter set. Replaces 41's switch and
/// lobby.fighters message. A mismatch fails admission with the fighters code. match.record marks modded games.
/// queue.found names the join it answers (`draw`).
/// 43: the Chaos Wheel pool adds bits 37 to 41 for Revenge, Overload, Combo Breaker, Pickpocket and Seventh Heaven.
/// 44: the Chaos Wheel pool adds bits 42 to 46 for Showoff, Pressure Cooker, High Roller, Buy Now, Pay Later
/// and Trick Shot.
/// 45: custom lobbies agree on rotations and rules. Queue tickets include stages and backup fighters.
/// queue.found identifies the shared mods and resolved picks. match.record drops its redundant modded field.
/// 46: custom lobbies share fighters and selected stages across seated players. lobby.state signals a busy
/// room to waiting spectators. A watcher joining at match start needs only the fighters actually picked.
/// 47: the same 22 input bytes preserve both action directions and paired releases and re-presses.
/// 48: a custom lobby and its match carry the host's custom rules and scoped fighter settings.
/// Ready votes echo the current gameplay revision from lobby.state.
pub const PROTOCOL: u32 = 48;

/// The version of what a server needs to know to referee another server's match (`crate::match_server`): a match's
/// packets, the referee's rules and the match requests. Bumped by hand by a change to any of them, apart from
/// [`PROTOCOL`]: a server that says the game's own number can take its matches whatever protocol its cores speak.
/// 2: ticketed matches credit a spectator's acknowledgements by connection even if the relay seated them in
/// a different order from the lobby. An earlier relay can silently time out those spectators.
pub const MATCH_FORMAT: u32 = 2;

/// The origin of the app's game window (`mvs://game/`): the raw `Origin` header the server lets in by default.
pub const APP_ORIGIN: &str = "mvs://game";
