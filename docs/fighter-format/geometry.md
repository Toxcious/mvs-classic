# Shape and bone samples

Put [geometry](../../crates/mvs-sim/src/package/full/geometry.rs) in the
[full simulation package](../fighter-format.md#full-simulation-packages).
Always supply the shape frames. Add `geometry.skel` when a pose needs to
move shapes by blending local bone transforms. The drawing rig lives in
[presentation.json](../fighter-presentation.md).

## One clip and two bones

This is the value of `geometry` in `simulation.json`. The wrist carries
both the hit box and the socket. Only the wrist moves.

```json
{
  "mesh_scale":1, "mesh_z":0,
  "shapes":[
    {"name":"Body","kind":"hurt","bone":"Root","radius":12},
    {"name":"Blade","kind":"hit","bone":"Wrist","extent":[1,2,3],"tags":["Swing"]},
    {"name":"socket:Grip","kind":"socket","bone":"Wrist","track_axes":true}
  ],
  "clips":[{"name":"Swing","frames":2,"length":0.2,"rate":1,"root_motion":false}],
  "skel":{
    "bones":[
      {"name":"Root","rest":[0,0,0, 0,0,0,1, 1,1,1]},
      {"name":"Wrist","parent":0,"rest":[0.2,0.3,0, 0,0,0,1, 1,1,1]}
    ],
    "attachments":[
      {"bone":0,"location":[0,0,0],"rotation":[0,0,0,1]},
      {"bone":1,"location":[0,0,0],"rotation":[0,0,0,1]},
      {"bone":1,"location":[0,0,0],"rotation":[0,0,0,1]}
    ],
    "masks":{"hand":[1]},
    "clips":[{"name":"Swing","channels":[0,3]}]
  }
}
```

## Choose melee depth

Set `geometry.planar_melee` to `true` for swings that should connect across
the play plane even when the weapon passes in front of a fighter. Ordinary
fighter melee checks then center the attack and the victim's sampled hurt
shapes at zero depth. Capsule endpoints move together. Box axes keep their
orientation. This applies both when a hit window opens and while it stays
active. The default is `false`.

The option leaves projectiles, items, other actors, root capsule tests
and special point poses unchanged. The match's depth reach rule still
applies. It also leaves all sampled tracks intact for later checks.

## Write `samples.bin`

Use little-endian 32-bit floats, with no header, offsets or padding. Keep
all values finite within ±65535 and radius scales nonnegative. Limit
`samples.bin` to 112 MiB. The selected fighters together may use up to 128 MiB
of tracks, including moves linked at match start. Write these blocks in order.

1. **Shape frames.** For each clip in `geometry.clips` order, write every
   frame. Start with the root pair, then each shape in declaration order.
   End with the center pair if `geometry.center` names a bone. Pairs are
   forward and up. Triples add depth.

   | Shape | Values in one frame | Floats |
   | --- | --- | ---: |
   | Sphere | Center triple, radius scale | 4 |
   | Capsule | Two endpoint triples, radius scale | 7 |
   | Box | Center triple, three signed half-axis vectors in local X, Y, Z order | 12 |
   | Socket | Attachment pair | 2 |

2. **Local poses.** Omit this block without `skel`. For each clip in
   `skel.clips` order, write a full starting transform per bone. Then write
   one row per frame, including the first. In bone order, write only the
   channels selected by that bone's mask. Add 1 for translation (3 floats),
   2 for rotation (4) and 4 for scale (3). Write them in that order. A zero
   mask uses the starting transform throughout.
3. **Socket axes.** Repeat the frame order of block 1. For each socket with
   `track_axes`, in shape order, write three scaled 3D basis vectors (9 floats).

The example takes 40 shape floats (2 × 20), 34 pose floats (20 starting
values plus 2 × 7), then 18 socket floats. The exact length is 368 bytes.

## Checks

- Use 1–1,025 shapes and 1–4,096 clips. A 3D hit box takes three positive
  half lengths in `extent` (0.0001–65535 each). Omit `radius`, `half_height`,
  `capsule` and `planar`. Set `absolute_rotation` to keep its axes fixed
  when the bone turns. Use `order` values from 0 to 2047. Supply perpendicular
  half-axis vectors or all nine zeros for an inactive box. If the axes
  collapse during blending the box is inactive for that sample.
  A hit shape can restrict `overlaps` to a nonempty
  list of distinct channels from `Pawn`, `DamageDestructible`,
  `ProjectileDestructible`, `ItemDestructible` and `HurtBox`.
- The [local skeleton](../../crates/mvs-sim/src/package/full/geometry/skel.rs)
  has 1–256 uniquely named bones. Use zero-based indices. Only the root
  omits `parent`. Each other bone names an earlier parent by index. Give
  each shape one attachment in shape order. Its bone index must match the
  shape's bone name. Omit both for a shape without a bone.
- Each rest pose and full sample has translation XYZ in metres, quaternion
  XYZW and scale XYZ. Keep local translations, attachment locations and
  signed scale components within ±64. Quaternion squared length must be
  0.999–1.001. Along each parent chain, the product of the largest absolute
  scales per bone across all poses, counting at least 1 each, cannot exceed 1024.
- Declare up to 64 named bone masks, each a nonempty list of distinct bone
  indices. Include at least one local clip. Each names a different geometry
  clip and uses its frame count. Give one channel mask (0–7) per bone.
  Additive tracks and blend tables are unsupported in `skel`.
