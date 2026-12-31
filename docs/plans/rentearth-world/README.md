---
audited: 2026-11-26
status: partial
issues: [80, 78]
---

# RentEarth — The First Planet

Tracked in #80 (terrain) and #78 (ocean).

The first Earth-like world: land in biomes, a sky with clouds, an ocean. The
patch the characters stand on today is a 120 m square of flat-shaded ground;
this plan replaces it with ground that reads as a place from a person's height,
and keeps the frame budget a long-term game needs.

## Principles

- **Real light.** Ground, water and clouds are lit by the one sun and sky, so a
  day cycle and other planets' light come free later. Nothing bakes light in.
- **Textures from Poly Haven** (CC0). Fetched by a pinned manifest, never
  committed: licence allows it, but the repo has no LFS and they are large.
- **Few draws, few bindings.** A terrain chunk is one draw with every biome's
  maps in three texture arrays; biome weights are computed in the shader from
  height, slope and noise, not painted.
- **One height function.** The CPU `height(x, z)` the figures stand on is the
  same field the ground mesh is built from, so feet and ground never disagree.

## 1. Land

Tracked in #80.

| Step | What                                                                          |
| ---- | ----------------------------------------------------------------------------- |
| 1a   | `bake/polyhaven.py` + `bake/biomes.json`: fetch pinned textures, `moon run rentearth:textures` |
| 1b   | Terrain: a larger field (fBm, a coast falling under the sea), chunked, smooth normals |
| 1c   | Terrain material: `ExtendedMaterial<StandardMaterial, _>` with albedo / normal / ARM arrays, weights by height and slope, triplanar rock on steep faces, tiling broken by noise |
| 1d   | Props placed by biome (trees in forest, rocks on slopes), not uniformly       |

Biomes of the first planet, low to high: beach sand, meadow grass, forest
floor, rock (any steep face), snow.

VRAM: five layers at 1k, RGBA8 with mips, is ~28 MB per array, ~85 MB for the
three. At 2k it is four times that, which is where block compression (KTX2,
BC7/ASTC, encoded offline) becomes the next step, not before.

## 2. Sky and clouds

Tracked in #79.

- Bevy's physically based `Atmosphere` on the camera (scattering from the sun's
  angle, so dawn and dusk colour themselves), with `ClearColor` gone.
- Clouds: a high layer drawn by a shader from animated fBm, lit by the sun's
  direction with a cheap self-shadow march, cast onto the ground as a scrolling
  light-cookie term. Volumetric (raymarched 3D noise) only if the flat layer
  falls short from the ground; it costs several milliseconds a frame.

## 3. Ocean

Tracked in #78.

- A water surface at sea level, a grid that follows the camera: Gerstner waves
  summed in the vertex shader, finer ripple normals in the fragment.
- Fresnel between the sky's reflection and the water's colour by depth; depth
  read from the prepass (TAA already makes one) for shallows and shore foam.
- Figures cannot walk past wading depth.

## Renderer

Deferred since `6bc5ae407`, so meshlets can join: dense static meshes
(cliffs, rock scatter, buildings, ships, stations) as `MeshletMesh`, behind
`--features meshlets` until there is such content. Characters stay skinned
meshes, which meshlets do not take; their far LOD is MetaHuman's own LODs
switched by `VisibilityRange`, now that cards are gone.

## Later

- Planet scale: chunked LOD (quadtree) on a sphere, terrain streaming.
- Mesh shaders for grass and ground clutter.
- Meshlets (already behind `--features meshlets`) for dense rock and cliff
  meshes.
