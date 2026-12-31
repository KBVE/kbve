---
audited: 2026-11-26
status: in-progress
issues: [182, 172]
---

# RentEarth — The Planet, the Sun and the Bodies to Come

Tracked in #182, which
carries the same steps as a checklist and links back here. Builds on
[the planets plan](../rentearth-planets/README.md)
(#172); its steps are
named "planets N".

Draws the first planet from space as the place it is on the ground, gives the
Sun a shader of its own, and makes every body of the replica system a data
row, so a second planet or a moon is a row and not new code.

## What is drawn today

- **The ball.** Above `SPACE_AT` (20 km, `space.rs:18`) the planet is one
  `ico(72)` sphere with a flat `StandardMaterial`, base colour
  `(0.04, 0.16, 0.24)`, casting and taking no shadows (`space.rs:141-153`).
  It is moved round the ship rather than the ship round it, drawn no
  further off than `FAR` = 500 km and scaled down to keep its angular size
  (`space.rs:22`, `space.rs:233-243`). Over it lie gizmo lines: 12-sector
  borders and a ring round home (`space.rs:155-178`, `space.rs:245-253`).
  The streamed ground, scatter, sea and cell borders are hidden out of the
  air (`terrain/stream.rs:186`, `terrain/scatter.rs:83`,
  `ocean/mod.rs:303-314`, `planet.rs:188`, `space.rs:89-114`). Nothing of
  `Land` (`terrain/land.rs:45`) reaches the ball.
- **Its air.** The one `Atmosphere` (`sky.rs:184-191`) is moved onto the
  ball and scaled with it, and switched to raymarching out of the air
  (`sky.rs:222-242`). That already gives a limb and a lit rim.
- **The Sun.** It is bevy's `SunDisk::EARTH` drawn by the atmosphere
  (`sky.rs:202`), with `Bloom::NATURAL` on the eye (`sky.rs:256`). Its
  light is the one `DirectionalLight` (`sky.rs:192-206`), placed from
  `Day::sun()` on a fixed arc in home's sky (`sky.rs:91-93`, `sky.rs:280-284`).
  Below `HANDOVER` the lamp becomes the moon's and the disk is put out
  (`sky.rs:299-303`, `sky.rs:321-358`). Exposure follows home's hour
  (`sky.rs:366-371`). Both hold out of the air too, so from orbit while home
  has night the ball is lit by moonlight and no Sun is drawn.
- **The Moon.** A disk with phases on the cloud dome (`clouds.wesl:246-269`),
  placed by `Day::moon()` with a seven-day month (`sky.rs:86`, `sky.rs:98-100`).
  Out of the air the dome draws stars alone (`clouds.wesl:275-281`,
  `clouds.rs:469-475`), so from space there is no Moon.
- **The data.** A planet is `planet::RADIUS` and `land::STARTER` in code
  (`planet.rs:16`, `terrain/land.rs:30`). No proto or `docs/mapdb` row holds
  a planet, star or moon; planets 6 and 13 move them to data.

## Done since

- **One shader for every planet** (step 5 in part, 12 in part). `globe.wesl`
  draws a body from its `Surface` (seas or none, land from the map's picture
  or from noise, craters, rifts, ice caps, cloud or dust, air and dusk
  colours); bodies are `space::Bodies`, home first. The cube-map bake and
  rows (step 2) are still to come; the surfaces are code until then.
- **Bodies as data** (step 2, but for `Land`). `kbve.map.v1.Body` rows under
  `docs/mapdb/bodies/` for the Sun, home, Ochre and the Moon carry each one's
  size, pull, place or orbit, spin, look and light; `space::Bodies`, the
  Moon's orbit, the day's length and the sunlight are read from them. A
  planet's `Land` and the `Globe`'s radius stay code until planets 6 moves
  `Land` to its row.
- **Ochre**, a dry world 400,000 km off for mining: drawn from out of the
  air, gearing counts clearance from the nearest planet, and a ship is held
  at the top of its air. No ground to land on yet (planets 27).

## Principles

- **One function, every reader.** The ball's land, sea and colour come from
  `Land::height` and the ground's biome colours, baked, not painted. What is
  seen from orbit is the ground below.
- **A body is a row.** Star, planet and moon are one `Body` message with an
  orbit, a spin, a size and a look. A new body is a row in
  `docs/mapdb/bodies/`; its shader is chosen by its surface kind.
- **One sun, one light.** The Sun's place is the `DirectionalLight`'s
  direction. Nothing else lights the world.
- **Placed in f64, drawn squeezed.** Bodies are placed in metres in f64 and
  drawn at a squeezed distance with their angular size kept, as the ball is
  today. Real sizes and distances stay in the rows.
- **Bakes off the frame thread.** Cube maps of a planet are baked on the
  compute pool, coarse first, and swapped in whole. Every frame stays under
  8.3 ms on the M4, out of the air as on the ground.

## Steps

Ordered by what unblocks the most. Sizes S/M/L.

| # | Step | First change | Size | Needs |
| - | ---- | ------------ | ---- | ----- |
| 1 | **Measure the view from orbit.** No frame out of the air has been timed. Shots from saves aboard over home (`world.json` `place`) at 20, 400 and 36,000 km in `RENTEARTH_BENCH` at 4K, with the raymarched atmosphere's cost taken on its own (`AtmosphereMode::Raymarched` against none). Every step below reports against it. | A space route beside the continent route of planets 9. | S | — |
| 2 | **Bodies as data.** `schemas/proto/kbve/map/v1/body.proto`: `Body { ref, name, kind (star, planet, moon), parent_ref, radius_m, orbit { semi_major_m, period_days, inclination_deg, phase }, spin { day_seconds, tilt_deg }, surface (oneof land, bands, rock), atmosphere, clouds, light (stars: lux at 1 AU, colour) }`; `land` carries `Land`'s fields. `MapRegistry.bodies = 15`; rows filed under `docs/mapdb/bodies/` with `type: "body"`, read as factions are under `factions/`. Rows for the Sun, the first planet and the Moon, at their real sizes and distances. The game reads `Globe`'s radius and `Land` from the home row. This lands planets 6. | The message, regenerated into `kbve-proto` and `packages/proto-zod`, and the registry's reader with a test that the three rows decode. | M | planets 13 |
| 3 | **The system's clock.** A `System` resource places every body in f64 from its orbit and spin at the game's time (`DAY_SECONDS`, `MONTH` scale every period alike). `Day::sun()` and `Day::moon()` are answered from it, and a test holds them to today's arcs at every hour and month, so the sky on the ground does not change. | `System::place(ref, time) -> DVec3` and the parity test. | S–M | 2 |
| 4 | **Far bodies drawn one way.** `space::draw`'s `scale = FAR / distance` becomes one squeeze shared by every body: a distance kept monotonic so a moon behind the planet stays behind it, angular size kept. The ball's `Ball { centre, scale }` is its first user; the `Atmosphere` follows the home body's. | `fn drawn(from_eye: DVec3, radius: f64) -> (Vec3, f32)` with an ordering test. | S | 3 |
| 5 | **The planet's ball shader.** `body.wesl` on the ball in place of the `StandardMaterial`. Two cube maps baked off-thread from the home row's `Land`: colour (the ground's macro colour per biome, planets 19, by the biome weights at that point) with a sea mask in alpha, and a normal from the height's slope. 256² a face first (~0.1 s), then 1024² (~1.5 s of one thread at the tile builds' rate per height, spread over the pool). The sea gets a sun glint by the mask; the night side falls to black past a terminator that the atmosphere reddens; the gizmo lines become a toggle. | A sphere-point `biome_at(DVec3)` beside `Land::height` (`biome()` takes the home cell's flat x and z, `terrain/mod.rs:538`), then the bake and the material. | M | 1, 2; planets 19 for colour parity |
| 6 | **The Sun's shader.** The Sun as a body: a camera-facing quad at its squeezed place, `sun.wesl` drawing a disk with limb darkening (`I(μ) = 1 − u(1 − μ)`, the limb redder), faint granulation, and a glare and corona falling off with angle, all in HDR so the eye's bloom does the rest. How much of the disk is seen is worked out on the CPU from the bodies' spheres, so the glare fades as the planet's limb covers it. In the air bevy's `SunDisk` stays, since the atmosphere colours it at dusk; out of the air its intensity goes to nought and the body draws. | `sun.wesl` and the covered-share function. | S–M | 3, 4 |
| 7 | **The light out of the air.** Out of the air the lamp is always the Sun's at full strength from the Sun's body: no moon handover (`sky.rs:299-358`), no cloud shade, exposure held at day's. Dimmed by step 6's covered share, so a ship in the planet's shadow is dark but for a faint planet-shine ambient. | A branch in `sky::place` on `Space::at`. | S | 6 |
| 8 | **Clouds on the ball.** A planet-scale coverage field (3D noise on the sphere, drifting slowly) read by `body.wesl` as a shell a few km over the ball: white where lit, its shadow offset along the Sun's way on the ground below, its edge lit at the terminator. The weather felt at home stays `clouds.rs`'s own for now. | Coverage in the colour bake's spare channel, or a small cube of its own. | M | 5 |
| 9 | **Continents seen from orbit.** `Land`'s broadest field is 40 km (`terrain/land.rs:32`); a 1024² face is ~10 km a texel, so from orbit the planet reads as fine speckle, not continents. A planet-scale field over it (thousands of km), at its land value over home's cell and its neighbours so the ground already built does not move. | A `continents` span on the row, tested to leave `height` unchanged within 60 km of home. | M | planets 13 |
| 10 | **The Moon as a body.** Drawn from space by `body.wesl` with the rock surface (craters from a cell noise, maria from the dome's noise, no air). On the ground the dome's `moon_disk` reads the Moon's place from the system instead of `Day::moon()`. | The Moon's row read by step 4's squeeze; the rock branch in `body.wesl`. | S–M | 3, 5 |
| 11 | **The other planets in the sky.** Rows for Mercury to Neptune. Seen as points (under ~3 px) with brightness by phase and distance, in the dome's night sky on the ground and from space; as disks when nearer. | A small array of bright points for `clouds.wesl`'s `night_sky`. | S | 2, 3 |
| 12 | **Other kinds of surface.** `surface: bands` (gas giants: latitude bands from a few colours and turbulence), rings (an annulus with the planet's shadow on it), and an analytic atmosphere rim in `body.wesl` for any body but the home one, which keeps bevy's. | The bands branch, shown on a test row. | M | 5 |
| 13 | **No pop at `SPACE_AT`.** The ball drawn from `BACK_AT` under the ground, so at the switch only the near ground goes and the ball's same-coloured ground is under it; near the point below the ship the ball is shaped and shaded by the WGSL height function rather than the cube, so its relief matches the tiles. | The ball shown under the ground between `BACK_AT` and `SPACE_AT`. | L | 5; planets 26 |

## Spin and the frames (added 2026-12-14)

Today the home planet is the world's fixed frame: the Sun is turned round it
on an arc (`sky::on_the_arc`), and a ship out of the air hovers in that same
turning frame, so from orbit the ground never moves under it and the clouds
creep at wind speed (10-20 m/s: a kilometre a minute on a 6,371 km ball).
The planet is to turn under the ship from orbit, the clouds with it, with no
seam anywhere between the ground and space.

- **The planet spins; the Sun stands.** In the system's frame (step 3) the
  Sun is fixed and home turns once a day, `DAY_SECONDS` (20 minutes). Seen
  from orbit that is 0.3° a second: calm, and the terminator stays where the
  Sun puts it. The 33 km/s the equator would carry is never felt, because of
  the next point.
- **The frame eases from the planet's to the system's with height.** A
  ship's frame turns at `spin × held(h)`: `held` is 1 in the air and falls to
  0 well out of it (from `SPACE_AT`, 20 km, to some thousands of km, to be
  tuned by eye). A ship at rest in its frame is at rest over the ground low
  down and at rest among the stars high up; between, the planet seems to
  turn faster the higher it climbs. Nothing is handed over at a height, so
  nothing jumps: no velocity is converted at a line, only a frame's turn
  eased. Not Kepler; the game's flight is not orbital either.
- **Everything else is placed in the frame it belongs to.** Clouds, the
  ground's ball and a station anchored over home turn with the planet;
  Ochre, the Moon and the Sun are fixed or orbit in the system's frame. From
  the ground, Ochre now rises and sets with the day, as a real planet would.
- **The hand-over to a station or a pad is one rule too.** The station jerk
  (#344's sibling: drive cut from ~5.8 km/s to nought at 5.6 km, its frame
  swapped in the same frame) is eased the same way: a course slows to the
  docking speed before the docking zone, and the station's local frame is
  entered with the ship's velocity carried into it.

| # | Step | First change | Size | Needs |
| - | ---- | ------------ | ---- | ----- |
| F1 | **The system's clock with the spin.** Step 3, with home's spin in it: `System::place(body, t)` in the system's frame, and `Spin::at(t)` turning home's axes into it. `Day::sun()` and `Day::moon()` are read back through the spin, and a parity test holds them to today's arcs at every hour and month. | `System`, `Spin` and the parity test, constants first; rows (step 2) after. | S-M | - |
| F2 | **The eased frame.** `held(h)` and the ship's frame turn from it; `Space::at` kept in the ship's frame, so flight code is unchanged. Tests: a ship at rest stays at rest over the ground at 1 km and among the stars at 20,000 km; climbing or falling through every height moves it by no more than its own speed a frame. | `fn held(up: f64) -> f64` and the frame's angle integrated per frame. | M | F1 |
| F3 | **Drawn in it.** The ball, its clouds (the cloud map is in home's axes already) and its air are turned by the frame's lag on the planet; the backdrop's stars, the Sun's lamp and disk by the frame's own turn. A shot sequence from 400 km shows the ground and clouds moving under a still ship; the bench from step 1 against today. | One rotation applied in `space::draw` and the backdrop. | M | F2 |
| F4 | **Courses, the station and Ochre in their frames.** A course aims where its mark will be; the station anchored over home turns with it; a course to the station slows to docking speed before the zone, and the zone's frame is entered with the velocity carried (the station jerk). `station_approach` plays with no frame where the ship moves more than its speed. | `nearest_ahead` and `Bearing::lies` through `System`; the docking slow-down. | M | F2 |
| F5 | **The Moon placed and drawn.** Step 10 on F1: the Moon orbits home in the system's frame at `MONTH`; its phase is its geometry, not a count; the dome draws it where the system puts it, and the moonlight comes from there. | The Moon's place from `System`, the dome's `moon_disk` read from it. | S-M | F1, F3 |
| F6 | **The cloud map changes, not only slides.** From orbit the cover is seen to form and break over minutes: the map's lows wander and are rebaked off the frame thread in parts, blended between bakes. | A second map and a blend weight; lows moved by the clock. | M | F3 |

Planets 27 (a second planet and the way to it) is a row for steps 2–5 to
draw and a `Globe` + `Land` for the ground. Getting the ship there is its
own; nothing here moves the ship off the home planet.

## Data shape

One message for every body, so steps 10–12 add rows and shader branches,
not types:

- **Where it is**: `parent_ref` and `orbit` (a circular orbit is enough for
  a replica at game time; eccentricity can be a field later). The Sun has no
  parent and stands at the origin.
- **How it turns**: `spin`. The home planet's spin is what `Day` is; its
  tilt is nought today (`sky::TILT` is home's latitude, 35°), and a tilt
  would bring seasons.
- **What it looks like**: `surface` (one of `land` with `Land`'s numbers,
  `bands` with colours, `rock` with albedo and crater density),
  `atmosphere` (height and a colour, or bevy's earth preset for the home
  planet), `clouds` (cover and scale), `rings` (inner, outer, colour).
- **What it gives off**: `light`, stars only: illuminance at 1 AU and
  colour.

## Known limits

- The real Sun is 0.53° across (`SunDisk::EARTH`): ~10 px at 1080p. Limb
  darkening and granulation are seen only zoomed in; the glare is what
  reads.
- The other planets are points from the home planet at any real distance.
  They are disks only from a ship flown near them (planets 27).
- Colour, normal and cloud cubes at 1024² a face are ~37 MB of VRAM with
  mips. Bodies other than home bake at 256² or 512².
- Clouds seen from orbit and the weather felt at home are two things until
  `clouds.rs` reads its cover from step 8's field.
- One bevy `Atmosphere`: only the home planet has the scattered sky; other
  bodies get a cheaper analytic rim (step 12).
- City lights on the night side wait on places across the planet; today
  there is one island and Cirrus.
