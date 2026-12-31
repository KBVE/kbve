---
audited: 2026-11-26
status: partial
issues: [118]
---

# rareicon War Sim

Tracked in #118.

A real-time strategy mode: command an army on a field, gather, build, and fight
on custom maps. Rareicon's own world, units and art, in the genre rather than a
copy of any game. Asked for by the user 2026-11-05.

## Decisions

- **Commander only to begin with.** Dropping into one unit stays a later option.
- **One simulation.** War runs on the server's rules, hosted in-process as Solo
  is, so an order is a message and a lobby can carry a match later.
- **Reuse before new.** Soldiers are the watch's bodies and conduct. Marching is
  moving a squad's beat. A side lives on `Soldier`, so soldiers of two sides are
  foes to `near`, `decide` and bolts without a second set of rules.
- **A side is commanded by a link or the marshal.** A link commanding a side is
  the only one whose orders move it; a side nobody commands gets the marshal. A
  player who arrives takes the first free side, so a joiner relieves the marshal.
- **A side has three generals on the field.** The commander's own body and its
  two party companions, or stand-ins raised at muster for a side with no link,
  whose places a joiner's bodies take. Each leads a third of the squads and stands
  behind them. They fall as any body does. A squad whose general is down fights on
  and takes no new orders: `war::Leaderless`.
- **The commander is a god view, not a body.** The camera rides nobody: `steady`
  in `game/net/war.rs` holds it on a free place over the field while the
  commander's own body walks with its army. Stepping to a general is a shortcut
  that takes their squads and jumps the view to them, and no possession: a body
  keeps `Driven` only because sight and the client's markers hang off it, and
  `Soldier` on it says nothing is steering it.

## Phases

1. **First battle (built).** One field, drag to select, right click to march,
   pan the view, a tally, an end.
2. **A real enemy (built).** Two sides, soldiers fight soldiers, each side's
   orders its own, a marshal that comes for you, and a march that pulls a soldier
   out of a fight.
3. **Scale.** Measure with `BENCH_SCENARIO=battle`: pathing, frame budget and
   replication at hundreds of units.
4. **Economy and building.** Workers, resources, barracks, training.
5. **Skirmish AI**, then matches over a Steam lobby.
6. **Maps.** One format from the first hand-made map; the editor is a tool over
   it, and Workshop sharing comes after.

## Known kinks in the battle

- The marshal has one plan: each squad at the nearest foe not already crowded,
  and a general's last squad back to them when a foe comes near.
- Both armies wear the watch's kit. A ring under each soldier's feet says whose
  it is, `theme::OURS` for the commander's side and `theme::DANGER` for the
  enemy (`net::war_marks`); a kit of each side's own is still to come.
- A general has no look of their own yet: a name over the head tells one from a
  soldier, and the one acted for is outlined.
- A side is the link's, not the player's: one who reloads comes back on a new
  link and takes whatever side is free, which matters once a lobby carries a
  match. Worse now: the generals of a link that goes are gone with its bodies, so
  its squads turn leaderless and the marshal cannot take them up.
- A squad routs on its heart (`rareicon_world::heart`, docs/battledb's `heart`
  row), drained by losses and by blows from behind (docs/ruledb's `rear-blow`,
  which also lands them harder), and rallies once let be. A broken soldier runs
  for its `Home`, `war::ROUTS_TO` behind its place at muster, not behind where it
  was marched. A side has lost, for good, once no more than `heart.yields` of its
  muster still stands unbroken. Nobody chases a rout past a stance's leash, so
  marshal against marshal, a rout is a pause for both sides: `BENCH_SCENARIO=muster`
  (2026-11-17, `BENCH_WARMUP=0`) has the lines meet about 15s after muster, squads
  of both sides breaking from about 75s, and the loser near a quarter at about 300s,
  longer than the fight to the last before it. Three causes were found and fixed
  (2026-11-17): the old under-half rule kept a war's squad at two of five falling
  back for good, since its dead never rise, so heart alone now decides; squads on
  one foe stood side by side mostly out of reach, so the second and third now take
  its flanks and the fourth its back (`array::pressing`); and the marshal kept
  whole squads chasing one broken straggler across the field, so it goes for a
  rout only once nothing else stands. The same bench now decides the war at about
  70s after muster, three seconds after the first soldier falls: both lines grind
  down evenly, then one cracks. Marshal against marshal that is close to a coin
  toss. Whether a rally should cost something is open.
- Fights are long. Three real musters, the marshal on both sides
  (`BENCH_SCENARIO=muster`): lines meet about 10s in, the first soldier falls at 51
  to 71s, half are gone at 180 to 227s, and a side is gone at about 260s, with 20
  or so of the winners left. Before, one run: 59s to a first fall, and 9 of 60 gone
  at 270s with no end in sight. Pace is to be tuned.
- Two armies with no general left, standing apart with stances that come back,
  stand for good. An aggressive leaderless squad looks anywhere for its fight, so
  it takes a commander's choice to get there.
- A side sees only what its own see (#8, 2026-11-17). A commander's link is
  sent no cells: every body of its side (`SideRooms::ours`) and every enemy
  body within docs/battledb's `sight.reach` of one of its own on its feet
  (`SideRooms::seen`, marked by `war::spot` four times a second, kept until
  `sight.slack` further). The view pans anywhere and the ground is always
  drawn, but what is not seen is never sent. A link that leads nothing keeps
  the nine cells round its view. The client greys what is not seen (`iso::shown`'s
  fog grid) and keeps a ring where each enemy squad was last seen, for 45s.
  A side's last squad rides out as outriders (docs/battledb's outrider row,
  `war::outriders`): further sight, a faster walk, half a soldier's health.
  They do not sleep far from everybody, as no soldier does. When they see the
  enemy their commander alone is sent a `WarSighting` (how many, about where),
  shown under the tally with a ring for `heard_for`. Go-and-come-back waits on
  #6's standing orders.
