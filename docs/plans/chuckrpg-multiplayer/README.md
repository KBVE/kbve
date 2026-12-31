---
audited: 2026-12-23
status: done
issues: [385]
---

# chuckrpg-multiplayer — three.js client, rust zone server

Tracked in #385.

**Retired.** The game this plan built is gone from the tree: its `game`,
`sim`, `zone` and `client` were removed, and its zone fleet in
`kube/agones/rows-tenants/chuckrpg-beta` is being taken down after them.
The game at `chuckrpg.com/play` is `apps/chuckrpg/game`, planned in
[docs/plans/psx-online](../psx-online/README.md). What follows is the record
of what was built and measured.

ChuckRPG leaves Unreal. The client is three.js in the browser, the world is
simulated by a Rust zone server on rapier, and the first milestone is a full
multiplayer test on one machine.

## Parts

| Path                    | What                                                                           |
| ----------------------- | ------------------------------------------------------------------------------ |
| `apps/chuckrpg/game`    | three.js client; `VisibilityBufferDrawingPipeline` on WebGPU, standard on WebGL2 |
| `apps/chuckrpg/sim`     | ground collider and zone tick; native in the server, wasm in the client        |
| `apps/chuckrpg/zone`    | tokio zone server, fixed 30 Hz tick, WebSocket                                  |
| `crates/simbody3d`      | rapier kinematic character controller, native and wasm from one source          |
| `schemas/proto/kbve/chuckrpg` | the wire: join, input, snapshot                                           |
| `apps/chuckrpg/zone` router | allocates a zone with a seat through Agones and relays the socket          |

All of `apps/chuckrpg` stays one moon project; its parts are subdirectories.

## Decisions

- **Server-authoritative, client-predicted.** The client runs `chuckrpg-sim`
  as wasm for its own player and reconciles to the server's snapshot by
  resetting to it and replaying unacknowledged inputs.
- **Prediction is exact, not approximate.** Characters never collide with each
  other (`QueryFilter::exclude_kinematic`), so a zone holding only the local
  player moves it exactly as the server's crowded zone does. Held by
  `a_solo_zone_predicts_a_crowded_one_exactly`.
