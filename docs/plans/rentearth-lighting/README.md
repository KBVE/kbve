---
audited: 2026-12-14
status: planned
---

# RentEarth: lights and shadows that scale

Shadows pop on the starship's upper deck as the player walks. The cause is not
the ship: it is how every lamp in the game gets a shadow. This plan replaces
that with layers that cost the same however many lamps a place has, ties a
ship's lights to its power, and adds ray-traced lighting as a menu option on
machines that can run it.

The city's night bake is [rentearth-night-lighting](../rentearth-night-lighting/README.md).
This plan reuses its pipeline (`bin/city_light`, `places/baked.rs`) and
takes over its Solari section.

## Why shadows pop

- A lamp's shadow is a cube map: the scene drawn six times. So only a budget
  of lamps cast at once (`places/cast.rs`): one street-lamp pool (`CASTS`)
  and two "key" lights on the player (`KEYS`).
- The keys are picked every 0.25 s by how much light reaches the player's
  chest, and handed over through `places/lend.rs` with a 0.5 s fade
  (`FADE`) and a 1.5× hold for the current pick (`HOLD`).
- Walking under a row of ceiling lamps changes the pick, so a shadow fades
  out on one lamp and in on the next. The fade blurs the swap; it cannot hide
  it.
- A key is also dropped when the sun on the player, `illuminance × (1 −
  Roofed)`, outshines it. On a deck with openings `Roofed` wavers, so every
  lamp shadow can switch off and on together.
- A shadow budget picked by where the player stands gets worse as places gain
  lamps, gives NPCs and other players no lamp shadows, and drew area-specific
  code: `craft/starship.rs` `shade()` finds ship lamps by walking parents for
  `Starship` and clamps their range to the ship's sole.

## The layers

| Layer | Runtime cost | Grows with |
| --- | --- | --- |
| Circuit off | none | nothing |
| Lamp on, no shadow | per-pixel lighting | lit lamps near the view |
| Baked light per circuit | one volume read per pixel per circuit in reach | circuits |
| Screen-space AO | one screen pass | screen size |
| Dynamic shadow slots | six scene draws per slot | capped at 1–2 |
| Solari (opt-in) | ray queries per pixel | screen size, scene size |

The layer that grows with a place's size is the cheapest one, and the dearest
one is capped.

## 1. Steadier picking (stopgap) — done

Measured on the starship's two decks: `Roofed` and the sun gate were steady
indoors (roofed 1.0, sun 0), so they were not the pop. The pop was the
picker in `cast.rs`:

- It took the four brightest lamps before testing sight, so lamps through a
  floor or the hull filled the list; in the cockpit none of the four was
  seen and no lamp cast at all. It now looks down the list, up to twelve
  lamps, until it has more seen than it has keys.
- A key's shadow came or went in 0.5 s, so a hand-over read as a pop. Keys
  now fade over 1.5 s (`Hand::fading`); lent bulbs keep 0.5 s.

Walking the upper deck still hands keys between lamps as the brightest
changes; that is inherent to two dynamic slots and is what steps 3 and 5 fix.

## 2. Power and circuits — done

- **Data.** `Hull.circuits` in `vehicle.proto`: per room or deck, a box in
  the hull's frame, a `standby` share, the circuits it `opens_to`, and
  whether it is `outward` (seen from outside through a canopy or an open
  ramp). A lamp is on the circuit whose box holds it. The starship's row
  has four: hold, lower (passenger deck), upper, cockpit.
- **`places/circuit.rs`**, with no ship code: `Circuits` and `Power` on a
  root, `Housed` and `Level` on each lamp. A new lamp under a root with
  circuits is wired to its box and held short of the lowest floor; a
  downward rect gets `Reach` for its shadow copy. This replaced
  `starship::shade()`.
