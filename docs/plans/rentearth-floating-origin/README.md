---
audited: 2026-12-01
status: partial
issues: [267, 172]
---

# RentEarth — The Whole Planet, Flown and Landed On

Tracked in #267, which
carries the same steps as a checklist and links back here. This is
[the planets plan](../rentearth-planets/README.md)'s step 8
(#172).

**This plan is deleted when #267 closes.** Step 10 removes this folder in the
commit that says `Closes #267`, so the plan and the issue end together.

## Where things stand

- **The wall is gone.** Below `SPACE_AT` (20 km) nothing clamps x and z. Out
  of the air the fighter flies over the whole globe in f64 (`ship.rs:940-976`)
  and comes down in place only within `COMES_DOWN_NEAR` (8 km) of the world's
  origin (`ship.rs:99`, `ship.rs:959-964`). Past that it is held at the top
  of the air while `LayUnder` lays the world under it (`ship.rs:965-975`,
  `anchor.rs:267`).
- **Why 50 km.** The world is a flat tangent plane at home in f32 metres
  (`Globe::frame`, `planet.rs:24-38`, `Globe::out`/`back`/`laid`,
  `planet.rs:61-99`). At 50 km an f32 step is ~4 mm, enough to jitter a ship,
  skinned figures and shadow cascades; past that the tangent plane also
  bends away from the sphere (≈200 m drop at 50 km).
- **The ground is already planet-wide in principle.** `Land::height` reads
  a point on the sphere in f64 (`terrain/land.rs:45`). Only the way the
  world's flat x/z reaches it is home-bound: `terrain::height(x, z)`
  (`terrain/mod.rs:438`), called from about thirty files, and the stream's
  `REACH` of 60 km (`terrain/mod.rs:31`).
- **Cost today.** Tiles are 8,192 triangles built off-thread in ~0.8 ms each
  and swapped as a whole set (`terrain/stream.rs`); six uploads a frame
  (`UPLOADS`). Rebuilding a tile is cheaper than reading one from disk.
- **Home-bound pictures.** The shore field is measured once over the island
  (`terrain/shore.rs:48`); the map bakes ±320 m and ±40 km about home
  (`map.rs:39-43`); `solid.rs:252` bounds colliders by `REACH`.
- **Clouds are not spawned.** One raymarched layer on a dome that follows
  the eye, sampled in world x/z less the wind's drift (`clouds.rs:342-343`,
  `clouds.rs:453-476`, `clouds.wesl:62`). A re-anchor that moves the world
  under them would make the whole sky jump. Where today's pop comes from is
  not yet known: the space handover (`clouds.rs:448`), the weather's turn
  (`HOLDS`/`TURNS`, `clouds.rs:243-244`) or the detail cut by distance
  (`clouds.wesl:48`).

## Options

1. **Re-anchor the tangent frame (chosen).** Keep the world flat and f32 about
   the eye; when the eye is a few km from the anchor, pick the cell under it
   as the new anchor and carry every entity through `out` then `back` of the
   new frame (a turn as well as a shift). Every reader of `Globe` and
   `terrain::height` follows for free once they read the anchor. Cost is one
   pass over transforms, a few times a minute at flight speed.
2. **Shift only (no turn).** Simpler, but the plane still bends away from the
   sphere: 200 m off at 50 km. Rejected.
3. **Render-relative in f64 everywhere.** Big-world precision in bevy
   transforms is not available; would mean forking transform propagation.
   Rejected.
4. **Keep built tiles on disk.** Rejected for the ground (rebuilding is
   cheaper than reading back; the plan's principle is that nothing of the
   ground is stored). Kept for one thing: a coarse whole-planet map, step 9,
   which is costly to make and read whole.

## Progress

