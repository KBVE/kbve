---
audited: 2026-12-01
status: partial
issues: [98]
---

# Rareicon — Smoke

Tracked in #98.

Smoke drawn from a source, drifting with the wind, pooling in hollows, without
tile edges and inside the WebGL2 frame budget. Split from #61, where a mist
thickened by height read as smoke. Chimneys smoke and the
smoke is drawn (items 3 to 5); the dragon's puffs, pooling by height and the
budget run are still to do.

## Approach

A small smoke grid stepped on the CPU each frame: sources add to it, `Wind`
carries it, it rises, and it thins with time. The grid lies on the art pixels
the weather is drawn on (right and down, laid on the world), 96 by 64 cells of
16, and follows the view a whole cell at a time. It is uploaded as a texture and drawn by its
own material, sampled bilinearly and broken up with the mist's noise. The cost
is per texel, not per pixel, the same pattern as the sky's cloud-height grid
(`SKY_STEP`, `iso/shown.rs`). The issue already rejects bringing back the
per-pixel height pass in `weather.wesl`, which used nine reads per pixel. Leaf-style
particles (`scenery/drift.rs`) are rejected too: they cannot pool without a
height read, and many puffs cost overdraw on WebGL2.

## Source model

Smoke is **client-only art**. It is not a game rule and does not cut sight the
way fog does in a war. The server sends nothing new.

| Source                                      | Emits                                    | Why                                                                                                                                                                                                             |
| ------------------------------------------- | ---------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The `chimney` roof piece over a flue        | Always, at a steady rate, from its top   | Every piece whose itemdb `place.flue` is true (`hearth`, `forge`, `oven`) puts a `chimney` at the roof (`structures::house`, `fire`). A fire has no lit or unlit state, so a chimney always smokes.              |
| The dragon's flame                          | One puff where each flame puff fades out | The flame is already a flipbook of puffs (`actor/fauna/dragon.rs`, `burn`). Smoke from its end costs one emit per puff and no new state.                                                                           |

Not sources, each for a stated reason:

- **A burning field, a burning building, a battlefield's dead.** No code
  models any of them. Each would be new server state, which is a game feature
  in its own right and gets its own issue. The grid takes an emit from
  anywhere, so adding one later costs only its emitter.
- **The fire flask.** It burns creatures where it breaks (`items::burns`,
  server `combat.rs`). A puff there is cheap, but whether the client sees the
  break as an event has not been checked. It is left for the emitters item.
- **A forge as world state.** `world/forge.rs` is the per-chunk work queue, not
  a smithy. A smith's forge is covered by its chimney above.

All chimneys share one emit rate, a tuning constant. The forge and oven do not
get a heavier rate unless the screenshot calls for it.

## Wind

The weather shader's rain `SLANT` and mist `DRIFT` (`iso/weather.wesl`) are
fixed constants. The issue's statement that the wind already drives them is wrong:
only leaves and clouds follow `scenery::wind::Wind`. Smoke reads `Wind`
directly. Whether rain and mist should follow it too is a separate step,
item 2 below.

## Work list

1. **Source model.** This page.
2. **Share the wind with the weather shader**, or record that rain and mist stay
   fixed. The shader/Rust wind test in `scenery/wind.rs` must still pass.
3. **Built.** `iso/smoke.rs`: the `Smoke` grid, `Emit` and a pure
   `step(grid, carried, dt)`, tested for drift, thinning, bounds and spread.
4. **Chimneys built**: each `Building` near the grid gets `Flues`, the tops of
   the chimneys over its fires, once `sites_known` says its house can be
   asked after; each lets out `PUFFS` a second. The dragon's puffs are not
   wired yet.
5. **Built.** `SmokeMaterial` and `iso/smoke.wesl` on a quad of its own under
   the weather's, hidden while the grid is clear. The grid is a byte a cell
   written in place on the GPU (as `iso::globals` is) and sampled linearly,
   broken into wisps by noise and banded in quarters, so no cell edge shows.
   Warmer and darker than `MIST`, with an ember glow at night where it is
   thick. The weather sheet now writes the view and light into the globals
   under a clear sky too, since the smoke reads them.
6. **Pool by height** from the shade field when stepping. It is unchecked
   whether the CPU can read `Shade`'s heights or whether they live on the GPU only.
7. **Frame budget**: `?frames=1` on WebGL2 with the grid full, and no frame
   over 8.3 ms caused by smoke (see [`../rareicon-perf`](../rareicon-perf/README.md)).