- **Lit by presence.** A circuit is lit while the player is in it or in one
  that opens to it; with nobody inside, only outward circuits. Each fades on
  over 0.5 s and off over 2 s. `city::dim` and the key picker scale by
  `Level`; a dark lamp is hidden, so it is never picked as a key.
- **Power states**, set by the owner (`craft/state.rs` for the starship):
  - Off: parked, nobody aboard or within 4 m. Every lamp off.
  - Standby: parked, someone aboard or boarding. Each circuit at its
    standby share.
  - Running: launching, flown or engines on. Full light.
  - Underpowered: the fit draws more than its reactor gives
    (`Misfit::Underpowered`): 55% and flickering.
- The cabin's light switch throws `Circuits::on`.
- Play scenario `ship_lights` walks a passenger seat, the hold, the
  passenger deck and the upper deck at night; the log names each circuit
  as the player enters it.

The cantina and station lamps are not on circuits yet; they need a row with
circuits (mapdb) and an owner that sets their `Power`.

## 3. Baked light per circuit — done (starship)

- **`bin/ship_light`** bakes one ambient-cube volume per circuit of the
  starship's row into `ships/spaceship_kit/light/<circuit>.light.bin`: 0.25 m
  cells over the circuit's box grown by 1 m, each lamp's direct light seen
  past the ship's triangles (five points on a rect, falloff as Bevy's), and
  one bounce off what is round it. About 10 s for the four.
- **Live share.** Once a root's bake is in, its housed lamps give `LIVE`
  (half) of their light live, for highlights and normal detail; the bake
  keeps the other half of the direct light, occluded, and all the bounce.
- **`places/circuit_light.rs`** packs a root's volumes into one 3D texture
  and adds them after deferred lighting, each scaled by its circuit's level
  and the city's `lamp_share`, so a dark or dimmed circuit's bake follows.
- Volumes are kept as a `balance()`th of the light so they fit RGB9E5.
- Test `the_ships_light_was_baked_from_the_ship_as_it_is` fails when the
  scene, circuits or lamps change without a rebake.
- **Limit:** ambient cubes give soft light and soft occlusion, not a crisp
  lamp shadow, nor contact darkening under feet and furniture (step 4).

The cantina and station follow once they have circuits.

## 4. Screen-space AO (N8AO port) — done, cost to cut

- `world/occlusion.rs` replaces Bevy's SSAO on the eye. Bevy's darkened
  ambient light only, and the baked light and lamps were added after it, so
  nothing in the ship was grounded.
