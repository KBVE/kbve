---
audited: 2026-11-26
status: partial
issues: [115]
---

# Rareicon — Transport Follow-ups

Tracked in #115.

What is left after the airship became a vehicle you can board and ride
(`87aab968` through `cf84861d`), its deck, rail and gates were drawn and
walked (`2cb7aaf1`, `29cf1638`, `7641a07b`, `d8c2871f`), routes became loops
(`f0a0a79b`) and the dock tower was rebuilt (`ce3f6f5e`, `e9e4571c`,
`91e2a6e1`). Each item is one reviewable change, in the
order below; later items assume the earlier ones.

The direction this serves: many airships, docking stations with up to six
berths, custom ships with their own routes, royal routes between the large
cities, and boats on the same model.

## Where transport stands

| Piece | Path | Notes |
| --- | --- | --- |
| Vehicle | [`crates/rareicon_world/src/transport/vehicle.rs`](../../../crates/rareicon_world/src/transport/vehicle.rs) | `Run` (what it runs to), `Pose` (where it is now), `Deck` (outline per hull kind). One entity, spawned once on each end, placed off the clock. |
| Airship run | [`crates/rareicon_world/src/transport/airship.rs`](../../../crates/rareicon_world/src/transport/airship.rs) | Two docks, A to B and back. Comes about on approach, lies at a `berth` bow toward the next dock. `DECK` outline and gates measured off the model. |
| Walk aboard | [`crates/rareicon_world/src/structures.rs`](../../../crates/rareicon_world/src/structures.rs) | `Storey::ABOARD`; `step_on` crosses gangway and ship only through the open gate while tied up; `ride` carries a body by `now - step`, which is what a rollback replays identically. |
| Companions | `structures::way_to_on` / `gangway_way` | Follow over the gangway, stay with the leader aboard, come back off. No ground work aboard (`labour.rs`, `duty.rs`). |
| Blows | `structures::Level::fights` | By height and floors, each body's own storey: nothing below a ship reaches anyone aboard, and a tower's deck and a ship tied level with its gangway fight. Asked where damage lands. |
| Drawing | [`apps/rareicon/game/src/transport/airship.rs`](../../../apps/rareicon/game/src/transport/airship.rs) | Hull, wings and gates layers on the vehicle entity. Gates hidden while tied up. |
| Art | `dist/airship/` (local, ignored) | `airship_decked.blend`, the deck scripts in `deck/`, `render_ship.py --layer hull/wings/gates`, `pack_ship.py --colors 20`. How to rebuild is in `apps/rareicon/game/assets/.gitignore`. |

## 1. Routes are loops of stops — in code, not yet a row

A route is data: an ordered list of stops flown in turn and back round, never
reversed. No ship turns about at a mast, so it ties up with the same side to
every tower, and the berth rule stays one rule. Today's two docks are the first
route of two stops; a royal route funded by RareLord is eight. A second ship on
a route is the same loop offset in time. Stops, speed, hold and offsets live in
a docs row, per the rule that tuning is data.

Done in code (`f0a0a79b`): `ROUTES` in `transport/airship.rs`, a loop of dock
indices; a test flies four stops. Left: the route as a mapdb row with a strict
reader, a ship's offset on its loop, and each tower's gangway facing its own
berth once a route turns a corner (today one `alongside` serves both docks).

## 2. Docking towers — done

The tower becomes a `Tower` entity with its parts as components, rather than
the constants in `structures.rs`:

- Footprint from a small set, picked per dock: 9×9, 7×7 or 8×6 tiles. Four
  levels for now, so the deck height and the ship's mooring maths hold.
- `Lift` with two cars on one rope, side by side on one face, one going up as
  the other comes down: the existing car timetable and the same timetable half a
  cycle out.
- `Interior`: a room a level and a stair between, laid out as a house plan so
  the house rules for storeys, stairs, cutaway and following apply unchanged.
- `Gangway`: placed from the berth, as it is now, but on the tower entity.

Done: shapes picked per dock from the ground (`ce3f6f5e`), two cars on one
rope (`e9e4571c`), and the inside a `dock-tower-*` house row climbed by its
stairs to a deck at storey four, twelve tiles up, open `onto_dock` to the cars
and the gangway (`91e2a6e1`). Each dock is a one-building outpost row with a
street to the highway. Left: the shape is still picked in code by
`structures::shape_at`; the dock rows should name it and `structures::all()`
read it from them.

