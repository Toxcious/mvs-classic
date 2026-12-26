# Particle surfaces

A [particle emitter](fighter-format/particles.md) can draw one of the
game's built-in translucent surfaces. Keep `material` and `index` set
to an installed emitter of the same type. Add `surface` and `textures`
to the emitter. Supply one local 2D image for each slot, in order.
Omit `sheet` and do not leave slots empty. The renderer accepts only
the listed settings and images. It always runs its own shaders.

This emitter fragment uses a single image. The red channel controls
opacity and mixes a gray base with the particle color. The fourth
dynamic parameter follows the owner's palette color.

```json
{
  "textures": ["$asset/spark"],
  "surface": {"kind":"mask_tint","base":0.1},
  "parameters": [
    {"curve":{"values":[0]}},
    {"curve":{"values":[0]}},
    {"curve":{"values":[0]}},
    {"curve":{"values":[0.5]},"team":true}
  ]
}
```

## Choosing a surface

In the table, R and G mean the red and green channels of a texture.
Each row lists the fields to include inside `surface` beside `kind`.
The texture list belongs on the emitter.

| `kind` | Emitter | Texture slots in order | Fields |
|---|---|---|---|
| `rgba` | sprite | RGBA image | optional `overlay`, `extent` and `offset` |
| `contact` | sprite | light G, coverage R, shape G | `speed`, `falloff`, `intensity`, `depth` |
| `arc` | mesh | noise R, mask R | `frequency`, `speed`, `distortion`, `falloff`, `scale`, `shift`, `intensity`, `fade`, `base`, `strength` |
| `spike` | sprite | shape G | `scale`, `base`, `strength` |
| `tiles` | mesh | RGBA atlas | `columns`, `rows` |
| `mask_tint` | sprite or mesh | mask R, or G with `green` set to true | `base`, optional `green` |
| `scroll_dissolve` | mesh | moving mask R | `scale`, `speed`, `intensity`, `falloff`, `fade`, `depth` |
| `smoke_dissolve` | sprite | smoke R or G, noise G | `scale`, `speed`, `falloff`, `strength`, `depth`, `base`, optional `tint` and `green` |
| `masked_trail` | ribbon | noise R, cloud R, mask R | `noise_scale`, `noise_speed`, `noise_power`, `cloud_scale`, `cloud_speed`, `fade`, `bias`, `tint`, `strength` |
| `edge_fade` | mesh | contour R | `scale`, `falloff`, `strength` |
| `sweep` | mesh | contour R, reveal G | `scale`, `falloff`, `strength`, optional `depth` |
| `double_sweep` | mesh | strands R, warp G, stroke G | `scale`, `distortion`, `strength` |
| `edge_streak` | mesh | contour R, highlight G | `scale`, `falloff`, `strength`, `offset`, `base` |
| `wispy` | sprite | warp G, noise R, opacity R | `depth`, `distortion` |
| `fog` | sprite | gust R, density G, plume R, cutout G, detail G | `scale`, `speed`, `speed2`, `depth`, `base`, `falloff`, `strength`, `distortion` |
| `burst` | sprite | gust R, pulse G, mask G, density G, detail G, cutout R, plume R | `scale`, `speed`, `speed2`, `depth` |
| `shadow` | sprite | noise R, mask R | `scale`, `speed`, `shift`, `distortion`, `intensity`, `strength`, `depth` |
| `flame` | sprite | noise G, density G, shape G | `scale`, `speed`, `scale2`, `speed2`, `distortion`, `base`, `strength`, `depth`, optional `local` and `gain` |

### Settings

- For `rgba`, set `overlay` to true to draw through foreground geometry.
  With this enabled, optionally provide `extent` as a width and height
  from 1 to 512 and `offset` as a pair from -1024 to 1024. The sprite
  is then centered at the projected particle position plus that offset,
  with positive Y down. Dimensions scale with the smaller viewport
  dimension, using 1080 pixels as reference. This mode ignores world
  size, rotation and pivot and selects the current atlas frame directly.
- `contact` draws a glow where the sprite intersects opaque geometry.
  `depth` controls how far the glow reaches from that geometry.
- For `smoke_dissolve`, set `green` to true to read the mask from G.
  An optional `tint` replaces the team palette with a fixed base color.
  The highlights then use the particle color directly.

- Scales and speeds are pairs of numbers between -64 and 64, except
  the single `scale` for `spike` (0 to 32) and the single `speed` for
  `arc` (-64 to 64). Set `frequency` on an arc from -64 to 64.
  Scales set repeats across the image. For `fog`, `flame` and `burst` they set
  repeats per centimeter in the vertical plane through the sprite.
  Speeds set repeats per second. `speed2` scrolls the density texture.
- For `flame`, set `local` to true to scroll both noise layers in image
  coordinates. Set `gain` from 0 to 32 to control color mixing. It defaults to 2.
- For `edge_streak`, `offset` shifts the highlight horizontally by -64 to 64 repeats.
  `shift` is a pair of offsets in that range.
  `bias` shifts the dissolve threshold and `distortion` controls how far
  noise shifts the sample coordinates. Both accept -1 to 1.
- `base`, `strength` and `intensity` accept 0 to 32. For `contact` and
  `arc`, `intensity` can go up to 128. Flame opacity
  accepts a `strength` up to 128 and `double_sweep` up to 512. `tint` is a linear
  RGB triple in the same range.
- `falloff`, `fade` and `noise_power` are exponents from 0.01 to 32.
  `depth` softens the intersection with opaque geometry over 0.1 to
  10,000 centimeters.

### Animation

The first three entries of `parameters` feed X, Y and Z respectively.
Use X for the dissolve threshold on `flame`, `scroll_dissolve` and
`smoke_dissolve`. The latter also reads Y as a vertical shift.
Both edge surfaces use X and Y to pan their contour. For `wispy`,
X warps the sample, Y controls its threshold and Z scrolls the noise.
For `fog`, Y scales the cutout. For `burst`, X scales the cutout and Y
crossfades from a ring at 0 to smoke at 1.

Both sweep surfaces use X to pan the stroke. For `sweep`, Y controls how
much of the reveal texture passes through.

For `tiles`, supply 1 to 32 columns and 1 to 32 rows. The fractional
part of X chooses the front image from left to right, then top to bottom.
The first cell supplies the reverse side and the alpha mask for both faces.

On all surfaces except `tiles`, `edge_fade` and `wispy`, use the fourth entry
to set team color. A constant of 0.5 keeps the original tint. The
example above uses this as a fallback if the emitter has no owner.

Use `motion.atlas` on a sprite to select a frame. `mask_tint` and
`smoke_dissolve` can blend adjacent frames. The other sprite surfaces
use the selected frame alone.