- Half size: 12 cosine-weighted hemisphere samples round each pixel's normal
  from depth and the G-buffer, 0.8 m reach, noise turned each frame for TAA
  to settle (N8AO's temporal step). Full size: a 3x3 blur weighted by depth
  and facing, raised to `intensity` (1.6), multiplied in after deferred
  lighting and both baked passes, faded out from 40 to 90 m.
- `Occlusion` requires the depth and normal prepasses SSAO brought, which
  deferred lighting needs.
- `RENTEARTH_AO=0` and `RENTEARTH_CIRCUIT_LIGHT=0` leave each out.
- **Measured** 2026-12-14 inside the docked starship, soak build, 3024x1964,
  vsync off, on mains, median of 10 s runs alternated: no new lighting
  17.1-17.4 ms, with the bake 17.5-19.1 ms (within noise), with the AO
  19.1-21.8 ms. The AO costs 1.5-4 ms and should be under 1: fewer samples,
  depth kept in the half-size target, a 2x2 upsample. The base frame at that
  size was already 17 ms before this plan.

## 5. Capped dynamic shadow slots — done

- With layers 3 and 4 carrying lamp shadows, the slots shrink to one job: the
  single lamp lighting the player most, for a crisp shadow of the player and
  what is near them. `KEYS` is 1.
- The sun counts against a lamp only where it reaches the player: in a
  station's or hull's shade the nearest lamp keys the shadow.
- `rentearth::places::cast=debug` logs which lamps were wanted, hidden or
  too faint each time that changes.
- Thin pieces (rails, posts) still cast nothing under baked light alone; that
  is what step 6 is for.
- Keep the street-pool copy for open streets at night.
- `ContactShadows` on the sun and the slot copies stay as they are.

## 6. Solari spike — done, not earned yet

What Bevy 0.20.1's `bevy_solari` needs, read from its source:

- `EXPERIMENTAL_RAY_QUERY` and binding arrays. Bevy already asks the device
  for every feature the adapter has, experimental ones included, so nothing
  is requested by hand. The M4 Max offers them. WebGPU has none: never in
  the web build.
- `StandardMaterial` only, and only the sun (`DirectionalLight`), emissive
  meshes and the environment map light. Point, spot and rect lights are not
  seen, and Solari skips deferred lighting, so every lamp goes dark under it
  but its glowing fixture.
- Meshes with exactly position, normal, UV0 and tangent, `u32` indices, and
  `enable_raytracing`; an emissive mesh past 65,535 triangles panics it.
  Skinned figures do not qualify, nor meshlet-drawn pieces.
- A camera with `Msaa::Off` and a storage-binding main texture.

Measured 2026-12-16 on the M4 Max, on mains, soak build, from the save
`ship_lights` leaves on the upper deck, `RENTEARTH_BENCH=10` at 3840x2160,
vsync off, two runs each:

| | median | p90 |
| --- | --- | --- |
| Solari off | 27.4-28.1 ms | 30.1-31.3 ms |
| Solari on, starship only | 44.6-44.8 ms | 47.0-47.9 ms |
| Solari on, every eligible mesh | ~2,500 ms | |

- Tracing everything eligible (the city's plain pieces too) filled 412k world
  cache cells and ran at 0.4 fps. Only meshes under a root with `Circuits`
  are traced; the rest is still lit by Solari from the G-buffer, its shadows
  not traced against.
- Inside, the daylit ship read washed out, near white, with fireflies on the
  upper deck. The weathered and facade materials are lit from the G-buffer
  only. The baked circuit light and the AO are still added on top.
- In a dev build wgpu 30's Metal backend panics compacting a BLAS
  (`debug_assert_ne!(size, 0)` in `wgpu-core` `resource.rs`); a soak or
  release build runs. Solari always asks for compaction.
- Verdict: about 17 ms more a frame at 4K for a worse picture. Step 7's
  switch is in, off by default and behind its feature, for the next look
  (a later Bevy, lamps as emissive meshes, a denoiser).

## 7. Solari as a menu option — built, off by default

- **Cargo feature `solari`**, like `meshlets`: off for web and low-end
  targets. Without it the setting is greyed out.
- **At launch** `world/solari.rs` reads the device's features (Bevy asked
  for all the adapter has) and offers the setting only if Solari's are there.
- **Settings toggle** "Ray-traced lighting", saved with the player's settings:
  - Supported: on/off, live, no restart.
  - Not supported: greyed out, reading "needs a ray-tracing GPU", and left
    as it is.
  - Saved on but not supported now: falls back quietly.
- **One system owns the switch** (`world/solari.rs`): `SolariLighting` and a
  storage-binding main texture on the eye; point, spot and directional
  shadow maps off while on, and back on after for the lights it turned off;
  a traceable copy of each eligible mesh under a circuits root. The rest of
  lighting does not branch on it.
- Default off until the spike's numbers say otherwise.

## Order

1. Steadier picking, measured on the ship deck and a street.
2. Power states and circuits from data; `Housed` replaces `starship::shade()`. Done.
3. Baked light per circuit for the starship, then the cantina and station. Starship done.
4. AO: the N8AO port. Done; cost to cut.
5. Dynamic slots cut to the player's key light.
6. Solari spike. Done: not earned on Bevy 0.20.1.
7. Solari feature and Settings toggle. Built, off by default.
