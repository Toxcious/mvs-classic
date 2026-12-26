# Separate model sources for custom fighters

Use `presentation.json`'s `library.sources` when a model has several rigs or when
a tool exports one piece at a time. GLB and separate sources can share a library.
The following fragment names two independent files.

```json
{
  "library": {
    "sources": {
      "main": "main.fasset",
      "coat": "coat.fasset"
    }
  }
}
```

A source name is unique across the library and other assets. A mesh named
`main` is addressed as `$asset/main` in the model. Bind its material slots
through that model's existing team sets. A texture named `coat` can go in
a surface template's `parameters.textures` map as `$asset/coat`. The library
accepts no shaders, material programs or external file references.

Keep files beside the presentation document. Each filename is a stem of
1–96 ASCII letters, digits, underscores or hyphens followed by `.fasset`.
Avoid reserved Windows device names. Each file is limited to 32 MiB,
including the descriptor. Up to 2048 source files share the presentation
budget. The combined library limit is 512 MiB, with up to 128 source
skeletons, 512 source meshes including standalone props, 512 clips and
1024 textures. The complete presentation, including audio, also has to
fit the match budget.

## Binary layout

All integers and floats are little endian. Start with ASCII `FAS1`, a
u32 byte count, then that many UTF-8 bytes containing one JSON object
(up to 1 MiB). The binary payload follows immediately. All arrays are
packed without padding or offsets. The loader derives the offsets and
package-specific paths. All numeric values must be finite.

### Skeleton

A `"type":"skeleton"` object has three arrays and no payload. `bones` holds
1–1024 unique joint names of up to 128 bytes each. `parents` holds the
parent index per joint, starting with −1 for the root. Every other index
must reference an earlier joint. `pose` is a flat list of ten numbers
per joint in local space, with XYZ translation in centimetres, XYZW
unit quaternion and XYZ nonzero scale, in that order.

### Mesh

For `"type":"mesh"`, give a `vertices` count up to 256000, `slots` as
a list of names, and `sections` as pairs [slot index, index count].
Use at most 1024 slots and 1024 sections. Each section is consecutive
and holds whole triangles. The total limit is 384000 triangles. For
skinning, add a `rig` object containing the same three arrays as a
skeleton. It holds the mesh's own bind pose.

Write complete streams in the following order. Each stream has one
element per vertex. Omitted boolean switches default to false.

1. XYZ positions as three f32 values, then tangent X and tangent Z as
   separate signed normalized byte quadruples.
2. UV0 as two f32 values, then UV1 in the same format if `uv1` is true.
3. RGBA unsigned normalized bytes if `color` is true.
4. For a rigged mesh, four u16 joint indices, then four weight bytes.
   Repeat those two streams if `eight` is true. Every joint index
   must exist, even for zero weights. Each vertex's weights sum to 255.
5. The final stream is one u32 per index, indexing the vertex arrays.

### Clip

For `"type":"clip"`, give `skeleton` as a source skeleton name without the
`$asset/` prefix. Supply `frames` (1–16384), `length` in seconds (up to 600),
positive `rateScale` (up to 100), `interpolation` (0 linear, 1 step),
`rootLock` (0 rest, 1 first frame, 2 zero), and the booleans `rootMotion`,
`forceRootLock` and `normalizedRootMotionScale`. Optional `additive` selects
local additive data. `curves` is an array of up to 256 objects, each with
a unique `name` and 1–16384 `keys` in increasing time order. Each key
contains `time`, `value`, `arrive`, `leave` and `interp` (0–2).

Write a u16 joint index followed by rotation, translation and scale
channels, repeating to the end of the file. Each joint may appear once.
A channel starts with a u32. Use all bits set for a zero vector or
identity rotation. For an absent scale channel use 0xfffffffe.
For a straightforward exporter, write `0x10000000 | key_count` followed
by one f32 XYZ triple per key. A rotation stores the XYZ components of
a unit quaternion with nonnegative W. Keys are evenly spaced and the
count ranges from 1 through `frames`.

Compressed channels use the following fields in the same word.

- Bits 0–23 hold the count. Bits 24–26 select X, Y, Z in that order.
  A zero mask means XYZ only for format 1. Omitted components are zero.
- Bits 28–31 select format 1 (f32 components), 2 (u16 components, decoded
  as (v − 32767) / 32767 for rotations or v − 255 for vectors), or 3 for
  vectors only. Format 3 stores one f32 minimum/range pair per selected
  component followed by one packed u32 per key. From low to high the XYZ
  fields take 10, 11 and 11 bits. Subtract 511, 1023 or 1023 respectively,
  divide by that same constant, multiply by range and add minimum.
- If bit 27 is set, append one frame index per key, strictly increasing
  and less than `frames`. Use u8 for at most 255 frames, u16 otherwise.

### Texture

A `"type":"texture"` descriptor gives `width` and `height` in pixels
(1–4096), boolean `srgb`, and integer `format`. Optional integer `levels` counts
the mip levels including the largest. It defaults to one. Write each
level tightly packed, largest first. Halve each dimension at every step,
rounding down with a minimum of one pixel. Stop at or before 1x1.
Supplying these smaller images reduces shimmering at a distance.

Formats 0 through 5 are BC1, BC2, BC3, BC4, BC5, BC7 in order.
Each dimension of the largest image must be a multiple of four.
For storage, round smaller images up to whole 4x4 blocks. Each block uses eight bytes
for BC1 and BC4, sixteen for the others. Formats 6 and 7 are one byte
of grayscale and four RGBA bytes per pixel respectively.
