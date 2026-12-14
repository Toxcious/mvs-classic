# Filming the game

The game can film itself: a match is played back along a camera path and written a picture a frame, with its sound
beside it. The tools are for making videos of the game (a trailer, a clip of a move) and are developer tools: none
of them is reachable from the menus and none changes a match.

A clip is made in three steps: get a match (a replay), write a film file for it, shoot it.

```
film-match script.json clip.mvsreplay            # 1. the match, played with no window
mvs --play-replay clip.mvsreplay --film-preview film.json --foreground --sound    # 2. look while editing film.json
mvs --play-replay clip.mvsreplay --film film.json --out frames --size 3840x2160   # 3. shoot
```

The pictures are `frames/film-<n>.png`, 60 a second. `ffmpeg -framerate 60 -i frames/film-%05d.png clip.mp4` makes a
video of them.

## The match

Any replay films: one saved from the Replays screen, or one made for the shot.

`film-match <script.json> <out.mvsreplay>` plays a match with no window and writes it as a replay. Each fighter is a
bot or holds the keys the script lists by tick, so a clip shows the move it was planned for:

```json
{
  "stage": "trophyroom_largeplatform",
  "ticks": 600,
  "players": [
    { "character": "shaggy", "keys": [[60, "right"], [90, ""], [120, "right attack"], [126, ""]] },
    { "character": "batman", "bot": 4 }
  ]
}
```

The ticks of `keys` count from the countdown's end; the program prints the match tick that falls on, which a film's
`start` counts from. Beside the replay it writes `<out>.moments.txt`: the tick of every ring-out and of every hit
that is not a light one, the places a clip is cut to. `film-match --help` has every field. It and the other
programs here run through `cargo dev tool <program>`.

A match of bots is the same script with a `bot` level for every player and no `ticks`: it runs to its end, and a
different `seed` gives a different match.

## The film file

A film file is JSON. The full list of its fields, with their units, is the header of `crates/mvs-app/src/film.rs`;
this is what each is for.

```json
{
  "start": 1030, "frames": 240,
  "rate": [[0, 1], [100, 1], [110, 0.2], [150, 0.2], [165, 1]],
  "blur": 12,
  "cam": [
    { "at": 0, "hud": false, "follow": 0, "up": 110, "dist": 1500, "yaw": -20, "lens": 1.3, "smooth": 0.2 },
    { "at": 120, "yaw": 15, "roll": 4, "ease": "smooth" },
    { "at": 239, "yaw": 30, "roll": 0, "aperture": 0.2, "ease": "smooth" }
  ]
}
```

- **Time.** `start` is the match tick of the first picture, `frames` how many are written. `rate` is the match's
  speed by frame: under 1 is slow motion, drawn between ticks, and 0 holds the match still while the camera moves.
- **Camera.** `cam` is a list of keys; a value a key leaves out stays what it was. The camera orbits a pivot: `yaw`
  and `pitch` turn it, `dist` (or `zoom`, a factor of the game's own distance) sets how far it stands, `lens` is the
  lens's length (over 1 a long lens, under 1 a wide one) and `roll` tilts the picture. The pivot is the game's own
  (the middle of the fight), a place that stays put (`hold`), or a fighter (`follow`: a player's number, or `"all"`),
  moved by `right` and `up`; `smooth` lets it trail a fast fighter. `shake` adds a hand's wander or, keyed up and
  down over a few frames, a hit's jolt. `ease` is how a move reaches its key; `"smooth"` passes the key without a
  stop.
- **Picture.** `vignette`, `bloom`, `exposure` and `fade` are keyed with the camera: no vignette for a backdrop that
  must be flat, a flash on a hit, a fade from black. `hud` shows or hides the HUD.
- **Motion blur and depth of field.** `blur` draws that many pictures for each frame and writes their average, over
  the `shutter`'s share of the frame: fast moves and pans streak as on film. A key's `aperture` then softens what is
  nearer or farther than the pivot. Both cost time only: a film with `blur` 12 takes twelve times as long to shoot.
- **Titles.** `cards` are pictures (PNG, with their own transparency) standing in the stage or fixed to the
  picture, drawn under the same bloom, grade and blur as the match. `show` fades one, `wipe` uncovers it from its
  left, and `scale`, `slide`, `turn` and `tilt` move it. A card in the stage stands behind the fighters when its
  place is behind theirs (x under 0).
- **Studio.** `studio` is a colour: the stage, its fog, weather and own effects are left out and the colour stands
  in their place. The match is the same, with its floor and its lights, so the fighters are lit as on the stage and
  can be filmed from any side, where a stage would show its edges. `hide` leaves players out of the picture: one
  fighter alone, its move still landing on someone.
  A card laid flat (`tilt` 90) is the studio's floor, and a small dark one that follows a fighter (`follow`, held at
  the floor's height by `level`) is its shadow; `film-match` prints where each fighter stands at the start.
- **A title the stage crosses.** A card is hidden by what stands in front of it. Two things cross it whatever their
  distance: the stage's own effects (mist, leaves), which `"stage_fx": false` leaves out, and its translucent
  scenery (a sky's painted clouds), which `"cards_over": true` draws the cards over.
- **Lights.** `lights` relights a clip: `stage` and `sky` dim the stage's own lights and its sky light (0 is off),
  and `add` lists lamps of the film's own, each placed from the camera (`yaw` to its right, `pitch` up, 180 behind
  the subject) with a `color` and a `power`. A stage's light is often flat on a fighter shot close: a soft sky, one
  lamp from high in front and a blue one from below is `{"stage": 0, "sky": 0.8, "add": [{"yaw": -20, "pitch": 55,
  "power": 5}, {"yaw": 100, "pitch": -20, "color": [0.3, 0.55, 1], "power": 5}]}`. A lamp casts no shadow.

## Looking before shooting

`--film-preview <file>` in place of `--film` plays the film in the window at 60 frames a second and starts it again
at its end, reading the file anew each time: save a change and it shows on the next pass. A preview draws one
picture a frame, so it has no blur and no depth of field; shoot a few frames to judge those.

A shoot is a test run: its window is hidden and silent unless `--foreground` and `--sound` are given, so `--size` may
be larger than the screen.

## Cutting a fighter out

A green `studio` colour keys in any editor, but a key is rough where the picture glows or an edge is soft. For a
clean cut, shoot the film twice, on black and on a light backdrop, both with `vignette` 0:

```
"studio": [0, 0, 0]        ->  frames-dark
"studio": [0.5, 0.5, 0.5]  ->  frames-light
film-matte frames-dark frames-light frames-cut
```

A replay plays the same every time, so the two differ only by the backdrop. `film-matte` writes the dark pictures
with an alpha channel made from that difference: solid fighters, soft edges, see-through smoke and glows.

## Sound

`--audio-tape <file>` beside `--film` records every call the game makes to its sound engine, by tick. `tape-wav`
(mvs-audio) mixes the tape into WAV files for the ticks asked for, after the shoot, as often as needed:

```
tape-wav tape.jsonl --no-music 1030-1270=fight.wav
tape-wav tape.jsonl --no-music --only vo_ 1030-1270=voices.wav
```

Stems (the voices alone, everything but a sound that grates) are mixed in the editor, each at its own level. A
tape's sound is at the match's speed: under a `rate` other than 1 the editor stretches it or lays other sound over.
`tape-wav --help` has the options.

## What it costs

A 1080p frame takes about a quarter of a second to shoot, most of it writing the PNG; `blur` adds a drawn picture
for each of its count. 4K is four times the pixels. A film file is small and a replay is deterministic, so a shot is
kept as its two files and shot again at any size.
