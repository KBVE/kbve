# Rareicon — Queries and Change Detection

Goal 5's ECS half, from a read-only audit of every system on 2026-10-13.
`par_iter` is not the lever: wasm32 runs the schedule and `ComputeTaskPool`
on the frame thread, so a parallel query is a serial one there. What helps
the browser is the frame doing less; what moves work off it is an explicit
`bevy_tasker::spawn`.

## The rule found

Writing through `Mut` or `ResMut` marks the value changed whether or not it
differs, and a `&mut T` taken from a `Mut<T>` has already marked it. Every
`Changed<>` filter and `is_changed` gate downstream then runs every frame. So
a value written every frame is compared first, or written with `set_if_neq`.

Landed: `219babf5` `c2b88521` `ef37d578` `8a40e2f7` `986cbb5c` (health
mirror, focus, thievery, levels, mend) and `66cfb101` `c44683a4` `263f219b`
`3ffaa0f3` `7fcd3add` `ca2a1f61` `84289106` `00c11287` (replicated bodies,
minions, solids under a shake, slime hostility, wash, dragon camera, hotbar
and lock UI, dev flags read once).

All of them are in the base of the before/after at the end of this file.

## The cheap test first

Landed: `ce0e7d6a` `1f0fc5d1` `924e5711` `f752e5ce` (minion wood within
sight, birds, bolts, dry reflections). Then, closed:

- `vitals::mend` lacked the `Without<Mirrored>` `breathe` has: online it
  mended every server-owned body and `follow_health`/`follow_mana` wrote the
  server's numbers over it the same frame, two writes a frame and a change on
  every frame short of full. `7cba1525`.
- `Time<Virtual>::max_delta` left at bevy's 250 ms. A stall queued up to seven
  ticks of ~140 hosted-server systems into one frame; since `bf03c4eb` those
  catch up on the server's worker, and the client's own fixed schedules are
  26 systems, mostly lightyear's, whose timeline sync a clipped clock would
  fight. Only a page with no pool still hosts on the frame.

## Structural, a plan each

Landed: `320e41c0` `593a45c4` (`scenery::cells`, a coarse index of every
loaded tree, plant and stone by where it was placed; `lamplight`,
`choose_focus`, `sort_by_depth` and `drift::shaken` read it), `f080cd15`
(`canopy::stand` places a crown only when its tree changes or the zoom
moves), `9535c74a` (fields shared by `Arc`, the chore cut kept per leader
tile), `589425db` (leaves walked only when a door opens or shuts),
`91cd88fb` (no card for a sprite past `FAR`).

Checked and left: the `*_elsewhere` scans run only when their record
changes, a fell or break or pick anywhere; an index by tile would save that
one walk.

- The hosted server's ~140 `FixedUpdate` systems landed on every 4th frame at
  120 Hz. `bf03c4eb`: with a pool of three workers or more, a browser runs it
  as native does, an app of its own on one pool worker over a crossbeam link;
  with fewer it stays the host-client on the frame. Checked headless offline;
  not yet measured by `web-e2e-frames`.

## Small, every frame

The floor, not the spikes: none of these show in a hitch ranking, and all of
them are paid on every frame.

Landed: `3584de63` `531b9fc4` `b3b813ac` `79e5c975` `176e5192` (overlays
marked only when a patch takes something, shut doors walked in place, canopy
slots, lamp reach squared, readouts) and `654eb9b2` `0643db30` `b8331e17`
`520396ca` `f814775e` (almanac, carts/drawbridges/quarries/house doors,
bench and menu, groves, dressing).

Checked and left: `touch::steer` (its buffers are empty with no finger
down, and an empty `Vec` does not allocate), `light_casters` (compares
already), `net::party::muster` (tens of bodies, read through `Deref`).

Also landed: `e334ed44` `31763eb1` `ef40ada3` `a20b145e` `089acb8a`
`7c46336e` `0bf04e0a` (offer and ailment into a held buffer, a still leaf
stood once, streamers idle with no chunk crossed, the die uploaded only when
its pixels move, layers walked when a cell moves, the look sweep on a
worker, stealth drawn on sneaking bodies only). A still leaf keeps the
ground it was stood on until it moves; the readout still formats a frame.

## The hosted server

Its systems run on the browser's frame thread too, and a write to a
replicated component is also a send to every client that sees the body.

Landed: `89cbbca8` (a body at its spot is not routed), `4ad7558d` `72b157ea`
`7b60348d` `193e4261` `133a9652` `634b5e61` `75187abb` (blows, ground,
watch, passage, sight, carried bodies, estate flags), `b6a6764a` `99dd8d47`
(energy through a copy and `set_if_neq`, everywhere `breathe` is called on a
live body).

Behaviour changes, taken: `fc50c1d2` (doors decided on the tick, up to one
late), `b772deba` `3bfd6286` (a minion's foe and a turtle's threat through
`near::Seek`, two ticks late and level-aware; a downed body no longer shuts
a shell), `3bfd6286` (`stock`/`cull` only on a chunk crossing or a birth),
`5832699e` (`session::fall` on `Changed<Health>`).

Measured, 2026-10-15, the batch's base `6bbc91ae` against `b668ab3c`:

- `game-soak`, native, 150s at load ~5: 11,047 frames to 24,307 (74 to 162
  fps), window means 10.7--17.0ms to 4.2--9.6ms, frames over 8.3ms per 30s
  window 1,247--1,780 to 170--1,100, and walked 2.5x as far. Over 25ms went
  127 to 385, all render-side, with load climbing 5 to 24 under the second run.
- `web-e2e-frames`, WebGPU, 30s at load ~5 on the 60 Hz screen, so both hold
  16.67ms and the game's own share is the number: `Update` 2.45ms to 1.11ms;
  `simulate`, where the hosted server's tick landed, p99 2.49 to 0.40 and
  worst 235.6 to 2.7; `present` worst 133.5 to 30.7; worst frame 250 to 150.
  The renderer is the rest of the frame on both.

Second round, 2026-10-16:

- Landed: `d078d77b` (a town's bridges from its laid-out place, retried
  while the places are held), `e6ea7a8f` (a gate's peek painted on a
  worker, 513ms off the first frame), `9d8565f9` (offer lines only on a
  change), `7abceb79` (a walker's straight-line answer kept a tile:
  `rareicon-bench` towns, `patrol` 0.68 to 0.25ms, `go_about` 0.63 to
  0.20ms, their over-budget time 646 to 5ms).
- Pipelines: logged as each compiles, natively and in Chrome on WebGPU.
  Nothing compiles after the cover lifts on either, so `rehearse` needs no
  more materials than the canopy's.
- Browser `present` p99: per system with `clock`, the game's own systems
  peak at `memao::bake` 13.8ms as figures stream in and `cards::deal` 4ms;
  the rest of the frame is bevy's renderer.
- Left: `upload_light_probes`, `upload_decals` and `prepare_clusters`
  (~0.3ms a frame) are wired inside `PbrPlugin` with no switch; the
  `*_elsewhere` scans run only on a record changing; `vehicle::spawn`
  (160ms) and `town_bridges`' first frame are the world made once, under
  the cover. `villagers::people` read 666ms on the server's worker in the
  browser but 10ms natively for 111 villagers: a wait, not work, and off
  the frame.
