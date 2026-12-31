---
audited: 2026-11-26
status: partial
issues: [96]
---

# vehicledb — Modular Ships

Steps 1–5 landed by e16c5228f; step 6 is tracked in #96.

`docs/vehicledb` holds one row per kind of vehicle (`kbve.vehicle.v1`,
landed in `39e0f36c6` with the airship as its first row). This plan grows it
to carry spaceships: a few static, most modular, in classes a player chooses
between — a **transport** for cargo and passengers, a **fighter** for one
pilot, smaller and faster — and fitted with parts that are ordinary items.

## Decisions

- **Two tables, one direction.** vehicledb says what a hull *is*: its class,
  base stats, and where parts go. itemdb says what a part *does*. A ship is
  built by reading the frame and pulling each fitted item's `module:` block
  in; neither table repeats the other's numbers.
- **Modules are items.** Bought, crafted, carried, stored and traded as every
  other item is, by players and villagers alike. Its improvements are on the
  item as stat changes, power and mass among them: a reactor adds power, an
  engine draws it.
- **Upgrades are recipes.** A Mk II module is its own item, crafted from the
  Mk I and parts through itemdb's `recipes:`. No upgrades table. An upgrade
  laid onto an installed module without replacing it, if one is ever wanted,
  is `EnchantmentInfo`'s shape and comes later.
- **Placement is mounts outside, a grid inside.** Engines, weapons and
  sensors sit on named mounts with a position, facing and arc, because where
  they are is what thrust and fire depend on. Cargo, cabins and reactors pack
  into the frame's bay cells by their item's `grid:` footprint (the
  `GridFootprint` inventories already use), rotated or not.
- **Power and mass budget the fit.** A reactor supplies power and modules
  draw it; mass slows and widens turns. Without a budget the best fit is the
  biggest of everything.
- **A fit is state, not data.** One player's ship — frame plus
  `{mount or cell, rotation, item}` — is a proto message so server, client and
  save agree on it, but no table holds one.
- **Static ships are frames with no mounts or bays.** The airship and the
  wagons are this; nothing about them changes.
- **One stat list.** A `VehicleStat` enum in `kbve.vehicle.v1` names every stat a
  frame has and a module changes. `item.proto` imports it; vehicledb names
  items only by ref, so the import runs one way.

## Shape

```
vehicledb (frame)                     itemdb (module item)
  ref, class, medium, games             ref, key, recipes, grid
  stats: base speed, hull, power…       module:
  mounts: id, at, facing, arc,            kind, mount size
          kind, size                      stats: [{stat, add|mul}]
  bays: id, width, depth, kinds             (power and mass are stats)
              ▲                                   │
              └──────────── fit (state) ──────────┘
```

## Steps

Each one reviewable change, in order; later steps assume earlier ones.

### 1. Schema (landed, `11ba5951c`)

`kbve.vehicle.v1` gains `VehicleClass`, `VehicleStat`, `StatChange`,
`ModuleKind`, `MountSize`, `Mount`, `Bay`, a frame's base stats,
`ModuleInfo` and `Fit`. `item.proto` gains
`optional kbve.vehicle.v1.ModuleInfo module = 75`. Both regenerate
(kbve-proto, descriptor) and the mirror review records both files.

### 2. Registry checks (landed)

vehicledb's check, already handed itemdb, refuses: a module no frame has a
place for (its kind on a mount at least its size, or a bay its grid fits,
turned if it may); a mount size on a bay part or none on a mounted one; a
stat change that both adds and multiplies, or neither; a mount that takes a
bay kind or the reverse; one id for two places on a frame; a stat given
twice; and a speed given by both `motion` and `stats`. A frame without a
deck passes, since a fighter has none to walk. itemdb reads `module:` by
descriptor.

### 3. Frames (landed)

A `fighter` row (one seat, weapon and engine mounts, a small bay) and a
`transport` row (crew and cabins, a large bay), both `medium: space`. The
`starship-kit` item links to the fighter by `item`.

### 4. Starter modules (landed)

A Mk I and Mk II of each kind — engine, weapon, reactor, cargo, cabin — as
itemdb rows keyed 1500–1509, the Mk II crafted from the Mk I at an anvil.
Each one fits the fighter, the transport or both. They borrow the
starship-kit's picture until their own is drawn. Shield, sensor and utility
modules come when there is something for them to change.

### 5. The fit check (landed)

`kbve_registry::fit::fit(frames, items, &Fit)`: every module on a mount or
bay cell that takes its kind (a mount no smaller than it), one part to a
mount, none overlapping in a bay or running past its edge, a part turned
only if its grid allows, and power drawn within power supplied. It returns
the ship's stats: each stat's adds summed and then its multiplies laid on,
so fitting order never matters, and speed, acceleration and turn scaled by
the square root of the frame's mass over the fitted mass. Both games depend
on kbve-registry, so a fit one allows the other cannot refuse.

### 6. Wagons, and `VehicleInfo` retired

Done (#96). `docs/vehicledb/hand-cart.mdx` and `wagon.mdx` are `medium:
land` frames measured in tiles (`hull.scale` is a tile's world units): the
bed is the deck, the parts are `hull.blocked`, `hull.wheel` and
`hull.shafts` are new, seats are a `seats` stat and the bed's squares a
`cargo` bay. A frame pulled by its shafts gives no speed. `cart.rs` reads
them; `Item.vehicle` and `VehicleInfo` are deprecated and refused on every
row. A cart is held by `Deed { holding: Holding::Cart(..) }`, which keeps
its bed for its holder; nothing sells or grants one yet. The item rows
still carry `container:` and `place:`, which a deployed cart and the laid
props' footprints read, until the rows go away or become the deed's paper.

## Not in this plan

- Any game reading the rows. The fighter, the transport and the modules are
  rentearth's (`games: rentearth`, items tagged `rentearth`); the airship and
  carts are rareicon's. Each integrates after.
- Combat numbers past hull and shield (damage, fire rate) beyond what a
  weapon module's stat changes carry.
- Routes, docks and stations, which are the map's. A space station, however
  large, is a place rather than a ship: nobody pilots or fits it, and where it
  is follows its orbit on the clock, as the airship's course follows its
  timetable. It is a mapdb row that orbits a moon by ref, with berths ships
  tie up at as the airship does at a dock tower.
