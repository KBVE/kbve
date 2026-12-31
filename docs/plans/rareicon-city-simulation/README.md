---
audited: 2026-11-26
status: partial
issues: [121]
---

# rareicon city simulation

Tracked in #121.

Where the people of the realm are, and why, as a simulation rather than a set
of walkers. Agreed with the user 2026-10-14.

## The one rule

**Who is where is a function of the clock, the place and what players have
changed.** A resident's position is never stored step by step: it is worked
out from their schedule and the hour (`goal(now)`), so a place nobody is near
costs nothing and is exactly right the moment somebody arrives. What players
change (a resident killed, a house burned, a job taken) is kept as a delta and
applied when the place is next worked out.

Everything below has to keep that rule. A feature that needs a resident to
remember where it walked has to become a schedule instead.

## Done

- Generated places are peopled while streamed (`8611e02c`): squads by tier, a
  household per house, tradesmen at the furniture their trade is worked at,
  dressed in their rows' items, bodies from `squads::LOOKS`.
- A villager's day rides on the body (`villagers::Lives`), so hand-made and
  generated people are walked, woken and spoken to by one rule.
- Dormancy, the shared near index, conduct, figure baking.

## 1. Households fill the beds

Today a house gets one resident however many beds it has, so a generated city
held 68 people. A house's household is sized by its beds: every bed has a
sleeper. Trades stay one per place until 3.

## 1b. Room to live: places that can grow

A place holds as many people as its houses have beds, so how big a place is
decides how many live there. Growing a place, or adding a bigger kind of
place, must never mean hunting down numbers that silently have to agree.

Done:

- Deep houses that sleep four (`5a4e0d31`): `longhouse` and `merchant-house`
  in `docs/mapdb`. A town's and a city's houses are weighed by their beds as
  well as their storeys (`Shape.by_beds`): a place's houses are bounded by its
  street fronts, and a deep house holds more people to a tile of front.
  With 1, a generated city went from 68 people to 109.
- One source for how far a place reaches (`b55b8936`): the road network's
  spill, the regions `generated::find` looks round a tile and the neighbours
  a site is checked for overlap against all follow `settle_gen::MOST_REACH`
  (the furthest any tier reaches from its node) less `settle::NODE_INSET`. A
  test holds every tier to it.
- Farm fields (`18c12c4b`): a belt of field lots round a town's and a
  city's streets (`Shape.fields`, counted in `MOST_REACH`), a farmhouse at
  the head of every second, its plough making it a role of its own
  (`Role::Farm`). Every building with a trade's piece is staffed
  (`83937207`), so every farmhouse has its farmer without a
  `staffs-every` tag.
- Tiers as data (`576d7320`): each tier's shape is a `docs/mapdb` row
  (`tier-hamlet`, `tier-village`, `tier-town`, `tier-city`, a
  `place_tier` section on a `settlement` row whose `sub_kind` is `tier`),
  read once per process. A place's reach, streets, houses and what it
  cannot do without are the row's; code keeps the rules that lay them. A
  new kind of place is a row and a `Tier` variant naming it; `MOST_REACH`
  stays a constant, since the lookups it sizes are, and a test holds it to
  the rows.

- Places that grow, the figure (`82845e06`): a generated place that
  thrives, every house lived in and taking another household in (5), for
  the town charter's `grows-after-` days without a break grows a tier, a
  hamlet into a village, a village into a town (`figures::Thriving`,
  `Tier::grows_into`). It grows only on ground it has room on: where
  `settle_gen::site_at` allows the bigger site and over no neighbour's kept
  site (`generated::room_to_grow`), so nothing laid out round it changes.

- Both ends lay a grown place at its tier (this change): a growth is a
  `generated::Grew` the server replicates, which each end follows into its
  own estate (`Estate::apply_growth`, `estate::change_growth`), so the
  estate's stamp moves and everything kept by it is made again.
  `kept_site` reads the grown site from the estate; a place laid before
  its region grew is not `laid` or `is_laid`, so the workers lay it again
  at its new tier off the frame, and a streamed place is spawned again only
  once they have (`stream`'s `regrow`). Caches keyed by region alone are
  keyed by the estate's stamp (`find`'s homes) or the place's site tier
  (houses raised). A `Regrown` names the old layout's houses whose lot no
  longer holds the same building where it stood; the server lets those go
  (`Beds::forget_moved`, purses, hauls), and a household whose lot still
  stands keeps its home.