- **One heightfield per zone.** Rendering is chunked (≤ 65536 triangles per
  chunk, the visibility buffer's limit); physics is not. A capsule walking the
  seam between two heightfields catches on their edges and stops.
- **Gravity only when airborne.** Grounded, snap-to-ground holds the capsule;
  full gravity on a slope is resolved into a slide that cancels an uphill walk.
  Changed in simbody3d, held by `a_grounded_capsule_walks_up_a_slope`.
- **Height is defined once, in Rust.** `sim::terrain::Ground` is fractal
  value noise built only from f64 additions and multiplications, so the zone
  and the wasm client compute the same bits; the browser asks the wasm for its
  render grid. The zone row's `terrain:` sets it and the welcome carries it.
- **Characters are rentearth's MetaHumans.** `bake/character.mjs` (`moon run
  chuckrpg:game-character`) keeps 15 of rentearth's 100 clips, drops the
  distance-thinned hair cards, resizes textures to 1024 WebP and meshopt-packs
  the rest: Lucky goes from 70 MB to 15.7 MB, 4.5 MB brotli. The output stays
  out of git, as rentearth's does. Skinned meshes draw through the standard
  pipeline; only the map uses the visibility buffer. Offline (`?offline`, or
  no zone answering) the wasm client runs a zone of its own.
- **The sim is a bevy_ecs world.** Standalone `bevy_ecs` (no bevy app),
  single-threaded so a tick is deterministic, in both the zone and the wasm
  client. Players are entities with `Player`, `Body`, `Velocity` and `Intent`;
  physics is the `Physics` resource; `Zone::add_systems` runs more after the
  players move. three.js only draws; there is no JS ECS. bevy_ecs adds 0.4 MB
  to the wasm (618 kB gzip in all) and nothing measurable to the tick.
- **No ROWS.** ROWS was built around Unreal. Sign-in is the site's Supabase
  session, checked by the zone; zones are handed out by Agones allocation.

## Steps

1. **Physics** — done. `chuckrpg-sim`: zone-wide heightfield, join/leave,
   input ordering by `seq`, fixed tick with 4 substeps, snapshot, reset.
2. **Protocol and zone server** — done. `kbve/chuckrpg/v1/zone.proto`:
   ZoneClientMessage (join, input) and ZoneServerMessage (welcome, snapshot).
   `apps/chuckrpg/zone` (`moon run chuckrpg:zone-dev`, `ws://127.0.0.1:7201/ws`)
   owns the hub in one tick task, takes joins and inputs over a channel,
   broadcasts one encoded snapshot a tick, and logs and serves (`/health`)
   mean and max tick time.
3. **Client** — done. `apps/chuckrpg/client` is the sim plus the prost wire
   as wasm (`moon run chuckrpg:game-wasm`), so both ends decode with the same
   code. The game joins `ws://<host>:7201/ws` (`?zone=` overrides, `?offline`
   skips), steps its own player at 30 Hz and sends each input, reconciles on
   every snapshot, and draws others as their own MetaHumans 100 ms behind.
   Two Chrome tabs: 0 corrections, zone tick 0.27 ms mean, 2 ms max. A held
   input steers for `STALE_TICKS` (6) after the last one arrives, so a hidden
   tab stops walking.
4. **Full multiplayer test** — done. `cargo run --release -p chuckrpg-zone
   --example bots -- <count> <seconds>` runs wandering players through the
   browser's predictor against a local zone (M4, release, 20 s each):

   | players | tick mean | tick max | corrected snapshots | worst |
   | ------- | --------- | -------- | ------------------- | ----- |
   | 10      | 1.8 ms    | 6.1 ms   | 0.12%               | 25 cm |
   | 100     | 6.8 ms    | 9.2 ms   | 0.10%               | 25 cm |
   | 200     | 13.1 ms   | 16.8 ms  | 0.10%               | 9 cm  |
   | 300     | 20.0 ms   | 53 ms    | 0.23%               | 28 cm |

   About 65 us a player a tick, so one zone holds about 400 before a 33 ms
   tick runs over. Three fixes got there: simbody3d no longer steps the whole
   pipeline after each character move (that made a tick quadratic), the zone
   queues inputs and applies one a tick (bursty arrival was most of the
   corrections), and the ground's physics grid is 2 m (`PHYSICS_CELL`), since
   a move costs about the triangles under the capsule.
5. **Agones and sign-in** — built, without ROWS. The `rows-chuckrpg-beta`
   fleet runs `chuckrpg-zone` (a part of `docs/project/chuckrpg.mdx`, image job
   `chuckrpg-zone`, fleet and router moved by `chuckrpg-zone-deploy` after a
   bump). `wss://wss.chuckrpg.com/ws` goes to `chuckrpg-zone-router` (same
   image), which asks Agones for a zone with a seat
   (`GameServerAllocation`: an allocated zone whose `players` counter has
   room, else a Ready one, the seat counted at once) and relays the socket to
   that pod. The zone (`zone/src/life.rs`) posts Ready and Health, sets the
   counter to who is really there on change and every 30 s, and shuts down
   after `ZONE_EMPTY_MINUTES` allocated and empty. A join carries the
   player's Supabase access token; the zone verifies it against kong's JWKS
   (`zone/src/account.rs`, jedi's verifier), names the player by their
   handle, and answers anything else with `ZoneRefusal`. The browser, on
   https, takes the site's Supabase session and goes straight to the socket;
   signed out it walks offline. The game is served at `chuckrpg.com/play/`
   from the web image; its MetaHuman comes from the `chuckrpg-character`
   generic package (`game/publish-character.sh`, pinned by
   `game/character.toml`). Over the internet, five bots against the beta
   GameServer: 0.8% of snapshots corrected, 25 cm worst. Still to do: a fleet
   of chuckrpg's own name, and `chuckrpg-prod` is still Unreal.
6. **Zone rows** — ground and crowd done. `docs/mapdb/zones/<ref>.mdx` is a
   `kbve.map.v1.Zone`, baked into `mapdb.binpb` by kbve-registry, which refuses
   a ground that cannot make hills. The zone server loads `ZONE_REF` (default
   `meadow`) from the baked registry: `terrain:` is the ground, the `crowd`
   spawn point its people (`ZONE_CROWD` overrides the count). `ZoneWelcome`
   carries the `TerrainConfig`, and `zone`'s tests hold the meadow row equal to
   `Ground::default()`, which offline play uses. Each `resource` or `object`
   spawn point strews that many of its object (`scatter`, from the ground's
   seed, clear of where players arrive), sized by the object row's
   `collision_radius` and `collision_height`; kbve-registry refuses one that
   names an unsized object. The zone and a predicting client stand the same
   cylinders in rapier, and `ZoneWelcome.props` tells the client where. The
   game draws stand-ins from each collider (`game/src/props.ts`). Still to do:
   baked art for props and buildings, as meshopt glb chunks.

7. **Crowds** — done but for far members and hair. `game/src/crowd.ts`, after
   three.js's open
   [`webgpu_compute_army`](https://github.com/mrdoob/three.js/pull/35954) (MIT):
   Lucky's walk baked to bone matrices (body and head only, 168 bones, 30 a
   second), three meshopt-simplified levels (30%, 10%, 3% of 20k triangles),
   and compute passes that move every member over a baked height grid, cull
   them and file each under a level for indirect draws. `?crowd=N` turns it
   on. M4, in the worker: 10,000 at 116 fps, 100,000 at 75. Members are
   entities of the zone's ECS (`sim/src/crowd.rs`): each walks straight legs,
   and a leg is sent once (`ZoneLeg`, in the welcome and in the snapshot of the
   tick it begins), so 2,000 people cost about 4 kB/s, not 30 positions a
   second each. The GPU walks the legs at the zone's tick and takes the pose's
   phase from distance walked. The meadow: 2,000 at 120 fps, 0 corrections.
   Still to do: baked pictures and dots for those under 6 px, which are not
   drawn yet, an idle pose for those standing, and hair for the crowd body.

8. **Render off the main thread** — done. The page hands its canvas to
   `game.worker.ts` with `transferControlToOffscreen`; three.js, the wasm sim
   and the zone socket run there, and the page keeps only input, the HUD and a
   4.6 kB script. Input crosses as seven floats in a `SharedArrayBuffer`
   (`input.ts`) when the page is cross-origin isolated, by message otherwise.
   `?page` runs the same `game.ts` on the main thread. Whatever serves the game
   must send `Cross-Origin-Opener-Policy: same-origin` and
   `Cross-Origin-Embedder-Policy: require-corp`, as the vite config does.

## Known

- **A GPU hang on macOS is open.** On 2026-12-18 the game hung an M4 Max
  (macOS 26.3.1, Safari) twice: the GPU went from 45% to pinned at 100% in a
  second with one copy open. macOS reset it once; the other time WindowServer
  was killed and the Mac rebooted. The trigger is not known. Any browser can be
  stuck this way ([write-up](https://auberon.xyz/blog/posts/deathray), reported
  to Apple July 2026, no fix known), so Macs draw with the standard renderer
  unless `?pipeline=meshlet` asks otherwise, and the game stops sending frames
  to a GPU that falls behind. To find the trigger, on a Mac that may freeze:
  one tab, ten minutes each, adding one at a time to
  `?pipeline=standard&crowd=0&post=off&shadow=0&scale=0.5&grass=0&noauto`.
  Low quality with meshlets on and no zone server ran ten minutes clean.

- The controller follows the surface, so walking across a slope drifts a little
  downhill: about 1 m over 11 m on the test ground. Prediction is unaffected
  (both sides drift alike); fixing the feel means correcting the horizontal
  direction after the controller resolves.
- `MeshletDrawingPipeline` builds clusters in the browser; it takes no prebuilt
  ones. The test scene prepares in 3.3 s; the bake cannot remove that cost, only
  keep geometry lean.
