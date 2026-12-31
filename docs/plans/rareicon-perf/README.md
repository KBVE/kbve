---
audited: 2026-11-26
status: partial
issues: [109, 286]
---

# Rareicon — Frame Budget

Tracked in #109.

Every frame of play, and every frame of loading, fits the display's refresh:
**8.3 ms** on a 120 Hz ProMotion panel, 16.7 ms at 60 Hz. The bar is the
worst frame, not a mean or a p99. A 2D game on an M4 has no excuse for a
hitch, so a frame over budget is a bug with a cause, and the cause gets named
before it gets fixed.

The game already renders in its own worker (`game/src/offscreen`); the page's
thread only forwards input. The thread to protect is the **frame thread** —
the worker running the Bevy schedule, which is single-threaded on wasm32. The
`bevy_tasker` pool is where the parallelism is, and only explicit `spawn`
sites reach it.

## Goals, in order

Measurement comes first so every later change lands with a before and after.

### 1. Hitch log — name the cause of every frame over budget

What exists: `dev/frames.rs` (`?frames=1`) hands the page one row per frame
of `GameSet` spans plus `bevy_tasker` counters; `dev/spend.rs` (`?clock=N`)
prints means; `hitch.rs` logs a 30 s summary; `report.rs` sends 50 ms hitches
from the live site. None of them say *which system* owned a slow frame, the
renderer is only "the remainder", startup is excluded, and nothing lands in a
file.

Build:

- **Per-system attribution in the browser.** A profiling build (cargo feature,
  never shipped) turns on Bevy's `trace` spans and a small `tracing` layer that
  times system and render spans per frame into a fixed buffer. No allocation
  on the hot path; the layer costs nothing when the feature is off.
- **A record per frame over budget**, threshold from `?hitch=8.3`:
  - frame index, phase (`loading` / `playing`), rAF delta and CPU update time,
    so CPU-bound and present/GPU-bound frames are told apart;
  - `GameSet` spans, the top systems by time, and the render app's share;
  - `bevy_tasker` pushed / popped / finished and jobs in flight, and whether
    the pool was empty (the frame-thread fallback);
  - entities spawned and despawned, images and meshes added, pipelines
    created that frame, since bursts of these are the usual 2D hitch.
- **Export to a file.**
  - Native: `RAREICON_HITCH_LOG=path` writes JSON Lines directly.
  - Browser, real hardware: the game posts each record to the page; a dev key
    saves `hitches-<build>-<renderer>.jsonl`. This is the run that counts —
    headless swiftshader frames are ~70 ms and prove nothing about the M4.
  - Harness: `moon run rareicon:web-e2e-hitches` plays a scripted route (load,
    walk across chunk seams, enter a town, open menus) and writes the same
    JSONL plus a summary. Unlike `frames.spec.ts` it keeps startup frames.
- **A summary per run:** worst frame, frames over 8.3 / 16.7 ms, and the
  systems ranked by how many hitches they appear in. This is the backlog for
  goals 3 and 5.

Landed: the record (`hitch/record.rs`), `web-e2e-hitches`, and `F9` in the
page to save a run of a `clock` module by hand (`web/e2e/README.md`). Owed: the
real-hardware run.

### 2. Startup — responsive, honest, paced

Mapped 2026-10-12. Today the first `Update` after the player exists pushes up
to 81 level patches (`world/levels.rs`), every nearby town layout
(`world/towns.rs`) and a canopy paint per tree drawing, all unthrottled; each
push wakes a worker, and the FIFO queue puts the two ground jobs the ready gate
waits on behind the burst. `start_workers` returns before any worker has
joined, so an empty pool runs that whole burst on the frame thread in one
microtask. The same frame also surveys all 25 water chunks and fills every
`Spread` streamer with no budget.

Steps, one change each:

1. Hold the world until the pool has checked in (or a timeout), reporting
   workers as they join.
2. A priority lane in the queue: the ring the player stands in before
   prefetch. Cap jobs *started* per frame, not only collected.
3. Water survey and first `Spread` fills move to the pool with a per-frame
   budget.
4. Startup builds — the 14 ground tilesets, `Estate::rows`, the canopy
   atlases — move to the pool or across the loading frames.
