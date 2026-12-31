---
audited: 2026-12-11
status: in-progress
---

# RentEarth: the city lit by night

At night the deck is one flat blue-grey. The city's lamps, strips and signs
glow without lighting anything near them, and people are hard to see. The
picture also changed when the camera turned a little. This plan lights the
city in three layers, the way large game cities are lit: baked light for
everything that stays still, a few real-time lights for what is near the eye
and what moves, then post-processing. It ends with what each layer costs and
the order to build them in.

## Done on `wt/night`

- **Exposure no longer swings when the camera turns.** `world/sky.rs` measures
  `Roofed` with five steep rays from the eye. Standing on the starship's deck,
  the orbiting camera went under the hull's wing at heading 147 and out again
  at 75. Every time it did, the exposure moved two stops, the sky's light
  dropped to 5% and the lamps to an eighth. Now a fan of 13 rays is cast from
  the eye and the same fan from the player's head. The scene counts as roofed
  only where both are covered. Cost: 26 raycasts a frame.
- **Layer 2 proof: lights from what glows** (`places/glow.rs`). Each piece's
  glTF says which faces glow: the emissive factor and strength, sampled from
  a small level of the emissive map at each triangle. Glowing faces that touch
  are joined into one patch, with a position, a facing, a length and a
  colour. Up to 24 rect lights and 16 point lights are handed to the patches
  nearest the eye. Lights are lent only within 70 m and only at night. They
  are sized to how bright the patch is drawn, at 30% of that, and reach at
  most 12 m. They cast no shadows. Reading the glTFs takes one pass off the
  frame thread at load. This needed two crates already in the lock:
  `basis-universal` and `ruzstd`. Bevy's own transcode to plain pixels
  miscounts level sizes and panics, so maps are read as BC1.

## Done on `wt/night2`

- **`bin/city_light`** bakes what the city's glows throw over the Grand Deck
  (city frame x -130..500, z -330..125, from the deck to 18 m up; cells
  2 m across and 1.5 m up, 315 × 12 × 228). It takes the same glows as
  `glow.rs`, 2,118 of them. Each cell gets light only from glows it can see
  past the city's own triangles (the first LOD of each piece, 2.8 million
  triangles), plus one bounce off a grey of 0.3. The run takes 7 s and
  0.8 GB, and writes about 2.5 MB:
  `assets/city/mega_city/light/deck.light.bin`, an LFS `.bin` holding
  zstd-packed RGB9E5 ambient cubes.

      RENTEARTH_ASSETS=<assets> cargo run -p rentearth --bin city_light -- \
        <assets>/city/mega_city/light/deck.light.bin

- **`places/baked.rs`** adds that light over the lit picture by night, in one
  pass after the deferred lighting: by each pixel's place, facing and colour,
  so people walking through pick it up. It is added to the sky's light, not
  put in its place. That is why it does not need the moon and sky baked in,
  as a Bevy irradiance volume would. Inside the volume, `glow.rs` no longer
  lends lights to the city's own glows; the starship's and the crowd's still
  get them. Without the file, nothing changes.
- **Strips halo.** By night every glowing map is turned up to at least 8, so
  a strip drawn at its daytime 1 or 2 now blooms.
- Not yet built: a moon task and a stale-bake check
  (`apps/rentearth/moon.yml` is held by another session), and the bake's
  inputs hashed into the file.

## Layer 1: baked light (the main line)

**Irradiance volumes**, not lightmaps.

- **Lightmaps.** Each placement needs its own lightmap. The city has 162
  pieces placed 8,914 times, so that means a UV2 channel on every piece and
  thousands of atlas tiles. The meshlet path does not take lightmaps.
- **Irradiance volumes.** Bevy 0.20 has them, and they work on Metal: binding
  arrays are available, so several volumes can be bound at once. They light
  every surface inside their box, both moving things and still ones, so people
  pick up a lamp's colour as they walk past.
- **Format.** A volume is Half-Life 2 ambient cubes: a 3D texture of
  Rx × 2Ry × 3Rz texels.