## 3. The network: berths, stations, more docks, more places

Done:

- Berths (`8b3682b6`): every dock tower has two, on its north and west faces,
  and a ship ties up at the one square to its way in.
- Docks are rows (`503294e6`): `airship::docks()` is every `dock-tower-*` lot
  of a settlement row, its shape its row's; a route names its stops by row.
- The round and its ships (`a8eb283a`): Eastreach, Thornwell and Westbrook
  docks by three generated towns; the Long Field round calls at five towers
  with two ships half a lap apart. Each leg is a curve out along the berth it
  leaves and in along the next, flown at an even pace by length, so a ship
  lines up well out and never pivots at a mast: the traffic controller, in
  closed form off the clock.

Left, as first planned:

1. **Ships and routes as data.** A route is a loop of stops, each a dock and a
   berth; a route flies one or more ships, each offset round the loop in time.
   `course` is asked per ship; the vehicle entity is one per ship. Two ships
   never hold one berth at once: a route's offsets are spread so its ships are
   never at one stop together, and two routes through one tower take its two
   berths.
2. **Docks from the world.** The dock list is built at start-up, once, from
   the baked rows (the Long Field, the Meadow for Rareford) and the generated
   places in the realm round the start: every town gets a dock tower and every
   city a station of three, six berths. A dock stands just outside its
   place's site, on open level ground by its road, so it never takes a lot.
   The realm is bounded so the tower list stays a list.
3. **Routes from the world.** Each town flies to its nearest city and back;
   the cities and Rareford are one loop, the realm's royal route.
4. **More places.** Raise the odds of towns, villages and cities in
   `settle::kind` and `settle_gen::CITIES`. Raising them showed three
   generator faults -- a road fording water, a road with a gap, a village
   with no houses -- which are fixed first.
5. **Stations.** A city's dock row of three towers, six berths, once a city
   stands within the realm; Rareford's beside the Meadow.
6. **Names.** Generated towns have none yet; their docks carry placeholders.

## 3a. Docks from the world: how (agreed 2026-10-12)

Towns now stand a province apart and scattered (`af3711e1`, `fe84cd16`), and a
ship flies at three times a run (`4f8a0564`), so the hand-placed dock rows
stand in fields. Agreed with the user: a realm of about 1,500 tiles round the
spawn; each city's loop calls at the towns near it, and one royal loop joins
the cities and Rareford; placeholder names are a hashed name with the
coordinates, e.g. "Ashwick (12, -4)", its dock "Ashwick Station".

The shape, so nothing recurses:

1. **Two lists.** `baked_docks()` is today's rows-only scan; `generated_docks()`
   is placed over the realm; `docks()` is both, so `all()`, routes, berths,
   lifts and the client's `bake()` see every tower. The start-up survey
   (`BuiltIndex::world`) and `settle_gen::clear_of_docks` read the baked list
   only. Generated docks are never added to `settlement::settlements()`: the
   ground, the sites, the roads and house numbering all read that list, and
   placing a dock reads them.
2. **Placing.** From `kept_site`, the town's way in and the ground, under
   `generated::blind()`: just outside the site by its road, clear of roads,
   gates, water and every site. A town gets one tower, a city a station of
   three. Each is an in-code outpost layout (tower lot at (1,4), "the way up"
   street at (4,0,3,4)), as the baked rows are.
3. **Attached to its town.** The tower lots and street are appended to the
   town's generated `Place` row, so interiors, `Building` entities and the
   client's drawing come as for any generated house; `add_tower` files the
   core. Lifts and decks (`storey_at`, `stands_on`, the car floor) also ask
   the generated places' towers.
4. **Routes from the world**, a `routes()` built after `docks()`.
5. **Walked to.** `journey::place_at` knows generated docks; roads are never
   worked out from docks, which keeps the net free of them.
6. The stranded hand rows go; the Long Field's, the Meadow's and Rareford's
   royal station stay.

## 3b. Bigger towers, not more of them (agreed 2026-10-12)

