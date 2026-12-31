---
audited: 2026-11-26
status: partial
issues: [112]
---

# Rareicon — Stairs and Roomier Buildings

Tracked in #112.

Stairs read as a narrow ladder of three blocks against the back wall, cut off
at the storey above, and the small houses they stand in are cramped. This plan
makes a flight two tiles wide, draws it as a real stair, lets a row place it by
naming a wall, and grows every building to hold it — with the row, not the
code, saying what each building's stair is, so a building with a story to it
can have a stair to match.

## Decisions

- A flight is two tiles wide by default, three tiles long, a storey high: the
  slope and the walk rules for a tile of stair stay as they are.
- The art draws two treads a tile with risers and side stringers, as a left and
  a right half per climbing side.
- A row places a flight by naming the wall it runs along; the planner finds the
  spot. An explicit `x`/`y` still works.
- Rooms grow by rule: larger minimums per purpose in `sizing.rs`, a stairwell
  rule for the room a flight stands in, and the registry refuses a row that
  breaks either. Every row is re-laid to pass, and the towns' lots move to fit.

## The row says what its stair is

```yaml
stairs:
    - { from: 0, along: 'north', kind: 'straight' }          # two wide, placed
    - { from: 1, x: 2, y: 3, climbs: 'east', wide: 1,
        kind: 'straight', lore: 'the old watch stair, cut for one guard' }
    - { from: 0, along: 'west', kind: 'grand', wide: 3 }     # cathedral, keep
```

- `kind`: `straight` now. `grand` (wider, a landing halfway) and `spiral` (a
  turret's newel stair) are named in the schema and refused until drawn.
- `wide`: 2 by default. Anything narrower than the rule needs a `lore` line
  saying why; the registry refuses a narrow stair without one, so a cramped
  stair is always a choice the world explains.
- The same goes for a room under its purpose's minimum: `lore` on the room.

## Where it stands

Steps 1 to 4 are done: rows place flights two wide by default (`along` or a
tile), a narrower one carries its `lore`, a room smaller than a flight leaves
it carries its own, and the kit draws two treads a tile with stringers
(`stair_L`, `_l`, `_r`, `_m` by column). The terraced rows grew by two to four
tiles and Rareford's blocks were repacked inside their streets, dropping
thirteen terrace houses. Narrow by lore: the watch towers, the gatehouse, the
cathedral's bell tower, the keep's solar and roof stairs.

A flight's head is drawn with it: the landing's floor is a stub on the
flight's own storey, shown only while that storey is the cut, so a cutaway
does not end the flight in the air and nothing is drawn twice when the storey
above shows. `tools/kit` `check.py` passes on the re-laid rows.

Left: `grand` and `spiral` kinds, once it is decided whether a landing keeps
the three-row flight or lays a flight out differently (routing reads flights
as one straight ramp).

## Steps

Each is one reviewable change; later ones assume the earlier.

1. **Schema and rules.** `LayoutStair` gains `wide`, `along`, `kind`, `lore`
   (`x`/`y`/`climbs` optional when `along` is given). `house::Stair` gains
   `wide`; `tiles()` covers the width, so walls round it, mouths, the ramp, the
   floor hole above and follower routing widen with it. The planner places an
   `along` flight at the first spot on that wall that keeps both storeys
   connected and every door and landing clear. Tests: a two-wide flight is
   walked up from either column; an `along` flight lands where the rule says.
2. **Sizes.** Purpose minimums and the stairwell rule (`LANDING` + flight +
   `WALKWAY`) in `sizing.rs`; the registry checks them with `lore` as the only
   exemption.
3. **Art.** `tools/kit`: `stair_{n,e,s,w}_{l,r}` with two treads a tile,
   risers and stringers; the flight's head drawn up to the floor above so it
   is not cut off where the storey above is cut away.
4. **Rows.** Re-lay the twenty rows with stairs (smallest first: row house,
   row shop, general store at 5x10), then move the lots in Rareford and the
   other towns that hold them. Dock towers already have the room.
5. **In game.** Walk every building with a stair, the player and companions,
   up and down.
