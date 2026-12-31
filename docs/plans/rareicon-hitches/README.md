---
audited: 2026-11-26
status: not-started
issues: [128]
---

# Rareicon — Hitches after the route-field speed-up

Tracked in #128.

Extends `docs/plans/rareicon-perf/README.md` (goals 3-5 and "Render prep in
`iso/`"); what is said there is not said again here. Baseline is the towns
bench after `4cb62565` (route fields spread for less): navigate 0.89 ms mean;
spikes `haul::send` worst 2.24 ms and `gather::hand_out` worst 1.39 ms, which
another agent has and this plan leaves alone; next by mean
`villagers::go_about` 0.106, `crowd::jostle` 0.047, `combat::level` 0.047.

The finding that reorders the server list: the dearest thing under
`go_about` is probably not `go_about`'s own code but a commuter's journey,
planned from scratch every time anything asks where a commuter is. It is
asked every tick by two systems and once a second, for every commuter, by
two more. That is the server item to do first.

## Where things stand

### Server

**`villagers::go_about`** (`server/src/villagers.rs:546-560`). Every awake
villager not on a trip or a job (`AtHome`, `:537-542`), every tick: `doing`
(`rareicon_world/src/villagers.rs:489`), then `goal` (`:494-516`), then
`Navigating::ask` (`server/src/navigate.rs:67-76`), which rewrites the
whole component so it reads as changed every tick. `navigate` walks only a
body asked on this tick (`navigate.rs:427-432`), so the ask cannot be skipped.
`goal` does three things that cost something:

- `commute::whereabouts` first (`commute.rs:138-147`). For anybody with
  `commute: Some`, on a work day, from setting out to midnight, `leg`
  (`:104-134`) returns a trip and `whereabouts` calls `trip.plan()`
  (`transport/trip.rs:145-229`). That is an earliest-arrival search over
  every dock. Each call allocates two `Vec`s (`:150-161`) and, for each dock
  it settles, calls `passage::next_ship` and `airship::call` across every
  route. The `Trip` is the same all day for a leg (from, to, set-out time
  and pace come off the villager and the day), so the `Plan` is the same
  too. Docks are fixed for the life of the process once placed
  (`airship.rs:52-72`, `OnceBox`; empty only while `stations::placing()`),
  which makes the plan a pure function of the `Trip`.
- On the square, `chat` (`villagers.rs:537-573`). It looks the hour's
  circles up in a thread-local `std` `HashMap` (SipHash) and clones an
  `Arc`. Then, for each member of their circle, it runs a linear `find`
  over the whole place's `neighbours` (`:564`) and a `doing_of` (`:565`).
  That is up to 5 members times the place's population, per villager on
  the square, per tick.
- `doing_of` is called twice per villager (once by `go_about`, once inside
  `goal`). It is cheap: one hash and a scan of a few stops (`:364-377`).

Commuters are recent (`b5aeabae`) and are raised realm-wide once any player
exists (`commuters.rs:54-65`, `92-125`). After a commuter's journey lands,
`Travelling` comes off (`trips.rs:529`, `:627`) and the body is back under
`go_about`. The same plan is worked out by:

- `commuters::set_out` (`commuters.rs:137-147`), every tick, for every idle
  awake commuter: `Travelling::new` plans (`trips.rs:60-67`) only to find it
  `Arrived` and throw it away. This happens all day once they are at work or
  home again.
- `commuters::keep_time` (`commuters.rs:154-170`), every `TICK_HZ` ticks,
  for **every dormant commuter in the realm**: `goal`, so a plan each. A
  burst once a second.
- `places::count_present` (`places.rs:105-132` → `reckon_present`
  `:211-239` → `commute::present` `commute.rs:189-205`), on each look:
  `whereabouts` for every commuter of every town, and for every commuter
  again for the capital.

Not read: how many commuters there are, how many are awake in the towns
bench, and whether the bench's first eight towns (`bin/bench.rs:196-202`)
include the capital. `keep_time` and `count_present` do not depend on that.
They are not in the figures given above, so their worst is unknown.

**`crowd::jostle`** (`server/src/crowd.rs:96-183`). Already lean. Each tick
it refills two grids keyed `(IVec2, Storey)` and kept between ticks
(`:106-130`), looks in nine cells per narrow body (`:160-174`), and asks the
walls only when an easing crosses a tile (`ease`, `:219-237`). The cost is
`O(bodies × 9)` hash lookups. Nothing in it is done twice.

**`combat::level`** (`server/src/combat.rs:76-114`). Already throttled: a
body standing still is levelled once in `RELEVELLED_EVERY` = 32 ticks
(`:137`). A body that moved is levelled every tick, and `step_to` writes
`Position` on every step (`walk.rs:214`), so a walking body counts as moved
every tick. `Level::of` (`structures.rs:735-742`) → `elevation` (`:660-684`)
asks the built index for a tower, the houses (raised, then generated), the
curtains, and the bridge patch memo. `bridge::height` (`bridge.rs:956-962`)
is continuous inside a tile (`span.height_at(tiles)`), so a level cannot be
reused per tile and stay exact.

### Client (the `iso/` render side)

The rule from the perf README holds: a changed material asset re-extracts and
re-specialises every mesh drawing with it.

**`KitShow`** (`scenery/kit_material.rs:289-306`) is the uniform of the
**one** `KitMaterial` every built chunk's mesh draws with (`built.rs:169-170`).
`built::show` (`built.rs:2639-2768`) rebuilds it every frame and writes it
through `show_to` (`kit_material.rs:404-411`) when it differs. It differs:

- every frame something flies over, through `craft: overhead.craft()`
  (`built.rs:2762`; `iso/shown.rs:90-93`);
- every frame the player or a party member walks while a building hides
  them (`eyes`, `:2720`, `:2745-2747`);
- every frame of a fade, ring or room ease (`:2738-2744`).

Sizes: `FADED` = `SEEN` = 4 (`kit_material.rs:144-148`). The struct is about
16 `Vec4`s. `iso::shown`'s `ShownMaterial` takes `craft` the same way
(`shown.rs:96-109`), but that is one full-screen mesh.

**Shade field** (`scenery/built/shade.rs:149-205`). Laid again, on the
frame, whenever the player crosses a chunk, an `Occluder` changes, or
`Relief` changes (`:161`). `Relief` changes each time a ground chunk lands,
so it changes several times after each crossing. Each laying makes a **new**
`Image` (`:186-197`): side `(2·64+32)·2` = 320 texels
(`LOAD_RADIUS` = 2, `world/mod.rs:47`), 400 KB RGBA. `ground::follow_the_shade`
(`iso/ground.rs:295-310`) then rewrites every `GroundMaterial` (one per
chunk lawn/tuft layer, inferred ~50) and `shade::show` (`shade.rs:226-235`)
rewrites the kit. `follow_the_sun` (`:207-222`) changes `view.thrown` on
each of the 256 sun steps (`world/daylight.rs:105-111`), and each step
rewrites every `GroundMaterial` and the kit too.

**Blood field** (`actor/blood.rs:564-…`). Laid on a worker. When the size
is the same, the pixels go into the same `Image` (`:593-600`); otherwise it
is a new one (`:601-608`). A `view` that moves (on a 6-tile drift, `DRIFT`
at `:113`), or a new image, rewrites every `GroundMaterial`
(`ground.rs:334-352`) and the kit (`built.rs:144-159`). Inferred, not read
in bevy: `images.get_mut` with new data rebuilds the `GpuImage`, so the
in-place path still re-uploads the whole 160×160×storeys texture each
`FRESH_EVERY` = 0.08 s while blood is fresh (`blood.rs:134`).

**`GhostMaterial`** (`iso/cards.rs:162-173`, `haunt` `:450-542`). One
material per `(sheet, cell)` (`:494-505`). Cells nobody shows are dropped
every frame (`:510-514`). A ghosted figure walking (hidden behind a sealed
building, `built.rs:2709-2731`) therefore adds and drops a material on every
animation frame, and swaps its overlay's handle.

**`IndexedMaterial`** (`cards.rs:267-283`). Carts, boats and the airship
(`scenery/cart.rs:188`, `transport/boat.rs:197`, `:219`,
`transport/airship.rs:360`). One material per whole `Face`: image, cell,
tint, blend, solid (`:979-1009`), kept up to `FACES_KEPT` = 2048 (`:564`).
An indexed card gets no table row (`:901`). Each animation frame or tint
fade of such a sprite therefore swaps its card to another material, and
re-specialises that one mesh. There are few such sprites.

**Shadow inks.** These are already on the table (`iso/shadow.rs:128-193`).
What is left: `light_casters` (`actor/shadow.rs:177-195`) gives every caster
a new `throw` on each sun step, so on that frame every sunlit shadow's row
is written (`iso/shadow.rs:162`). That is one batched `write_texture`
(`iso/table.rs:159-207`), so it is a small burst and nothing more.

**Overdraw view.** Nothing exists (`rg -i overdraw` finds nothing). Goal 4's
description stands; 17 `Material` impls would need it
(`rg "impl Material for" game/src`).

### Measuring tools that exist

- `moon run rareicon:server-bench` (`moon.yml:186`; `bin/bench.rs`): per
  system mean/p50/p99/worst and the over-budget share. Mind the perf README's
  warm-up and bimodality notes.
- `moon run rareicon:game-soak` (`moon.yml:279`; `game/soak.sh`): a release
  `clock` build plays a loop for 150 s and summarises slow frames by system.
- `RAREICON_SHOT` with `RAREICON_SHOT_AT`/`_HOUR`/`_DAY` (`game/src/dev/shot.rs`):
  a fixed screenshot, for showing that a render change is pixel-equal.
- macOS `sample` on the bench process, for shares inside a system.

## Options

### Server

| Candidate | Change | Gain (expected) | Effort | Risk |
|---|---|---|---|---|
| A. A commuter's plan kept | `Trip::plan` memoised by the trip's bits | removes a dock search per awake commuter per tick in `go_about` and `set_out`, and once-a-second bursts in `keep_time` / `count_present`; size unknown until counted | S | low: pure function once docks are placed |
| B. `chat` by index | circles hold neighbour indices, not `nth` | a few % of `go_about` | S | none |
| C. Level by tile where flat | skip `elevation` when tile and storey are unchanged and nothing built is near | part of 0.047 ms | M | inexact on bridges unless gated; leave |
| D. Jostle | sort-and-sweep instead of hash grid | part of 0.047 ms | M | churns tested code for little |

**Recommend A, then B; leave C and D.** A is the only candidate whose cost
grows with something other than bodies near a player: `keep_time` and
`count_present` cost the same with nobody near the belt. It is also the one
most likely to show as a worst-tick spike, which is what this plan is for.
B is a small cleanup that falls out of the same sampling. C and D are under
0.05 ms each, have no burst behaviour, and have no exact change worth an
MR. Look at them again only if goal 1's log puts them in a slow tick.

How A is kept:

- Where. Inside `Trip::plan` (`trip.rs:145`), through a `memo::Shared`
  (`memo.rs:96-170`) keyed by `(from, to, set_out, pace)` as bits. Then
  every caller gains, `Travelling::new` and the client included, with no
  new API.
- Skip the memo while `stations::placing()`, when docks are not yet whole.
  `generated_docks` reads empty then, so a plan made then must not be kept.
- Keep the memo small (commuters × 2 legs a day); once full it starts again,
  as `Shared` does.
- Rejected: a per-body component. It would serve `go_about` and `set_out`
  but not `count_present` or `rareicon_world` callers, and it needs the
  server to know when a leg changes.

### Client

| Candidate | Change | Gain (expected) | Effort | Risk |
|---|---|---|---|---|
| E. Shade and blood fields in place | fixed-size textures written with `write_texture`; their views on `iso::globals` | ends the new-image + all-ground re-specialise burst on each chunk crossing and landing, and on each sun step and blood drift | M | shader reads move; sizes must be fixed |
| F. `KitShow` onto `iso::globals` | the kit reads its show from texels, not a uniform | ends re-specialising every built chunk every frame a ship is over, a body is hidden, or a fade runs | M | ~16 texels; u32 fields bit-cast |
| G. `GhostMaterial` onto `iso::table` | overlay takes its card's `MeshTag`; one ghost material per sheet | ends a material add/drop per animation frame of a hidden figure | S | none |
| H. `IndexedMaterial` onto `iso::table` | indexed cards take a row; material per `(sheet, palette, blend, solid)` | ends a material swap per frame of a cart/boat/ship | S-M | `solid` and linear tint must match |
| I. Shadow sun onto `iso::globals` | a sunlit row says "sun", the shader reads the throw from globals | ends the burst of row writes per sun step | S | lamps stay per row |
| J. Overdraw view | `?overdraw=1` / env: every material additive constant | measurement, not a gain | M-L | touches 17 materials |

**Recommend E, F, G, then H; I only if a soak names it; J on its own
track.** E is the client's clearest hitch: a 400 KB texture allocation and
~50 ground materials re-specialised, several times in the frames after each
chunk crossing, which is exactly when streaming already loads the frame. F
is a steady cost while it applies, but it applies often (ships, walls), and
only the chunk meshes pay, which are fewer than figures were. G and H are
small and remove the last per-frame material churn on cards. I is one batched
write per sun step. J is goal 4's tool; nothing here waits on it, and it
should not be mixed into a CPU change's before/after.

How E is kept:

- Two textures made once at `Startup`, each with a fixed handle as
  `table`/`globals` are. Shade is 320² `Rgba8Unorm`. Blood is 160² × most
  storeys, sized to the most storeys a field is laid with (read
  `blood.rs:638-…` for the storey count).
- A render-world `send` like `table::send`: only what changed, one
  `write_texture`.
- `ShadeView` (3 `Vec4`) and `blood_view` (1 `Vec4`) go to new `Globals`
  slots. `GroundMaterial` and `KitMaterial` drop `field`/`shade`/`blood`/
  `blood_view` and bind the two fixed textures. After this neither material
  changes again after it is made.
- A laid shade field that is smaller than the texture (chunks not landed)
  is already zero-filled (`relieved`, `shade.rs:74-91`). So "not laid" stays
  0, as now.

How F is kept:

- `Globals` grows by about 16 slots (`globals.rs:29-41`). `KitShow` is
  written as texels and the u32 fields are bit-cast into f32 lanes; the
  WGSL reads them back with `bitcast<u32>`.
- `KitMaterial::show` goes. `built::show` writes `Globals` instead of
  `show_to`.
- `Overhead::craft` gets a slot of its own that `ShownMaterial` reads too.
- `Globals` is `Rgba32Float`. A `u32` packed as f32 bits must not be a
  NaN-canonicalised value on any backend. Packed building ids are small
  (`kit_material::packed`), so their bits are denormals, not NaNs. Check
  that on WebGL2, or switch `Globals` to `Rgba32Uint` and bit-cast the
  floats instead (human decision, see Open questions).

## Work list

Each item is one MR. Server items before client items only because they
are smaller; the two lists are independent.

1. **Count before cutting (server).** *S.* No code. Run the towns bench
   and report `commuters::set_out`, `commuters::keep_time`,
   `places::count_present` and `villagers::go_about` (mean and worst). Run
   `sample` on the bench for 20 s past warm-up and report `Trip::plan`'s
   share of the process and of `go_about`. Also log once how many
   `Commuter` bodies exist and how many are awake.
   Check: `moon run rareicon:server-bench` (towns, five interleaved runs as
   the perf README asks), `sample <pid> 20`.
   *Decision:* if `Trip::plan` is under 1% of the tick and none of the
   four systems has a worst over 0.5 ms, drop item 2 and say so in the perf
   README.

2. **A commuter's plan kept (server/world).** *S.*
   `crates/rareicon_world/src/transport/trip.rs`: `Trip::plan` reads
   through a `memo::Shared<TripKey, Plan>` plus a thread-local, as
   `bridge::near` does (`bridge.rs:862-874`). `TripKey` = the four fields as
   bits. Bypass while `stations::placing()`. Add a `#[cfg(test)]
   READ_THROUGH` thread-local, as `route.rs:215-220` has, that skips the
   memo.
   Proof: a test in `commute.rs` (beside `:207`) that, for every commuter of
   `belt()`'s first few places, at every quarter hour of two days (a work
   day and a rota day off), compares `whereabouts` kept against
   `whereabouts` with `READ_THROUGH` set: `assert_eq!`. Do the same for one
   `Travelling::new(...).stage(t)` sweep in `server/src/trips.rs` tests.
   Measure: item 1's runs again, same session, interleaved, by the median.
   Report the worst of `keep_time` and `count_present` before and after.
   Check: `cargo test -p rareicon_world commute`,
   `cargo test -p rareicon-server trips`, `cargo clippy --all-targets -- -D warnings`.