- The roads stay where they were routed (this change): the network asks a
  region's site as the world was made (`generated::site_as_made`), never
  its grown one, and a grown place lays its lots round the ways as they
  run, as any place does. Routed round the grown site, an end that laid a
  province after the growth routed its ways apart from one that laid it
  before, and the places laid round them apart too; re-routing them on
  both ends would lay every neighbour within the ways' reach again. A
  test holds the ways and the grown place's houses to it.

- A place that empties shrinks back (this change): a grown place with
  more of its houses standing empty than lived in (`Figures::wanes`) for
  the town charter's `shrinks-after-` days without a break shrinks a tier
  (`figures::Waning`, `Tier::shrinks_into`), never below the tier the world
  made it at; back at that tier it is no longer grown
  (`Estate::apply_growth`). The server keeps one `Grew` a place and changes
  its tier in place, so an end that joins late follows the tier a place
  stands at now, never its steps in an order of its own.

Next:

1. A town grown past its tier's houses, once growth has been played. A town
   never grows into a city (`Tier::grows_into`), so this is the user's call:
   let a thriving town grow into a city where it has room, or send the
   households it has no house for out to the nearest place that draws them.

## 2. A commuter belt round the capital

The villages near the capital grow (settle_gen density and tier as data, by
distance from the capital), and some of their people work in the city.

A commuter's day is still a schedule on the clock, with legs:

1. at home until they must leave;
2. walk to their village's dock in time for a ship of a route that calls at
   the city's station: the airship timetable is closed form
   (`airship::course`), so "the next departure after hour h" is computed, not
   waited for;
3. aboard: on that ship's deck, carried with it as the crew are;
4. off at the city's station, walk to work; the same back in the evening.

Which residents commute, and from which villages, is data: a share per tier
and distance in the mapdb rows, not code.

Done:

- Who commutes and where they are, as a rule (this change): a tier row's
  `commute_share` of a place's households, thinning to none at
  `commute_reach` tiles from the capital (Rareford, the realm's), work in
  the capital. Hamlets 30 and villages 25 in a hundred, out to 480 tiles,
  about three and a half hours each way on foot. Which of a place's people
  is rolled off its region and their number; they take the `commuter` row
  and a door of one of the capital's houses that offers something
  (`rareicon_world::commute`). `commute::whereabouts` answers where one is
  at any hour: at home until their `work` stop, then on the
  `transport::trip` there (on foot, or whatever ships get them in sooner),
  at work, and on the trip back from their next stop.
- Commuters walked and seen where the clock has them (this change): the
  server counts the belt's commuters on a worker once players come
  (`commute::belt`, `commute::of_region`) and raises them itself, not
  their place, which leaves them out when streamed. Woken, one on the way
  is a `trips::Travelling` on the very journey the clock reads, ships and
  all (`Errand::Commute`); at work they stand at their door in the
  capital; asleep they are kept where `Villager::goal` has them, so a
  player on the ship or in the capital wakes them there. A place laid out
  anew at a new tier has its commuters counted again.

Next, the user's call: the belt's own villages laid denser or bigger by
distance from the capital (the first sentence above). It changes which
generated places stand near Rareford, so houses already bought there would
move under their owners; options are to leave the map as laid and let
growth (1b) fill the belt, or to change `settle_gen` density with a plan
for owned lots.

## 3. Presence: bodies are where the clock has them

Done for commuters (with 2 above): a body by its stable identity, raised
once and kept where the clock has it, woken wherever a player is.

Done for trips' travellers ([6]): a journey between places, an inn's runner
or a replacement scout, is afield (`trips::Afield`): the realm holds its
body, not its home place, so the place streaming out does not take it off
the road and a place streaming in does not raise it twice (one rule with
commuters, `villagers::kept_by_the_realm`). A journey with no body is raised
where the clock has it (`trips::raise_afield`), a scout under a squad of its
own until it reaches its town's. Home again it is handed back to its place
where that is streamed and let go where it is not, its place raising it as
any resident (`trips::come_home`). Hauls stay with their place, which they
never leave.

Done: who is in a place now, as against who lives there
(`commute::present`, a place's `Figures::present`): its people less those
the clock has away (a commuter on the way or at work) and those afield on a
journey, with the commuters at work in the capital counted there. Reckoned
after each haul look, once the figures are read (`places::count_present`).
Nothing reads it yet: raids, trade and the faction wars ([5]) are to.

Next, visitors by schedule (design, not yet built). A visit is a day-off
journey as a commute is a work-day one: on a day off a share of a small
place's households, rolled off its region and their number as `commutes`
is, take their square hours at the square of the nearest bigger place in
reach, their market. The share and reach are the tier row's, as
`Tier::commute` is. `visits::leg(villager, now)` is `commute::leg` keyed on
that market and the day off, and `commute::present` counts its arrivals in
the market town and its departures out of home, so the figure and the
bodies follow one rule. Bodies are raised by the market, not the realm:
each town keeps, laid once on a worker as the belt's census is, the
villagers who come to it, and raises those its clock has there or on the
way when it streams in. Passengers aboard a ship near a player are the
travellers whose `Stage` has them aboard that departure, commuters, visitors
and `trips::Afield` alike. Owner's call before it is built: whether a
visit stays a market day, and which tiers send and draw.

A body exists where its schedule puts it now, not where it lives. A streamed
place raises its residents who are home now **and** the visitors whose
schedule has them there now; a ship near a player shows the passengers its
timetable has aboard. A body's identity (home place, number) is stable, so the
same commuter is the same person in their village at dawn and in the city at
noon. Crossing between places is the clock moving them from one census to the
next, not a body carried across.

## 4. Shifts and rotas

A row's schedule becomes a rota: which days on, which shift (day, evening,
night), as data. Scouts keep a lighter night watch, the inn runs late, the
bakery starts before dawn. Still a function of the clock.

Done (2026-10-28): a row's `routine.days_on`/`days_off` is its rota, each
of a row a day along from the last; on a day off the working hours go to
the square, and what a trade makes and a gatherer takes count only days on
(`villagers::Rota`, `make::days_worked`). The craft trades work five days
and rest one; the food trades work every day. Shifts were already the
stops' hours: the baker starts at five, the scouts walk a night beat.

## 5. Places as figures

Each place carries slow figures (population present, food, wealth, watch
strength, damage) updated rarely while nobody is near and continuously when
someone is. Raids, trade and the faction wars read these, never every body.

Done (2026-10-28): people, households, hunger, food and coin
(`rareicon_world::figures`), read at each haul look while a place is
streamed. A hungry place loses households and a fed one draws them, by the
town charter's tags (economy plan 11). Watch strength too: the posts a
town's squads keep, less those whose keeper is still on their way
(`Places::keep_watch`). People present (3). Damage waits on something that damages a place:
raids and sieges, with the faction wars' next layer.

Done: a raid (#341 item 1, `server/src/raid.rs`). Every `raided-every-` days
of the town charter, at noon, a band of `raiders-` gathers outside one town
that keeps a watch, walks in, fights whoever of the watch is nearest, and goes
back out if it is not beaten. The town is kept awake for it with no player
near. One raid at a time, and a server started again forgets the one under
way. `raid::choose` picks the town, each in turn for now.

Next, the owner's call: whether a raid goes for emptier towns or fuller ones,
and what it assumes of a town never looked at. The rule goes in
`raid::choose`, which runs after `places::count_present`. A damage figure and
how it mends follow it.

## 6. Trips between places (agreed 2026-10-15)

A body leaves its place for work, never to wander. The first two reasons:

- **Replacement.** A posted scout is killed; its place's watch (5) is a body
  short, and the nearest place with one to spare of that row sends one. It
  travels and takes the post; until it arrives the post stands empty.
- **Supply.** An inn's food (5) runs low; one of its household goes to the
  nearest place that sells food, the city, and back. The stock rises when
  they get home with it, not when they set out.

More are experiments, added as rows rather than code.

### A trip is a schedule

`Trip { who, from, to, set_out, purpose }`, where `who` is the stable identity
of (3): home place and number. Its legs are closed form, like a commuter's
(2): the walk to the dock, the next departure after reaching it
(`airship::course`), the flight, the walk from the far dock. `where(trip, now)`
answers where the body is without anything having ticked, so a trip through
dormant country costs nothing. Near a player, the awake part of the journey is
walked by `transport::passage`, the same rule a left-behind ally rides by, and
a body that wakes mid-journey is put where `where(now)` has it, as dormancy
already does.

### Safe and cheap

- Decided when a place's figure crosses a mark, not polled: a few trips a
  place an hour at most, and no more travellers on a departure than the ship
  has room for.
- A missed ship or a blocked way gives the next departure, worked out again;
  a traveller never chases a ship.
- Only trips under way are stored, a few dozen bytes each.

### Where it is kept

In the server's memory, with the rest of what players have changed. Offline,
the game is the server running in-process, so that is the same memory and the
same rule. Not SQLite on the client: that would be a second copy of the
simulation, free to drift from the server's. When the world is persisted,
trips go with it.

### Arrival is a census question

A body counts in exactly one place at a time: its home until it sets out, the
trip while it travels, the place it went to for as long as its purpose keeps
it there. A replacement stays for good; a supply runner stays until it sets
out home. A place's figures (5) change on arrival: the watch is whole again,
the inn has its food.

### Order

1. Done (`6bbc91ae`): `transport::trip`, a `Trip`'s `Plan` and its `Stage`
   at any hour, tested against the timetable.
2. Done (`f3c11444`): a scout killed at its post is sent for from the
   nearest city (`trip::muster`); the same body rises there, rides, and walks
   in. Server `trips`: `Journeys` keyed by whose, raised again mid-journey by
   an observer, carried along by the clock while asleep, set out again when a
   ship is missed.
3. Done (`597d9252`): an inn's `Larder` (`stock`), eaten through by the day;
   below a third the inn's own worker fetches from the city (server
   `supply`), and it fills when they get home. A runner nobody watches, or
   with no body at all, runs by the clock (economy plan 13).
4. Commuters (2) on the same `Trip`, once villages carry their share as data.

## Performance to keep in step

Measured with `moon run rareicon:server-bench` (`BENCH_SCENARIO=event`) and
`moon run rareicon:game-soak`, before and after each step.

- Done (`1ccad6868`): squads and crowds route as groups, a squad's bodies
  sharing one look down their field a tick. Measured 2026-12-17 on an M4 Max:
  `navigate` in a `clash` of 500 soldiers is 0.61ms mean, 1.5ms p99, under a
  tenth of the 33ms tick; routing the rest of a squad as its leader waits on
  a bench where it is the cost.
- Done (`295dcb4f3`): routes are read-only during the tick (`Res<Routes>`,
  spreads budgeted by atomics), and `navigate` steps its bodies on every
  thread at once.
- Done (`b2b862dcb`): places wake over several ticks, nearest first,
  `WAKES_PER_TICK` (32) a tick. `doze` itself is under 1ms worst either way
  (`event`, with and without `BENCH_N=400`); a woken body's cost lands in
  later systems, `navigate` most. Against waking everybody at once, in the
  quieter runs the `event` bench's `wall_worst_ms` was 4.6 and 5.0 for 10.9,
  and 2.4 for 4.8 with `BENCH_N=400`, but the same machine under other
  sessions' builds gave spikes of 25 to 500ms to both, so 32 is not tuned
  yet: run it again on an idle machine before changing it.
- Replication priority: what is near a player every tick, the edge of their
  view less often.
- Ambient crowds the client generates from a place's seed and the clock, never
  sent, for events: the server only simulates people who can be dealt with.

## Not doing

- Storing positions or paths per resident.
- A second copy of any rule for offline: the offline game is the server.