- **Cost per frame.** Three filtered texture reads per lit pixel in deferred
  lighting. That is small, but not yet timed.
- **Catch: a volume replaces the sky's diffuse light.** Inside a volume, Bevy
  uses its light and not the sky's (`pbr_functions.wesl`). So the bake has to
  hold the moon and sky light as well as the lamps. Otherwise everything
  inside the box goes darker. For the same reason, I did not make the arch
  proof a baked one: a bake that holds only the lamps would have darkened the
  arch.
- **Day and night.** Bake two volumes per district, night and day, and blend
  their `intensity` by `Night`. To start, bake night only and fade it out at
  dawn, leaving the day to the sky as it is now.

**Bake pipeline.** Build a Rust bin, `bin/city_light`, alongside
`city_collision` and `city_meshlets`. Inputs:

- the scene (`scene.json`, `additions.json`, `removals.json`);
- each kit's `city.json` and glTFs;
- `glow.rs`'s patches, the lamp pools and the scene's rect lights;
- a moon and sky term, matched to what `sky.rs` gives at midnight.

For each voxel it takes the six-sided direct light, with sight tested against
`collision.json`, plus one bounce off the albedo. It writes one KTX2 per
district (RGB9E5) and stores a hash of its inputs in the file.

Blender is the other route: Eevee bakes irradiance volumes, and
`bevy-baked-gi` exports them. It would mean scripting 8,914 placements into
Blender, and the lights would no longer come from the one source that
`glow.rs` already reads. I recommend the Rust bin.

**What gets committed:**

- `assets/city/mega_city/light/<district>.ktx2`, through LFS.
- At 2 m voxels, a district 256 × 256 × 32 m is about 3 MB.
- The Grand Deck and its streets should come to roughly 10–20 MB.

**When the city changes:**

- Run `moon run rentearth:light-bake`. It needs about the CPU of a
  `city_collision` run.
- A check task compares the stored hash with the current scene and fails the
  check when the two differ. A stale bake still loads, so nothing breaks; it
  just goes out of date.

## Layer 2: a small budget of real-time lights

This is `glow.rs` as above, together with the street lamps' existing pools
(`lamps.rs`, 28) and the scene's rect lights. Once layer 1 has baked their
bounce, these stay for what the bake cannot do:

- light on moving people and craft;
- the sharp pool right under a lamp.

The budget is about 40 lights, chosen by distance. Not timed yet. Rect lights
cost more per pixel than point lights, so their count is the setting to turn
down first.

## Layer 3: post-processing

- **Bloom.** It is on (`Bloom::NATURAL`, widest glow at 0.5, `grade.rs`).
  Strips barely halo because they are thin (1–3 px) and their emissive is
  1–30. To fix: raise the night emissive of the strip materials, as
  `facade.wesl` already does for neon (×2.6), rather than strengthening bloom
  for the whole picture.
- **Screen-space reflections.** Bevy 0.20 has them for deferred rendering,
  which the game uses. Gated by roughness, they would put lamps into the wet
  deck. Expect 1–2 ms at 1440p, so try them behind the settings menu.
- **Volumetric fog / light shafts.** `FogVolume` plus `VolumetricLight` works
  per light and ray-marches, so it is costly. Keep it to a handful of named
  lamps; `haze.rs` plumes and searchlights already cover some of this.
- **Exposure.** Fixed above. **Grade** is in place (`grade.rs`, `CITY_NIGHT`).

## Solari (ray-traced global illumination) on a Mac

Moved to [rentearth-lighting](../rentearth-lighting/README.md): a spike, then
an opt-in Settings toggle behind a cargo feature.

## Order

1. Exposure fix and `glow.rs` (on `wt/night`).
2. `bin/city_light`: a night volume over the Grand Deck, with the sky term
   included; check it against the shots.
3. Raise the strips' night emissive so they halo.
4. Day volume and blending, if the day needs it.
5. Screen-space reflections on the deck, behind settings.
6. Volumetric shafts on a few lamps.