3. **Circles by index (world).** *S.* Only if item 1's `sample` shows
   `chat` or `circles` as more than ~20% of `go_about`.
   `crates/rareicon_world/src/villagers.rs`: `With::Circle` holds indices
   into `neighbours` (`:256`, built at `:331`), so `chat` (`:562-566`)
   indexes rather than `find`s. Switch the thread-local `DEALT` (`:541-557`)
   to `memo::TileMap`.
   Proof: the existing square/circle tests, plus one that sweeps every
   villager of Long Field over a day and asserts `goal` equals the same with
   a `#[cfg(test)]` switch that takes the `find` path.
   Check: `cargo test -p rareicon_world villagers`.

4. **Shade and blood fields written in place (client).** *M.*
   Files: `scenery/built/shade.rs`, `actor/blood.rs`, `iso/ground.rs`,
   `iso/ground.wesl`, `scenery/kit_material.rs` and `.wesl`,
   `scenery/built.rs` (drop `follow_the_blood`), `iso/globals.rs` (slots),
   and new `iso/fields.rs` holding the two fixed textures and their render
   `send`, modelled on `iso/table.rs`.
   - The shade field is laid into a `Vec<u8>` kept in a resource, and its
     changed rows are sent.
   - Blood's `lay` writes the same.
   - The views go into `Globals`.
   - `follow_the_shade` and both `follow_the_blood`s are deleted.
   - `turn_the_lawn` is the model for writing a slot.
   Proof (a test): `Globals`' slot encoding round-trips `ShadeView` and the
   blood view. Proof (pixels): `RAREICON_SHOT` at one
   `RAREICON_SHOT_AT`/`_HOUR` beside a town at dusk, before and after, on
   a native build. The images must be equal (diff tool: *human decision*;
   `compare -metric AE` if ImageMagick is allowed).
   Measure: `game-soak` before and after, same session. Report frames over
   8.3/16.7 ms and the render-prep systems' share in the frames after a
   chunk crossing.
   Check: `moon run rareicon:game-check-wasm`, `cargo clippy -p rareicon --all-targets -- -D warnings`.