- **Built, always on** (no flag): `anchor.rs` (shift by
  whole 64 m steps past 4 km, lay again past 60 km, `Carried` with generic
  `carry::<T>` / `carry_resource::<T>`, `Patterned` materials, `Shown<K>`
  for plane-keyed draws, `LayUnder` for coming down out of the air); the
  ground as a function of the plane in f64; tiles and scatter keyed on the
  plane; the city, crowd, camera, feet, beasts, launch rig, nav and the
  sea's ripple square carried; the sea, ground, grass and clouds read their
  patterns at `p + origin`.
- **Review (13 findings) resolved**, each with a test where it can have one
  (`anchor::test_app` runs a moved world on one thread so `planet::now`
  agrees). Trees stand on a grid laid on home's plane, so a plane laid again
  finds the same ones; the HUD reads metres from home.
- **Patterns never jump:** the open sea's 48 waves take their phase from the
  world's origin in f64 on the CPU; every other pattern (noise, textures,
  foam, grass, gusts) repeats exactly on `planet::TILE` (4,096 m) and is
  told the origin within it; the shore's are read on home's plane. A plane
  laid again carries the old one's axes over, so nothing turns.
- **Map, whole planet** (step 9, in part): `world/relief.rs` bakes all the
  land once off-thread (4096×2048) and, once the map is near and still,
  2048² about where it looks. Not yet kept on disk nor on the ball from space.
- **Left:** step 1's numbers from a flight soak; step 9's disk copy and ball.

## Work list

| # | Step | Size | Needs |
| - | ---- | ---- | ----- |
| 1 | **Measure first.** `RENTEARTH_BENCH` at home, 40 km out, and over sea at flight speed; tiles built a second and frames over budget while flying. | S | — |
| 2 | **One anchor.** An `Anchor` resource (cell + f64 offset) that `Globe` takes its frame from; `terrain::height(x, z)` and every reader go through it. No change at home. | M | — |
| 3 | **Re-anchor.** Past ~4 km from the anchor, between frames: new frame at the eye's cell, every placed entity carried through `out`/`back`, avian positions and velocities included, the camera's orbit too. | M | 2 |
| 4 | **Tiles keyed on the planet.** Stream keys by global cell and offset, so tiles built before a re-anchor are kept and moved, not rebuilt. | M | 3 |
| 5 | **Build ahead.** Tiles along the ship's velocity queued before it arrives; an in-memory LRU of built meshes so turning back builds nothing. | S–M | 4 |
| 6 | **Clouds keep their place.** The anchor's offset fed to the cloud shader with the drift, so a re-anchor moves nothing in the sky. Diagnose today's pop from a recording and fix its cause. | S | 3 |
| 7 | **Shore, map, sea and crowd follow.** Shore field, map pictures, ocean grids, `solid.rs` bounds and crowd/nav measured about the anchor, not home. Hand-made places (island, Cirrus) placed by their global spot. | M | 3 |
| 8 | **Lift the wall.** No clamp below the air; past `COMES_DOWN_NEAR` the held-at-the-top branch hands off to `LayUnder`, so landing works anywhere. | S | 4–7 |
| 9 | **A coarse planet, kept.** Whole-planet height and colour baked once per planet off-thread, kept on disk (IndexedDB on the web), for the map and the ball from space. Optional. | M | 8; shares #182 step 5 |
| 10 | **Close out.** Re-measure against step 1; delete this folder and mark #172 step 8 done in one commit that says `Closes #267`. | S | 8 |

## Open questions

- Re-anchor distance: 4 km keeps f32 steps under 0.5 mm; check against the
  cost of carrying the crowd and props at flight speed (step 1 numbers).
- Online: rentearth has no networking today, so the anchor is the client's
  alone. Decided for when it comes: places on the wire are global (cell +
  f64 offset, or `Globe::out`'s f64 point), never anchored f32, so a server
  needs no anchor and each client keeps its own.
- Is the cloud pop one of the three suspects, or tile/LOD pop seen through
  cloud gaps? Needs a screen recording before step 6.
