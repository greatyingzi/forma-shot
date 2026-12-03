# forma-shot

White-model (greybox / clay) **shot renderer** for video-generation conditioning.

Part of the [forma-shot](https://github.com/greatyingzi/forma-shot) fork, based on
upstream forma v0.4.1 (MIT). See `/NOTICE` for provenance and licensing.

```
scene.forma  --(forma eval)-->  mesh.glb  --(forma-shot)-->  frames{clay, depth, normal, mask}  --(ffmpeg)-->  mp4
```

## Why

Video models (VACE / Wan-animate / FunControlNet style) need a *structure* reference:
a stable, textureless greybox shot where camera, staging and silhouette are exact.
Blender can do it, but a 4-second 720p shot costs ~50 s of EEVEE render time per take.
`forma-shot` renders the four conditioning channels in **one rasterization pass**,
in ~45 ms/frame at 720p with 2x SSAA — take iteration drops to seconds.

## Usage

```bash
# 1) geometry from forma (any forma scene works)
forma eval --strict --out examples/humanoid.glb examples/humanoid.forma

# 2) a shot description
cat examples/humanoid_orbit.json

# 3) render four channels + encode mp4
forma-shot build examples/humanoid_orbit.json --out /tmp/shot --encode

# inspect a mesh
forma-shot info examples/humanoid.glb
```

## Shot format

```json
{
  "scene": "humanoid.glb",
  "size": [1280, 720],
  "fps": 24,
  "duration": 4,
  "ssaa": 2,
  "channels": ["rgb", "depth", "normal", "mask"],
  "camera": [
    { "t": 0.0, "pos": [3.4, -4.6, 1.75], "target": [0, 0, 0.95], "lens": 50 },
    { "t": 4.0, "pos": [-3.4, -4.6, 1.75], "target": [0, 0, 0.95], "lens": 50 }
  ],
  "actors": [
    { "t": 0.0, "rot_z": 0.0, "pos": [0, 0, 0] },
    { "t": 4.0, "rot_z": 30.0, "pos": [0, 1.2, 0] }
  ]
}
```

- `camera`: keyframes, linearly interpolated. `lens` is 35 mm-equivalent (horizontal
  36 mm film back), matching stills-camera framing.
- Multi-object shots use `scenes`: every entry is its own mesh with its own rigid
  keyframe track, so actors move independently (vehicles, props, extras).
  A single-mesh shot can still use `scene` + `actors`.
- `actors` (legacy) / per-scene `keys`: rigid keyframes — yaw plus world offset.
  Per-bone FK puppets are the next milestone.
- `channels`: any subset of `rgb`, `depth`, `normal`, `mask`.

## Output

```
f0000_rgb.ppm     clay, Lambert shaded, ~0.86 albedo, light grey background
f0000_depth.pgm   16-bit, near = white, globally normalized (stable across the shot)
f0000_normal.ppm  view-space normal map (encoded 0..1)
f0000_mask.pgm    silhouette, 255 = object
```

`--encode` shells out to `ffmpeg` (override the binary with `FFMPEG=/path/to/ffmpeg`).

## Design notes

- **Depth is normalized per shot, not per frame.** Per-frame auto-ranging makes the
  depth channel pulse, which video models amplify into breathing artifacts.
- **SSAA instead of post AA.** Edges are rendered at 2x and box-filtered; the depth
  channel takes the nearest sample so silhouettes stay sharp.
- **Flat shading from face normals.** Deliberate: crisp facets read as "structure",
  not as material.
- **No skinning.** Every actor is rigid today, which is exactly what a greybox needs.

## Performance (Apple Silicon, single thread)

| shot | cost |
|---|---|
| 96 frames, 1280x720, SSAA 2, 4 channels, + x264 | **4.4 s** |
| same, Blender EEVEE clay (800x450, 1 channel) | 49.5 s |
| Blender EEVEE 1280x720 | ~50 s |

## Examples

| shot | what it shows |
|---|---|
| `examples/humanoid_orbit.json` | single mannequin, camera arc, actor yaw |
| `examples/theater_dolly.json` | interior, camera dolly, depth-stable range |
| `examples/station_shot.json` | **multi-object**: station + walking father + waiting child + arriving train |

Build any example with: `forma eval --strict --out examples/<name>.glb examples/<name>.forma`

## Status

- [x] multi-object shots (`scenes` with independent keyframe tracks)
- [x] GLB loader (positions + normals + indices, Y-up -> Z-up)
- [x] perspective camera with linear keyframes, 35 mm-equivalent lens
- [x] z-buffer rasterizer, Lambert clay, SSAA
- [x] four channels in one pass, ffmpeg encode
- [ ] FK puppet rigs (walk / turn / wave beats)
- [ ] multi-actor scenes with separate transforms
- [ ] screen-space AO for a softer clay look
- [ ] MCP tool surface