5. **`KitShow` onto `iso::globals` (client).** *M.* Files:
   `scenery/kit_material.rs` (drop `show`/`show_to`, keep `KitShow` as the
   CPU shape), `scenery/kit_material.wesl` (read texels), `iso/globals.rs`
   (slots, maybe `Rgba32Uint`, see Open questions), `scenery/built.rs`
   (`show` writes globals), `iso/shown.rs` (`craft` from globals).
   Proof: the kit's own tests (`kit_material.rs:515-849`) decide what is
   drawn from a `KitShow` on the CPU. Add a test that a `KitShow` packed to
   texels and unpacked by a Rust mirror of the WGSL reader is equal, field
   by field. Screenshot equality as in item 4, with the player behind a
   house and with a ship overhead (`RAREICON_SHOT_AT` at a dock at a
   departure hour).
   Measure: `game-soak`, plus one soak with `RAREICON_SPAWN` under a ship's
   route.
   Check: as item 4, and `cargo test -p rareicon kit_material`.

6. **`GhostMaterial` onto `iso::table` (client).** *S.* `iso/cards.rs`
   `haunt`: the overlay is spawned with `MeshTag::new(slot)` of its card.
   `Ghosts.cells` is keyed by sheet alone. `ghost.wesl` reads turn/shift
   with `row_of`, which moves from `face.wesl` to a shared WESL module.
   Proof: screenshot equality with a figure behind a sealed building.
   Count `Assets<GhostMaterial>` adds over a 10 s walk (dev log): from one
   per animation frame to one per sheet.
   Check: as item 4.