A place has one tower (`stations.rs`); two towers side by side make no
sense. A busy place grows its one tower instead:

- **Piers.** Covered piers run out north and west from the tower's deck at
  deck height, each holding berths along both sides, so every hull lies behind
  the tower from the camera and one lift serves them all. A tower grows 2 ->
  4 -> 6 -> 10 berths by lengthening a pier or adding one.
- **Berths from the routes.** A tower has as many berths as the routes
  calling at it need, plus spare for ships arriving together: a hub city on
  many loops grows to 6-10, a quiet town keeps 2.
- **No collision is left to chance**, all closed form off the clock: each
  route cruises at its own height above every tower, so crossing ships pass
  over and under; a leg bends round any tower it does not call at; and the
  ships' offsets round their loops are spread so two are never in one place
  at once, as two are never at one berth today. Done (`9a38097a`): legs bend
  round towers they pass within 300 of; crossing routes fly lanes two tiles
  apart; laps are whole minutes and routes sharing a tower call at it at
  different seconds of the minute. Left: lifting a leg over the highest
  ground it crosses (workspace-d4).

The hand-made stations (Thornwell, Highcastle) go with the other stranded
rows.

## 3d. Wider towers, not piers (agreed 2026-10-14)

Two ships tied up at a tower's north and west berths touched at its north-west
corner, and one coming in or going out passed through the other. Piers were
dropped: a ship never comes about at a mast, so one beside a pier comes in
through the tower or leaves into it. Instead every tower is wider, and its two
gangways stand at opposite ends of their faces (the north's at the east end,
the west's at the south), so the two hulls and the bands they fly in and out
along lie a whole core apart. Towers are 16x16, 15x14 and 14x14; nine either
way is the least that misses at all, thirteen keeps `BERTH_CLEARANCE` (four
tiles), and fourteen keeps five and a half. `no_two_hulls_ever_touch` samples
every route over two laps; `a_towers_two_berths_and_their_ways_in_stay_clear`
asks it of every tower whichever way each ship lies. Two berths remain the
most any tower needs: no route set today ties up more than two ships at one
tower at once.

## 3c. Crews (agreed 2026-10-12)

Two goblin engineers (`docs/npcdb/goblin-engineer`, tagged `crew`) ride every
ship, and two keep every dock tower, one at each berth. Counted off
`airship::ships()` and `airship::docks()` in `rareicon_world::crew`, never
placed by hand, so a new route or tower is crewed by existing; a station's
keepers follow its berths. The server raises and holds them (`crew.rs`).

Next: dialogue. A tower's keepers say which ships are due in and where those
tied up are bound, and a ship's crew its next stop, all read off the routes
and the clock as the ships themselves are.

## 4. The hold

The hatch stair down to the hold floor (2.9 tiles below the deck), a second
deck level on the vehicle's `Deck`, and an opened view of the ship while a body
is below: one more render layer with the deck and gates left out. Companions
follow down as they do a house's stair.

## 5. Reach reads components, not position

Every reach check guesses a body's floor from where it stands (`storey_at`),
which never says aboard. `reachable` patches the landing of a blow; targeting
and chasing still pick bodies aboard and swing at nothing. Make `apart` and the
AI target filters take each body's own `Storey`, then drop the special cases.

In part, 2026-11-21: `brawl` and `conduct::decide` measure by kept storeys
(`structures::apart_kept`, `combat::Levels::apart`).

Done, 2026-12-17: `reachable` is gone. `Level::fights` decides by height and
`floor_between` alone, and both landings of a blow ask it of each body's
position and kept storey. A bolt from a tower's deck no longer lands on the
ground below, as no swing did.

## 6. Art follow-ups

- Reflections: `reflection.png` and its wings are still the undecked ship. The
  `--mirror` option that made them is not in `render_ship.py`; add it back and
  re-render at 320 a cell.
- Gangway planks are square kit planks laid on a diagonal; a long plank piece
  along the gangway would read as one bridge.
- Optional: the gates swung open over a few frames as the ship settles, packed
  as poses the way the wings are.

## Not doing

- Carrying riders by a vehicle's previous pose stored on its entity. The
  time-based rule is rollback-safe and already one shared function; a stored
  previous pose would have to be rolled back with the body.
