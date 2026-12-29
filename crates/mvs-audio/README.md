# mvs-audio

The game's sound, as the build's Wwise plays it: an interpreter over the store's soundbanks (events, actions, the
actor-mixer and music hierarchies, game parameters, switches and states, positioning), the mixer (voices, the bus
tree, the build's effects) and the output (WASAPI on Windows, SDL on Linux, or offline into a buffer for the tests).
Media come from the store's `sound` kind as Vorbis packets; the banks from its `soundbank` kind (`mvs_data::sound`).

`mvs-app` decides what to play: its glue (`src/audio.rs` for a match, `src/menu_audio.rs` for the menus) turns the
sim's events and the screens' moments into calls by name, and hands them to an `Audio`. This crate knows nothing of
the sim. Sound is not part of the match: it never changes the World.

Two threads. The game thread holds the `Audio` and sends `Cmd`s, each stamped with the sim tick, over a lock-free
ring. The mixer thread owns the rest and allocates nothing while it plays.

## Where to start reading
1. `src/lib.rs`: `Audio` (`new`, `call`, `post`, `send`, `scope`, `take_notes`), `Cmd`, `Post`, `GameObj`, `Key`.
2. `src/tape/post.rs`: `Line` and `Call`, a call on the sound engine by name, as the game makes it.
3. `src/send.rs`: the game side of the ring; what waits for room, and the bank merge.
4. `src/ctl/mod.rs`: `Ctl`, the interpreter on the mixer thread; `src/ctl/post.rs` posts an event's actions.
5. `src/ctl/voice.rs`: a sound's plan from its node chain (volume, pitch, filters, bus, sends, attenuation), the
   playback limits and virtual voices.
6. `src/spec.rs`: `VoiceSpec` and `ParamChange`, what the interpreter tells the mixer.
7. `src/mix/mod.rs`: `Mixer` and `Dsp`, the quantum loop; `src/mix/voice.rs`, `src/mix/bus.rs`, `src/fx/`.
8. `src/out/`: the device output (`wasapi.rs`; `sdl.rs` on Linux), and the offline output.
9. `src/ctl/scope.rs` and `src/decode/`: which banks and media are loaded, and the Vorbis decode.

[Package events](src/package.rs) select samples from the sender's bank. An ally grant can
put the emitter on a different fighter. [The mixer](src/mix/lab.rs) owns playback,
pause, fades and keyed stops. No package file is opened on the audio thread.
The [presentation guide](../../docs/fighter-presentation.md) describes the
named mix routes and per-recording levels. The game thread resolves the
selected variant's trim before sending it. The mixer applies the listener,
attenuation, filters, sends and per-emitter limits. Effects with a level
envelope contribute to the same combat dynamics window as native voices.

The app enables `package-audio` for stage samples even when custom fighters are
off. [Stage ambience](../mvs-app/src/audio/ambience.rs) attaches its own bank
after the roster. Every looping sample has an independent key in the stage
ambience group. A custom stage track instead uses the music bus and its own
intro and loop range in PCM frames. A replay seek resets the stage's cue clock. A rollback keeps
the clock so a signal already heard cannot trigger a second time.

## How a sound flows
1. The sim raises an event (`Event::Sound`, `Event::SoundStart`, `Event::SoundStop` ...) in `world.events`.
2. In `mvs-app`, `MatchAudio::tick_with` (`src/audio.rs`) places the fighters' game objects, reads the step's
   events and appends `Line`s (`Call::Post` with the event's name, its owner's game object and a stop key;
   `Call::SetRtpc`, `Call::SetSwitch` ...) to the match's list; each drawn frame, `MatchAudio::frame` adds the
   effects' own sounds and the listener at the camera.
3. `play` (`src/audio.rs`) hands each line to `Audio::call`, which hashes the names to Wwise ShortIDs
   (`mvs_data::sound::short_id`) and makes a `Cmd`. A post goes through `Audio::post`: a lazy event whose media are not
   decoded yet waits for them.
4. `send.rs` puts the command on the ring to the mixer thread.
5. On the mixer thread, `Mixer::render` runs quantum by quantum (`QUANTUM` samples): it takes the commands due,
   `Ctl::apply` runs them (`ctl::post::post` for a post: the event's actions in order, a Play choosing its sound
   through the hierarchy), and `Ctl::quantum` moves the voices' parameters. The interpreter's output is a list of
   `Control`s: voices to start (`VoiceSpec`) and parameters to move (`ParamChange`).
6. `Dsp` applies them to its voice pool, renders each voice (source, resampler, filters, gain, pan) into its bus, runs
   the bus tree bottom-up with its effects (`fx/`) and writes the top buses to the output.
7. What the mixer says back (a voice ended, a meter's value, a warning) comes to the game thread as a `Note`;
   `mvs-app` `drain_notes` prints the warnings.

## How to ...

### Play a sound of the port's own in a match
The port's own rules post the beta's events by name; `mvs-app` `src/audio/wind.rs` is a short example.
1. A module in `mvs-app` `src/audio/` with the event names it posts (`SOUNDS`) and a `scope(world)` that gives them
   for a match that can use them.
2. Its scope added in `MatchAudio::begin_match_calls` (`src/audio.rs`), and its names left out of the base scope in
   `scopes::base_events` (`src/audio/scopes.rs`) when the base would take them.
3. Its posts made through `Calls` (`post`, `post_on`, `rtpc`) from `MatchAudio::tick_with` or `frame`.
4. Check by ear, and with `--audio-tape` (below) that the lines are posted.

### Find why a sound is silent
- The game prints `mvs: audio: event not loaded: post dropped (<id>)` when an event is posted that no loaded scope
  holds. The id is the event name's ShortID: `mvs_data::sound::short_id(name)`. The fix is to add the event to the
  scope of the match or screen that posts it (`src/audio/scopes.rs` in `mvs-app`).
- `cargo dev store ls soundbank [prefix]` lists the events the store has, by name.
- `tape-wav <tape> <from tick>-<to tick>=<out.wav>` (`src/bin/tape-wav.rs`, `--help`) mixes a tape offline into WAV
  files: the sound of a filmed clip (`mvs --film`), whole or as stems (`--only vo_`: the voices; `--drop <event>`).
- `cargo dev run --audio-tape <file>` writes every call the game hands the sound engine, one JSON line each, with its
  tick: what was posted, on which game object, with which key.
- The game's lines go to the terminal it was started from (`cargo dev run`); started another way, they go nowhere.

## Traps
- Every event a match can post must be in a scope loaded before the post (`Audio::scope`, `Call::Scope`). A sound
  an effect module of `mvs-render` posts by a name the character's data does not hold is listed in
  `mvs_render::fx::chars::render_sounds`.
- Nothing on the mixer thread may allocate or block: what a command carried goes back to the game thread as a
  `Note::Free` to be dropped there, and long media decode on the streamer thread (`mix/stream.rs`).
- The port mixes 256-sample quanta where the build mixes 1024-sample frames; the rules tied to the build's frame count
  `QUANTA_PER_FRAME` quanta.
- Game objects are numbered by kind (`GameObj`: fighters by id, the global object -1, pooled components from 1000,
  ships from 2000, the scenery's from 3000); `mvs-app` adds its own ranges (`src/audio.rs` header).

## Check your change
- `cargo dev check -p mvs-audio --tests`. The mixer's and interpreter's unit tests run on their own;
  `tests/lazy_media.rs` needs the dev store and skips without it.
- `tests/fx_tape.rs` and the voice tapes (`src/ctl/tape_tests.rs`) replay recordings the oracle made (an earlier
  TypeScript version of the game, not published); without them they pass with a note.
- `Backend::Offline` with `Audio::pump` and `Audio::take_output` renders without a device, for a test of your own.
- A change to `mvs-app`'s glue: `cargo dev check -p mvs-app --tests`, and listen in a match (`cargo dev run`).