5. The game reports stage and fraction (pool, ground n/25, towns, trees,
   shaders); the bar goes determinate.
6. Rehearse every material during loading, not only canopy.
7. `default_worker_count` subtracts one for the page thread, but the caller is
   the game worker; recount so the pool and the frame thread don't contend.
8. The world's first asks are worked out under the cover (2026-10-18): a
   client's frame peeks the generated sites (`generated::peeking`), and the
   routes and the watch's squads are `rareicon_world::warm` jobs the cover,
   the airship launch, `caravans::muster` and `squads::raise` wait on.

   Follow-up, if what is left still puts a frame over 8.3ms: the hosted
   server's `App` shares bevy's process-wide compute pool with the client,
   and a scope's thread runs the other app's tasks while it waits, so a
   server tick's slow system lands in a client frame. An executor or pool of
   the hosted server's own keeps them apart; a structural change, held until
   warming is measured short of the budget.

   Measured 2026-10-19, host soak at Long Field, 120 s, each frame tagged
   with the most `bevy_tasker` tasks running and how many the hosted server
   spawned: frames over 20 ms were 6.4% with no server task running and
   6-11% with one to three, `render_system` 2.0 ms against 2.3-2.5. The
   client's own jobs weigh more: with six or more of them running, 36% of
   frames ran over 20 ms and `render_system` 5.2 ms. So no pool of the hosted
   server's own; if anything, the client's bursts of its own jobs (ground,
   canopy, tufts) want a cap while in play.

   Parked 2026-10-19: in those frames the time is the render thread's
   (`render_system` 10.4 ms, `camera_driver` 6.9, against 2.3 and 1.5),
   starved by the workers, not the frame applying what landed; about 1-2% of
   frames in play. Tagged by streamer, the burstiest were level patches
   (`Patch`, 4.8 at once) and canopy paint (`Painted`, 3.6); ground chunks
   are held to two (`AT_ONCE`). The option, if reports point there: hold
   those two to two at once as well, which places the same tiles and props
   over more frames.

   Audited 2026-10-18: no `memo::Shared` or `OnceBox` is filled from inside a
   layout with an answer that `generated::find`'s blind return could leave
   short. A layout reaches `find` only through `terrain::is_damp`'s wear,
   which is not kept, and the network's `stops_in`, which is blind by design
   and reads sites alone.

### 3. Gameplay hitches

Driven entirely by goal 1's log. Each fix names the record it removes and
lands with the before/after summary.

The server's towns bench (`rareicon-bench`, `BENCH_SCENARIO=towns`) warms up
for its first third: the provinces round its players are still being worked
out on workers, and what is asked near them is made again as each lands
(`memo::went_without`). Answers stop being partial once they have; measure
past it, or count it as start-up. Its tick also moves with the machine's
load more than with most changes: on a busy machine, compare `sample`
shares of a system over equal windows rather than its milliseconds.
It is also bimodal: a whole run's navigate lands near 2 ms or near 4-6 ms
by the state of the machine, one binary at the same load in either from
one session to the next (likely whether the route workers keep up and
routes land). Compare builds only within one session, interleaved, by the
median; the fleet's `tick_time` events (`TickPlugin`) are the real figure.

What is next after the route-field speed-up (`4cb62565`), server and
`iso/` both, ranked: `docs/plans/rareicon-hitches/README.md`.

### 4. Overdraw and GPU cost

A frame can be CPU-clean and still miss the refresh on fill. Measure, then cut:

- **Overdraw view** (`?overdraw=1`): every material's fragment writes a
  constant under additive blend, shown as a heat map, with mean and max
  layers per pixel reported to the hitch log.
- Usual suspects to check against it: full-screen passes (clouds, reflect,
  water), large alpha-blended quads, transparent atlas texels blended rather
  than discarded, chunks drawn off-screen, and the canvas at device pixel
  ratio 2 — four times the fragments of CSS pixels.
- GPU time per pass via WebGPU timestamp queries where the browser allows
  them.

