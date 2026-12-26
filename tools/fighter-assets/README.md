# Make a GLB fighter

This guide covers the [short form](../../docs/making-fighters.md#a-model-with-animations).
For separate meshes and animation files used with `simulation = 1`, see [Fighter presentation](../../docs/fighter-presentation.md).

Add `rig = true` to the top of `fighter.toml`. Put
`fighter.glb` in the same folder. The launcher converts it to the same mesh,
animation and texture files the renderer uses for the regular roster. The
game can rebuild the `fighter-cache` folder in its data directory.
To reload after changing a GLB, PNG or WAV file, press F9 with the Lab menus closed.
Edit the [copy the game loads](../../docs/making-fighters.md#testing).

## Rebuild the examples

[Rivet](../../examples/lab-fighters/rivet/fighter.glb) and
[Squall](../../examples/lab-fighters/squall/fighter.glb) are editable models.
They carry the skin, clips and materials. Squall also has embedded texture
pixels and form changes. To make a variant, copy the example folder to
a working directory. Change the fighter ID and name in the manifest.

1. Open the copy in a glTF editor. Keep the node and clip names. Inspect
   `extras` on the document, animations and mesh primitives before editing.
   Preserve these properties when exporting. Some editors discard them.
2. Bake transforms as TRS, one linear key per tick at 60 Hz. Put the
   origin at the fighter's feet. Export as binary glTF 2.0 with embedded
   textures and save as `fighter.glb`. Keep sounds beside the GLB.
3. Validate the package and read the reported counts. A missing move clip
   means that the move falls back to a locomotion clip. Test the attack
   in the Lab and check the hit shapes against the visible pose.

```powershell
cargo run --release -p mvs-app --bin fighter-check -- examples/lab-fighters/rivet
cargo run --release -p mvs-app --bin fighter-check -- examples/lab-fighters/squall
```

## Model and animation

- Use one mesh node with identity transform, one skin and one embedded
  buffer. Give every joint a unique name. Order the skin from a single
  root to its children. The rest TRS hierarchy defines the bind pose.
  Bake constraints and facial movement into joint channels.
- The model uses metres and Y up. The examples face +X with
  `extras.yaw_deg` set to 90. At zero yaw, forward is -Z.
- Each triangle primitive needs indices, `POSITION`, `NORMAL`,
  `JOINTS_0` and `WEIGHTS_0`. Use `TEXCOORD_0` for a textured material.
  Tangents and a second group of four joint influences are optional.
  Use a glTF base colour texture (embedded 8-bit PNG) or solid colour.
- Add an `idle` clip. Give moves clips matching their names. Other keys
  are `run`, `air`, `hurt`, `intro`, `victory`, `defeat`, `taunt`, `taunt2` to
  `taunt4`, `dodge.spot`, `dodge.ground` and `dodge.air`, with `.up`, `.down`,
  `.neutral`, `.up_forward` or `.down_forward` after `dodge.air` for one direction, and
  `nav.hit`, `nav.wall`, `nav.fast_fall`, `nav.jump`, `nav.double_jump` and `nav.crouch`. Within
  a clip, channels have a single key or share a uniform time grid starting
  at zero. Each animated channel targets a joint translation, rotation or
  scale. The last sample belongs to the clip.
- A costume with id `red` uses `fighter.red.glb`. A costume with no clips
  shares the default animations. Keep the same joint names, order and
  parent relationships. The match always uses the default model for any
  bone-derived hit positions.
- In a hit or its sweet spot use `track_bone = "Glove"` to sample that
  bone from the move's 60 Hz clip. The samples are rounded to centimetres
  relative to the capsule centre and added to each sphere. Keep manual
  `track` or `sphere_tracks` for independent paths. Only one method can
  supply a region's positions. The resolved points enter the gameplay
  digest before the match starts.
- Limits per model are 128 MiB of GLB including at most 16 MiB of JSON,
  256,000 vertices, 384,000 triangles, 1,024 sections, 1,024 joints,
  512 clips of up to 60 seconds each, 128 MiB of converted animations
  and 192 MiB of decoded textures up to 4096 by 4096.

## Time a mesh or bone change

Name each primitive in its `extras.name`. A primitive can also set `form`
or `clip` to appear only in that form or move. Use animation extras for
finer timing. Windows include the start frame and exclude the end.
Bone offsets are visual changes in forward, up and depth centimetres.

```json
{
  "hide_meshes": ["scabbard"],
  "hide_windows": [{"mesh":"blade","start":0,"end":6}],
  "bone_offsets": [{"bone":"Gem","start":6,"end":12,"offset":[0,4,0]}],
  "sounds": [{"at":6,"sample":"swing","gain_percent":80}]
}
```

In this example the sound is `fighter.swing.wav`. Use 48 kHz mono or
stereo PCM16 files up to five seconds each. Up to 16 cues can fire in
one activation. The mixer can play 32 overlapping package voices.

Set `voice` to true for the dialogue volume slider. A cue with `until`
loops up to that exclusive clip frame or an interruption, then fades out
over 100 ms. For example, `{"at":5,"until":40,"sample":"charge"}` starts
the sample at frame 5 and stops it at 40, even if the recording is longer.

Movement clips start their sound clock on entry. Frame cues repeat each
cycle. Use `"on":"held"` for a cue that fires once after `at` ticks in the
same clip, or `"on":"exit"` with `at` set to 0 for a cue on leaving it.
On `idle`, these additional triggers apply during **any** active animation.

```json
[
  {"on":"jump","at":0,"sample":"effort","voice":true},
  {"on":"land","at":0,"sample":"step"},
  {"on":"object_end","object":"orb","at":0,"sample":"pop"},
  {"on":"object_hit","object":"orb","at":0,"sample":"impact"}
]
```

`jump` includes double jumps. Both object cues use the projectile's model
name and fire when it ends. The impact layer requires a recorded fighter hit.
For scripted checks, `--audio-tape` logs package cues as `sample:<name>.wav`
and records the stop keys of loops.

## Effects

Put sprite cues in the document's `extras.effects` array. The image
`spark` opens `fighter.spark.png`. Use letters, digits, a hyphen or an
underscore in a file key, up to 96 ASCII characters. A horizontal strip
of equal-sized frames can play over a cue's lifetime. Positions, sizes
and velocities are centimetres and centimetres per tick.

```json
[
  {"image":"spark","clip":"Punch","bone":"Glove","at":4,"ticks":8,
   "offset":[4,0],"velocity":[2,1],"size":[48,48],"color":[255,180,60],
   "frames":4,"fade":true},
  {"image":"orb","object":"orb","size":[36,36]},
  {"image":"meter","state":"charge","min":1,"fill":100,
   "offset":[0,210],"size":[84,10],"mirror":false}
]
```

A cue without a clip follows the fighter's clock. Without a bone, it
starts at the feet. `world` fixes a world position. `object` matches a
spawned object's model key. `min` and `max` include their bounds.
`fill` crops a meter horizontally to the selected integer state's fraction.
`mirror = false` keeps text readable. Use at most 1,024 cues and 64 MiB
of decoded sprites up to 2048 by 2048. Each sprite file is at most 8 MiB.

### Fighter HUD and costume pictures

See [menu pictures](../../docs/fighter-format.md#menu-pictures) to set different art
for the roster, costume picker and Local Play.

Set `"hud": true` on a sprite for a fixed-size display that follows the
fighter's feet. Its offset, size and velocity use pixels at 1080p, scaled
with the HUD. Positive Y points down. Its image and position stay the same
when the fighter turns. Leave out `world`, `object` and `bone` for HUD cues.

Naming a state on a HUD cue replaces that state's automatic label, even
while the cue is hidden. Other states keep their labels. For a cooldown,
`"seconds": true` draws its remaining ticks as seconds rounded up.

```json
[
  {"image":"cooldown","hud":true,"state":"jump_timer","min":1,
   "seconds":true,"offset":[0,158],"size":[52,52]},
  {"image":"charge","hud":true,"state":"charge","fill":100,
   "offset":[0,200],"size":[90,14]}
]
```

A costume in `fighter.toml` can set `icon = "winter"` to show
`fighter.winter.png` in the picker. Use a static square RGB or RGBA
8-bit PNG up to 256 by 256 pixels and 512 KiB. Without the icon the
costume uses the fighter's portrait.