7. **`IndexedMaterial` onto `iso::table` (client).** *S-M.* `iso/cards.rs`:
   indexed cards take a row in `deal` (`:901`) and `table.face(...)` as
   face cards do. `IndexedFaces` is keyed `(sheet, palette, blend, solid)`.
   `indexed.wesl` reads turn/shift/tint from the row and `solid` from the
   material. Tint stays sRGB bytes in the row, converted in the shader as
   `face.wesl` does. Check this equals today's `LinearRgba::from` of the
   faded `srgba_u8`.
   Proof: a CPU test that the shader's `srgb_to_linear` mirror equals
   `LinearRgba::from(Color::srgba_u8(..))` for all 256 bytes, within one
   ulp-ish epsilon; screenshot equality by a cart and a moored ship.
   Check: as item 4.

8. **Shadow sun onto `iso::globals` (client).** *S.* Only if a soak names
   the sun-step frame. `actor/shadow.rs`, `actor/shadow.wesl`,
   `iso/shadow.rs`: a row whose caster is lit by the sun carries a flag in
   place of `throw`, and the shader takes the throw and strength from a
   `Globals` slot.
   Proof: `lit_by` tests (`shadow.rs:491-513`) unchanged; screenshot at
   dusk.

9. **Overdraw view (client, goal 4).** *M-L.* *Needs a human decision on
   scope.* A `RAREICON_OVERDRAW` / `?overdraw=1` flag read once at startup:
   - each of the 17 materials' `specialize` sets additive blend and a
     shader def;
   - each fragment returns a constant;
   - a once-a-second readback of a downscaled target reports mean and max
     layers to the hitch log.
   Start with the iso cards, ground, kit and the full-screen passes (sky,
   shown, water, reflect), and the rest after.
   Check: `game-check-wasm`; one shot with and without the flag.

10. **Perf README.** *S.* After each item lands, one line under "Render prep
    in `iso/`" or goal 3, with the before/after medians, as `props::Stones`
    has (`rareicon-perf/README.md:180-183`).

## Open questions

- Does the towns bench's set of towns include the capital, i.e. are commuters awake in it at all?
- How many `Commuter` bodies does the realm raise, so a `keep_time` burst can be sized without running it?
- `Globals` as `Rgba32Float` with bit-cast u32s, or switched to `Rgba32Uint` with bit-cast floats? The second is safe on every backend but touches the canopy and lawn readers.
- Is pixel equality via `RAREICON_SHOT` acceptable as the proof for render items, and which diff tool may the caller run?
- Should the blood field's texture be sized to the most storeys ever laid, or to a fixed cap with splats above it dropped?
- Overdraw view: all 17 materials, or the iso set first?