Native soaks overstate fill. The native window takes the screen's scale
factor, and the iso canvas is its physical size: 2560x1440 on a Retina Mac,
four times the pixels a browser's canvas shades, which is one per CSS pixel.
A native soak's frames waiting in `prepare_windows` (for a drawable) say the
GPU is behind at 4x; they say nothing yet about a player's. `RAREICON_SCALE=1`
gives the native window the browser's one-to-one; compare the two only on a
quiet machine, as every render system's time moves with the load, and with
the window seen: tried 2026-10-19 unattended, every frame of both ran at
16.6 ms with nothing waiting on a drawable, paced by the window server
rather than the GPU, which says nothing either way.

### 5. Micro

Per-frame allocations, change detection that touches every entity, queries
that scan what a resource could index, spawn/despawn churn that could be
pooled. Taken from goal 1's ranking, never guessed. The ECS half, audited
and partly landed: `queries.md`.

Parked 2026-10-19, for when the fleet's `tick_time` shows the server over
budget (it ran 2-3 ms of 33): a stride's stones. `props::stone_feet_near`,
asked through the server's `ground::Footing` every stride, reads `stone_at`
for each tile in a square round the feet, most of it `by_an_edge`'s nine
heights; 4-7% of the tick. `stone_at` is no function of the tile alone --
`structures::covers` reads the estate and the generated places,
`beside_road` the roads, which can be partial -- so not a world memo. The
exact form: `Footing` keeps its last list under (middle tile, span, estate
stamp, `memo`'s made-more count, made public) and reuses it while all four
hold; a body on one tile for several strides stops asking, and what was made
going without is asked again once more of the world is. Proof as for
`Built`: a test-only switch asking every stride, held equal round the towns,
cold and after a swap.

Landed 2026-10-31 as `props::Stones`: a table per footing keyed by square, not
one last list, since one `Footing` serves every body in a system. Towns
bench, five interleaved runs, medians: tick p50 5.12 -> 4.64 ms, navigate
3.90 -> 3.41 ms.

## Render prep in `iso/` (workspace-d4)

The `iso/` render side, split from the frame-budget work above: what makes
bevy prepare, bind or re-extract on the render thread every frame. Goal 4
and `iso/ground.rs`'s texture per landed chunk are taken here too.

The rule found: bevy re-extracts and re-specialises every mesh whose
material asset changed, so anything that moves every frame does not go in a
material. It goes in a texture written in place on the GPU, which never
changes as an asset.

Landed:

- `iso::globals` — per-frame values (the player's place for the canopy) in a
  one-row texture (`f357cc8c`).
- `iso::table` — a card's cell, tint and cuts are its row, `MeshTag` the
  row; a `FaceMaterial` is a sheet. Traced at 267 ms/s before (`1ed1d6e9`).
- Far sprites neither placed nor shown (`ee59cbab`); figures read the sun
  stepped (`1009a51b`); no empty ground meshes (`c6a4d464`); a ship's
  reflection asks no ground (`ddd7a764`).
- Shadows and figures' reflections onto the table (`eedcf96d`, `01e7986d`);
  a figure's layers ask the ground once (`82639956`).

Tried and reverted: one instanced draw per sheet (`24d0d833`, reverted
`695f1529`). A figure's worn layers are sheets of their own, so it came to a
hundred and more draws a frame, each encoded alone, and the render thread
lost a millisecond; the binned writes and specialisation checks it was for
stayed, as every other card material still has them.

### The figure card

Where a figure's cost comes from: it is one card per worn layer, a dozen of
them, and every per-card cost -- `deal`, binning, specialisation, instance
writes, draws -- is paid a dozen times a figure. The aim is a per-sprite
cost small enough that two thousand sprites or two hundred thousand differ
in fill and upload, not in what the frame does per entity.

Composited ahead of time, a figure would be one sheet a look: about 2.6 MB a
look a set, and the sharing of a garment's sheet between everyone wearing it
gone. So the layers are composited in the shader instead:

1. One card a figure. Its row of `iso::table` names its layers' sheets, in
   the order of the facing it is drawn from, and its cuts; the fragment
   reads them front to back and keeps the first solid texel.
2. Every layer sheet of a set is one size, so a set's sheets are layers of
   one texture array: a figure is one material, not one a sheet.
3. With cards that few and that alike, `iso::stack` comes back: one instance
   buffer kept frame to frame, one draw a set a view, and `FaceMaterial` and
   `IndexedMaterial` retired so their specialisation and binned writes go.

Holes to close before it is built, raised in review:

- Fill: most of a figure's cell is empty, and an empty texel would read
  every layer before giving up. Each layer carries the rectangle its frame
  is drawn in, or the card a union mask, so a texel no layer covers is
  skipped at once.
- Growth: a new sheet arriving would mean a bigger array, and growing one
  copies the whole of it on the frame. Allocated to the measured live count
  and headroom, or several arrays a set.
- Dyes: a garment is baked again for every paint today, a sheet a dye. In
  the array the grey sheets go, and the paint is per layer in the row, read
  in the shader: fewer layers than there are sheets now.
- Bounds: every layer of a set is cut on one grid, so the card is the cell.
- Facing: turning reorders a row's layers, a span written as any other.

Each step measured by `game-soak` against the commit before it, and by a
release sample where a steady cost is the question. First measured: how many
distinct layer sheets are live at once, which sizes the arrays (WebGL2
promises 256 layers).

Next, besides:

- `IndexedMaterial` and `GhostMaterial` onto `iso::table` the same way.
- `KitShow` and the shadow inks' sun onto `iso::globals`.
- Blood and shade fields: one texture written in place rather than an image
  added and every `GroundMaterial` rewritten per lay.
- Goal 4's overdraw view, and the ground texture per chunk.

## Views drawn each frame (#286)

Every camera the game spawns, read from `game/src` 2026-12-01. Not yet
measured per view.

| Order | Camera | Target | Draws | Active | Spawned in |
| ----- | ------ | ------ | ----- | ------ | ---------- |
| -3 | dragon painter, `Camera3d`, one per live dragon | its dragon's image | the glTF model on layer `LAYER` | a frame in every `STEP` (1/12 s), for every dragon, seen or not | `actor/fauna/dragon/live.rs` `painter_camera`, woken in `pose` |
| -2 | iso canvas, `Camera3d` | the canvas image, resized with the window | the world | always | `iso/mod.rs` `spawn_canvas` |
| -1 | sky view, `Camera3d`, layer `SHOWN` | window | one `Rectangle` showing the canvas through `ShownMaterial`, the weather on `SHOWN`, and the `draw_sky` node in `Core3dSystems::Prepass` | always | `iso/mod.rs` `spawn_canvas`, `iso/shown.rs`, `iso/weather.rs` |
| 0 | main `Camera2d`, `MainCamera`, `IsDefaultUiCamera` | window | the HUD; its world layer is `NOTHING` and it does not clear | in play; off while the flyover backdrop is up | `actor/camera.rs` `spawn_camera`, `iso/mod.rs` `quiet_the_flat_camera`, `flyover.rs` `quiet_the_play_view` |
| 1 | menu `Camera2d`, layer `MENU_ONLY` | window | menu, options and loading UI | only while one of those is up | `ui/start.rs` `spawn_camera`, `wake_the_camera` |
| 50 | dev chart and panel `Camera2d` | an image | one UI root, for a picture | only when `RAREICON_MAP_SHOT` or `RAREICON_PANEL_SHOT` is set; compiled into release but never spawned there | `dev/chart.rs`, `dev/panel.rs` |

So in play, with no menu up, the frame draws three views: the iso canvas, the
sky view and the main camera, plus a painter for each dragon one frame in
five at 60 Hz.

Against the issue's suspects:

- Lights: the game spawns none (no `DirectionalLight`, `PointLight`,
  `SpotLight` or `AmbientLight` in `game/src`), so there are no shadow views.
- Clustering is `ClusterConfig::Single` on all three 3D cameras; `None` quit
  on bevy 0.19. Msaa is off on every 3D camera (the dev Camera2d views keep the default), tonemapping and deband on the 3D
  ones.
- No camera asks for a depth, normal or motion-vector prepass.
- The sky view is a whole core-3d graph for one quad and the weather. It is
  the only view left that looks wasteful; whether it costs enough to replace
  waits on a per-view trace.
- The main camera cannot go off in play: it draws the HUD.
