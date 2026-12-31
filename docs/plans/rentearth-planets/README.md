---
audited: 2026-12-15
status: partial
issues: [172, 80]
---

# RentEarth — Land Across Planets

Tracked in #172, which
carries the same steps as a checklist and links back here. Grows out of
#80 and
[the first planet's plan](../rentearth-world/README.md).
The planet seen from space, the Sun and the other bodies are
[their own plan](../rentearth-space-bodies/README.md)
(#182).

Grows the first planet from one 512 m island to land on every side of it,
and on to other planets, without the game getting heavier as the world gets
bigger.

## Principles

- **Nothing of the ground is stored.** A planet's land is one function of a
  place on its sphere and a handful of numbers. Only what people made by hand
  (the home island, Cirrus, later towns) or changed in play is kept, and it is
  pressed into the function where it lies.
- **One function, every reader.** Figures' feet, the ground's mesh, the map
  and the ball seen from space read the same land, so they cannot disagree.
- **Cost is bounded by the view, not the planet.** A fixed number of tiles
  about the eye, each the same size of mesh; a bigger planet costs nothing
  more, a smaller one less.
- **Off the frame thread.** Tiles, scatter cells and their colliders are
  built on the compute pool and handed to the GPU a few a frame.
- **Measured before it grows.** New layers report against the soak budget
  (step 9) before they land.

## Steps done

| Step | What | State |
| ---- | ---- | ----- |
| 1 | The planet's land over its sphere: `terrain/land.rs`, f64 value-noise fBm on the sphere (land at 40 km, coasts bent to ~80 m; continents and ocean basins at 3,000 km move the coast, so they are solid land or open sea with archipelagos along their margins, home kept as it was), the island blended in to its own sea by 512 m. Starter seed 121: a continent ~3 km west, open sea east under Cirrus. | done |
| 2 | Ground streamed about the eye: `terrain/stream.rs`, a quadtree of 64-quad tiles, 1 m between vertices near and doubling each ring. Skirts hide cracks between levels; a whole set is swapped in at once; seabed over 10 m down is not drawn. Level-0 tiles carry colliders. The ground is bent over the planet about the eye in its vertex stage (`rounded.wesl`), as the far sea is. | done |
| 2b | Elevation: mountain belts of ridged multifractal over a warped domain, up to ~1.5 km. Biome bands per planet (`Land::bands`, 18× the island's: trees to ~500 m, snow from ~700 m); snow holds on all but the steepest faces. The streamer measures the eye over the ground under it, and reaches past the eye's horizon by the tallest land's own, to 60 km. | done |
| 2c | Variety: plains against uplands (ridged hills to `Land::uplands`, 150 m), some stepped into mesas; swells on the plains; valleys winding through hills and ranges (passes); 28 m cliffs along some coasts. | done |
| 3 | Geomorphing: each vertex carries in UV 0 how far it moves to lie on its parent's grid, and in UV 1 how far the parent moves toward its own, so a tile and its parent agree at every distance; the slide runs from 0.5 to 0.85 of the swap distance, leaving slack for the eye's movement between choosing tiles and showing them; the top level never slides. | done |
| 4 | Scatter (`terrain/scatter.rs`): 128 m cells to 900 m, one merged mesh each, built off-thread from the biome weights; trees as thick as the forest, boulders on rock. Within 200 m (counting the eye's height) a cell's compound collider, built with its mesh, goes on and it casts shadows. Flat-shaded placeholders. | partial |

## Areas of focus

Ordered by value to the player for the work. Sizes S/M/L.

| # | Area | First step | Size | Needs |
| - | ---- | ---------- | ---- | ----- |
| 9 | **Begun** (`hitch_continent_walk`, `_look`, `_high` under `rentearth:game-hitches`; each second's costs row carries the ground's `terrain::Load`: tiles, triangles, builds in flight and waiting, scatter cells and their cards' triangles; a scenario's `[budget]` fails the run past `triangles` or `frame_ms`. Left: frames measured on a quiet machine in a build fast enough to hold 8.3 ms to). **Soak and budgets on the continent.** Frame time, triangles, tile builds, upload queue, scatter cells, with a budget the run fails over (2.5 M triangles, 8.3 ms). | A continent route as a `hitch_*` scenario (`rentearth:game-hitches`) and `RENTEARTH_BENCH`, logging stream and scatter counters. On a quiet machine. | S | — |
| 10 | **Done** (`Shore` keeps a near and a far window about the eye, on the patterns' plane). **Coasts everywhere: a moving shore window.** The shore field (shoaling, breakers, swash, foam, spray, ripples' land mask, beach sand distance) is measured over the island only. Re-measure a 512 m window about the player off-thread as they move, update `field()` and `SEABED`; the island's field is the first window. | Make `Shore` own its origin; `Rising`-style task on crossing 128 m from its middle. | M | — |
| 11 | **Done.** **The map shows the continents.** `map.rs` bakes ±320 m; past it the map is empty sea. A coarse second bake (±40 km, ~150 m a texel) through the same `bake`, read where the fine picture ends. | Second bake in `map.rs`, sampled in `map.wesl` past the fine rim. | S | — |
| 12 | **Height readers sample the built ground.** `height()` per figure per frame runs ~50 octaves of f64 noise on land; read the level-0 grid the streamer already builds, falling back to the function. Feet then match the drawn mesh exactly, and the same grid can stand in for colliders past level 0. | Bench `terrain::height`; keep level-0 heights in an `Arc` grid; read from `foot.rs`, `people/nav.rs`, `people/crowd.rs`, `beast`. | S–M | 9 |
| 13 | **Done** (the `Globe` carries its `Land`, centre and body; `land::STARTER` only seeds home's). **Land as a resource.** `land::STARTER`, `planet::RADIUS` and the `OnceLock<Globe>` become one `Res` holding `Land` and `Globe`. Unblocks step 6 and other planets. | Thread `Land` through `stream::wanted`, `on_the_planet`, `bands`. | S | — |
| 14 | **Far forest.** Past scatter's 900 m forests are bare texture. Fade a canopy colour in by forest weight in `terrain.wesl` over the same band scatter fades out; later crossed cards per 512 m cell to ~3 km. | Shader fade by forest weight and distance. | S, then M | 9 |
| 15 | **Grass on the continent.** The city's grass (`scene/grass.rs`) asks a painted tuft map where to grow; let a metre cell within 70 m ask `biome()`'s meadow weight instead. | A cover source behind `Cover`. | M | 9, 12 |
| 16 | **Stamps: places and player edits.** One list of stamps (centre, radius, flat height, falloff, or a sparse delta grid) applied in `height()`; the island blend becomes the first. Streamer and scatter rebuild only what a changed stamp overlaps; only stamps are saved. Towns and pads sit on generated land. | Generalise `height`'s island blend into `Stamps`. | M | 13 |
| 17 | **Lakes and rivers with their own water.** Inland basins below sea level fill with the sea today (waves and all). A pointwise `water(at)`: basins with a level from a coarse field, a calm water quad per tile; rivers later along the valley `course` field. | Basin level in `land.rs`; flat water per tile in `stream.rs`. | M, L | 13, 16 |
| 18 | **Done** (first pass). **Biomes by latitude and moisture.** `Land::climate`: mean warmth by latitude moves the snow and tree lines; dryness from the belts either side of the tropics, a continent's interior, the rain shadow downwind of a mountain belt (trades, westerlies, polar easterlies) and 400 km patches. `terrain::cover` gives desert, tundra and marsh their share of what sand, snow and rock leave; they ride in the tile's tangent. Each planet sets `equator`, `poles`, `rain`, `life`: a Mars is `rain: 0, life: 0`. Left: per-planet tints and layers (a red desert), wetlands along rivers (17). | M | 13, 6 |
| 19 | **Done** (each layer gives way to its last mip, flat, from 2 to 4 km). **Macro colour far off.** Past a few km, shade from per-biome flat colour and normal instead of tiled samples: no repeat, cheaper far fragments. | Fade to `tints` × mean layer colour by view distance in the layer loop. | S | — |
| 20 | **Morph normals and weights too.** Only height slides; a tile's normal and biome weights still change at the swap. Carry the parent's in the vertex and blend them the same way. | A second normal and weights attribute, or recompute from the morphed neighbours. | M | — |
| 21 | **Done** (`terrain::ROUND`, a held storage buffer, #278). **Eye uniform off the material.** `bend` rewrites the ground material every 4 m of travel, which re-prepares its bind group each frame in flight. Feed `round` through a small render-world uniform instead. | Measure under 9 first; then an extract-and-write uniform. | S–M | 9 |
| 22 | **Ground for bodies away from the eye.** Only level-0 tiles are solid, and they follow the eye; ships, drones and dropped things elsewhere fall through. A collider ring keyed to bodies, or a heightfield query from `height()`. | Heightfield query for `RigidBody::Dynamic` far from the eye. | M | 12 |
| 23 | **Done** (sunk by slope, up to 4 m). **Trees on the ground drawn.** Trees stand on the true height while the ground at 200–900 m is drawn coarser; on slopes they float or sink by metres. Sink by slope × the level's step, or sample the drawn grid. | Slope-scaled sink in `scatter::build`. | S | — |
| 24 | **Done** (`stream::dropped` pads each tile's bounds by the drop at its far corner). **Horizon tiles' bounds.** Bounds come from the unbent mesh; past ~70 km of travel far edge tiles can be culled early from altitude. | Pad far tiles' `Aabb` by the drop at their far corner. | S | — |
| 25 | **Navigation on open land.** NPCs route across generated country around cliffs, water and steep slopes. | Off-thread slope-cost grid per 128 m cell, A* in `people/nav.rs`. | M–L | 12, 17 |
| 26 | **Step 5, deepened: GPU far tiles and the air-to-space handoff.** The WGSL port of the height function, tested against `land.rs` at a thousand points, builds tiles of level 4 and up in a compute pass and shapes the space ball, so orbit matches the ground with no pop at `SPACE_AT`. | The parity test. | L | 9, 13 |
| 27 | **Done** (first pass: Ochre's dry land under `space::land_on`; home's things stowed with `Disabled` while away and brought back on return; Earth's sky and the island map still show on Ochre). **A second planet and the way to it.** One `Globe` + `Land` each, chosen by which ball the ship enters; tiles and scatter cleared on the switch. | After 13 and step 6. | L | 13, 6, 18, 26 |

Also done: **ship downwash.** A ship flown below 30 m over the sea presses
a dish into it under its belly jets, rings it with foam and throws spray,
and its mains cut a streak aft; fed to the ripple grid, so it spreads and
turns off the shore (`ocean::downwash`).

Still standing from the first plan: **5** (map and space ball read the land;
deepened by 11 and 26), **6** (a planet as a data row: `schemas/proto`
message and a mapdb row per planet, replacing `land::STARTER`), **7**
(continent coasts; now area 10), **8** (floating origin before flights go
past ~50 km; f32 noise starts to band out there too; planned in
[its own plan](../rentearth-floating-origin/README.md),
#267).

Rejected: **runtime erosion** (flow needs neighbours, so it cannot be one
pointwise function; derivative-damped fBm in `land.rs` can carve gullies if
slopes look uniform), **horizon and atmosphere blending** (`sky.rs` already
runs Bevy's `Atmosphere`; the real seam is the ground-to-ball handoff, 26).

## Measured

Tiles of 8,192 triangles, built at ~0.8 ms each on one thread (release, M4):

| Eye | Wanted | Drawn | Built on one thread |
| --- | ------ | ----- | ------------------- |
| home, 2 m up | 252 | 159 | 188 ms |
| on the continent, 30 m up | 282 | 276 | 222 ms |
| Cirrus, 3.5 km up | 150 | 114 | 80 ms |

Measured before steps 2b–4 widened the reach and added uplands and scatter;
area 9 re-measures them, with frames, on a quiet machine.

Since then, a tile is 9,216 triangles with its skirts, and the title's view
of home draws up to 293 of them: 2.70 M, past the 2.5 M budget before
anything else is drawn (`terrain::Load` in the costs log, 2026-12-15).

## Known limits

- The seabed between the island and the continent is shallow, and its shelf
  bars show through the water as sandbars.
- Far ranges are drawn 128–256 m a vertex: faceted silhouettes.
- Inland basins below sea level fill with the sea (area 17).
- Trees and boulders are placeholders until real models come.
- On Ochre, a thin band of red, magenta and blue arcs lies along the
  horizon a few metres up (`ochre_weather`'s `calm` shot). It is not the sky
  tables (no change at a sky-view LUT of 800×800, 64 samples), the aerial
  view's reach (none at 200 km), the clouds (`RENTEARTH_CLOUDS=0`) or the
  cell borders (off on unmapped planets); its arcs follow the far ground's
  rings.
