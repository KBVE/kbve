---
audited: 2026-12-08
status: in-progress
issues: [315]
---

# RentEarth — One Cloud, Ground to Orbit

Tracked in #315, which
carries the same steps as a checklist.

The clouds seen from orbit and the clouds flown through are two systems that
know nothing of each other. On a descent from space both are drawn at once
between 18 and 10 km (play test `descent`, film at 00:37–00:39). This plan
makes them one field, read by every view, and brings its cost under 2 ms of
the 8.3 ms frame on the M4.

## Audit (2026-12-08)

| Where | What it does | Problem |
| ----- | ------------ | ------- |
| `world/clouds.wesl` | HZD-style march of a cumulus shell, 34 steps × 5 toward the light, three noise reads a step, on a 900 m dome round the eye, full resolution | ~200 texture reads a pixel at 1440p; light re-marched every step; no reuse between frames |
| `world/clouds.wesl` `weather_at` | Cover and kind from the 3D noise at 31 km, biased by the cycled preset (`clouds::Weather`) | Its own weather: shares nothing with what the globe paints |
| `world/globe.wesl` `cloud` | Latitude belts, wound storms, three 4-octave fbm, per pixel, evaluated twice (cloud shadow) | A second, unrelated weather; costly per pixel; flat from every distance |
| `world/space.rs` `FADES_FROM` | 10–18 km: the ball is laid over the ground, hazed, while the dome still draws its layer | Two cloud patterns at once: the dual cloud |
| `world/clouds.wesl` `WORLD` | 6 360 000 m | `planet::RADIUS` is 6 371 000 m |
| `world/clouds.wesl` haze | Far cloud mixed to its own `air` colour | Not the sky's: bevy's atmosphere (Hillaire 2020) draws the sky, and its transmittance LUT is bound to materials under `ATMOSPHERE` |

Cost not yet measured: the play runs sit on the 60 Hz pacing. Measure by the
bench recipe (optimized, `RENTEARTH_VSYNC=0`, 120 Hz screen, mains) before
and after each step.

## Principles

- **One weather, every reader.** Coverage, kind and rain over the planet come
  from one map; the march, the globe, cloud shadows and rain read it.
- **The far field is derived, not painted.** What the globe draws of cloud is
  the march's density integrated down each column, so it cannot disagree.
- **Cost bounded by the view.** Coarse trace, amortised over frames, with
  detail only near the eye.
- **Metal and WebGPU alike.** Compute and fragment only; no hardware rays, no
  subgroups; history textures ping-ponged.

## Steps

| Step | What | Done when |
| ---- | ---- | --------- |
| 1 | **Weather cube map.** Done 2026-12-08: `world/cloud_map.rs` bakes home's and Ochre's cube (6 × 512², RGBA8: cover, kind, rain, storm) once off the frame thread from the belts and wound storms that were `globe.wesl`'s; `cloud_map.wesl` is the one lookup. The wind's unwrapped carry turns the map for both readers. The weather of the hour (`Held`) holds within 30 km of the player and is gone by 90 km. The ball leaves its own cloud out within the near layer's reach (55–85 km), a first cut of step 3's handover. Live re-baking waits for weather that changes over the map. | Orbit and the layer read one map; at 30 km one cloud is drawn |
| 2 | **Planet shell, not a dome.** Done 2026-12-08: the layer is met as two spheres about the planet's middle (`clouds.wesl` `meets`), the quadratic's constant formed from heights and the cancelling root taken by Vieta's, so f32 holds at 6 371 km; the middle comes from `cloud_map::centre`, moved by where the eye truly stands out of the air. One radius, the planet's. The dome stays as the canvas until step 4. | The layer is drawn from under, in, over and out of the air by one path |
| 3 | **Column map.** Done 2026-12-08, as a table rather than a map: the layer's noise is the same everywhere, so what it shows from above depends on cover and kind alone. `cloud_map::seen` works a 16×16 table off the layer's own density (`clouds::Shape::column`): the share of ground hidden, the light stopped there, and the level the ball's fine noise must pass to hide as much. The ball draws cloud and cloud shadow from it; the map's cover was raised to hide about two thirds of home from above. Left for step 4: past the march's 85 km in low flight the horizon still has no cloud. | `descent` film shows one cloud from 29 km to 8.6 km |
| 4 | **March amortised.** Done 2026-12-08 but for the bench: `world/cloud_pass.rs` marches the layer at one pixel of each 4×4 a frame (Bayer order, offscreen 2D pass, `cloud_trace.wesl`) with twice the steps, and `cloud_resolve.wesl` makes the whole picture: the frame before carried to where the layer now stands (its entry distance, the layer's own carry by wind and re-laying added), held within the marched neighbourhood, the smooth upsample where it was far out. The dome lays it over the eye's picture under the stars. Rays are built from the eye's turn alone: the eye less a near-plane point had quantised them into 300 m blocks seen from above. `RENTEARTH_CLOUDS=full` marches every pixel for comparison. Clear air is crossed coarse: the march steps twice the stride by the bulk alone, goes back a stride on a hit and marches fine until four steps find nothing, and passes whole weather readings with no cover nor storm at either end. Left: bench on mains; slight smear inside the layer on a fast sink. | Clouds ≤ 2 ms on the bench at 1440p |
| 5 | **Light.** Shadows done 2026-12-08: a fourth offscreen pass marches a 512² Beer shadow map across the light, 20 km to a side about the eye and held to whole texels (`cloud_march::shadow_of`, sharing the march's material by a sheet whose texture coordinates are below nought). The dome draws over everything (depth compare Always, sorted first of what lets light through) and darkens each drawn point, and the sea's face met as the planet's sphere, by what the layer lets through there; the eye-wide `Shade` dimming of the sun is gone. The lighting figures moved into one buffer (`Shone`) so the march's material is made once. Left: cone samples toward the sun plus one long, and column transmittance past 20 km. Near: a few cone samples toward the sun plus one long. Far: a cloud shadow map (Beer shadow map, Frostbite 2016) over the eye's region, and column transmittance beyond. Ground and sea read the same for cloud shadows. | Shadows on land and sea move with the cloud overhead |
| 6 | **Into the atmosphere.** First cut done 2026-12-08: each march sample is lit by the lamp's light as it is out of the air (`Shone::bare`), reddened and dimmed by the sun's elevation over that sample's own horizon, the horizon dipped by its height (√(2h/R)): far cloud round the planet and high tops keep a red sun after the ground has lost it, and the planet's shadow falls by the same term (`cloud_map::through_air`, the shader's `clouds::lit`). Far haze glows toward the sun. The globe lights its cloud tops a little past the terminator, reddened there. Left: composite inside bevy's atmosphere LUTs rather than the sky buffer's colour. Each sample lit by the sun's transmittance through the air at its height (terminator reds), the planet's shadow tested, cloud composited inside bevy's sky with in-scatter in front. Bevy's atmosphere assumes +Y up at the eye; check before relying on its aerial perspective near orbit. | Sunset tops from orbit; distant cloud takes the sky's colour |
| 7 | **Storms.** First cut done 2026-12-08: the weather lookup carries wetness from the map's rain and storm channels, and near the player from the held weather (`OVERHEAD[8]`). Wet cloud has dark bases; a storm forces towers and spreads their tops into anvils; lightning lights storm cells from inside, a flash long and soft enough for the sixteenth-a-frame march to follow; rain falls in shafts over the last 9 km before a line of sight from under the layer reaches it. Left: tune shafts and anvils against `ochre_weather` and a home storm seen from orbit, and a flash that lights the ground. Rain channel darkens bases and drives rain shafts under them; lightning a short glow inside dense cloud; anvils by kind. | `ochre_weather` and a home storm read as storms from orbit and under |
| 7b | **One planet, ground to orbit.** Done 2026-12-09: no ball laid over the ground in the air. `terrain::far` draws the ground past the streamed tiles to the horizon (tiles on a cube pressed onto the sphere, finer toward the eye, the same `Land` heights and biome rules, each layer's texture averaged), placed as the planet truly lies about the eye; out of the air it stays to 6000 km, the ball laying only its cloud over it to 3000 km and the whole of itself back by 6000; ball, air and tiles stand at one scale out to there (`space::FAR`), so bevy's aerial perspective hazes the tiles truly. Past their quads the tiles are finished per pixel (`far.wesl`): ridged relief to three pixels, broken tone, coasts ragged by the height over the sea, and the sea as water with its glint; their colours are each layer as seen from high (`FROM_AFAR`), not the ground texture's mean. The ball's cloud is warped and billowed and lit on its sun side; a cloud's shadow seen from high dims the ground rather than blacking it. The layer past the march's reach goes on to the horizon from the weather's share, with the cloud's own cells near the handover; the march is drawn out of the air too (its sheets are `Aloft`), the shape noise read broad as well so a full layer seen from high does not tile. Left: the far sea ring's flat-laid distances against the far tiles' true ones (a few hundred metres at 500 km), cloud shadows past the 160 km map, the marched layer seen from 20 to 100 km up (flat grey puffs). | A descent from orbit shows one planet getting finer, no picture changing under the ship |
| 8 | Optional: hand-made hero clouds (voxel, SDF skip, Nubis Cubed) laid into the field for set pieces. | — |

Each step lands with a filmed `descent` run and a bench before/after.

## Quality defaults

Kept from today and carried through: energy-conserving step integration
(Hillaire 2016), Wrenninge octaves (3), three-lobe Henyey–Greenstein, powder,
sky ambient graded base to top with ground bounce under the base.

## References

- Schneider, *The Real-time Volumetric Cloudscapes of Horizon Zero Dawn*, SIGGRAPH Advances 2015.
- Schneider, *Nubis: Authoring Realtime Volumetric Cloudscapes with the Decima Engine*, Advances 2017; *Nubis, Evolved*, 2022; *Nubis Cubed*, 2023.
- Hillaire, *Physically Based Sky, Atmosphere and Cloud Rendering in Frostbite*, 2016.
- Hillaire, *A Scalable and Production Ready Sky and Atmosphere Rendering Technique*, EGSR 2020.
- Epic, Volumetric Cloud component docs (single shell, ground-to-space, quarter-res trace).
- Bauer, *Creating the Atmospheric World of Red Dead Redemption 2*, Advances 2019.
- Wrenninge et al., *Oz: The Great and Volumetric*, SIGGRAPH 2013 talk.
- Wolfe et al., *Spatiotemporal Blue Noise Masks*, EGSR 2022.
- Code to study: takram `three-geospatial` (MIT; 1/16 TAAU measured 31 → 92 fps on an M3 Max), `bevy-volumetric-clouds` (MIT), `sebh/UnrealEngineSkyAtmosphere` (MIT). Shadertoy is CC BY-NC-SA by default: read, never copy.
