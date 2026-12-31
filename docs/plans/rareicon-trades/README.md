---
audited: 2026-11-26
status: partial
issues: [114]
---

# rareicon primary trades

Tracked in #114.

The raw goods every chain starts from, gathered by villagers who walk out
and work the land as a farmer works a field. City-sim gap 3, asked for by
c5 for the user, 2026-10-18: miners at pits and veins, a woodcutter at the
lumbercamp, hides for the tanner, and a miller turning grain into flour, so
the smith and the tanner have something to work and the baker bakes from
flour.

## The rules it keeps

- From `docs/plans/rareicon-economy`: goods are conserved. A primary trade
  takes from the land (a tree, a vein, a herd), never from nowhere, and
  what it takes is gone from the land until it grows back by the clock.
- Gathering is the server's `job::Job`, walked by the one walker
  (`navigate`), swung with `Toiling`; what each spot comes to is the trade's
  giver's, as `farm.rs` gives the farmer its rows. A trade nobody is near
  settles by the clock.
- A villager fells and mines by the same rules as a player: a tree's
  regrowth (`props::grown_at`), a stone's two days (`overlay`), the yields
  in `rareicon_world::yields` and professiondb. One rule, never two.
- Tuning and buildings are rows; who works where is `works-in-<building>`.

## Order

1. **The miller.** A workshop, not a gatherer: `makes-flour`, `uses-grain`
   at the mill City Expansion added. The baker then uses flour. Data and
   tests only.
2. **The woodcutter.** Works from the lumbercamp: walks to the standing
   trees nearest it outside the town, fells one (`Deed::Chop`, the tree's
   own blows), and brings its logs into the camp's stores; the stump grows
   back by the clock. Logs go on to whoever uses them.
3. **The miner.** Works from the mining pit: walks to the stones nearest
   it, mines one (`Deed::Mine`), and brings in what the stone's node rolls
   (iron and copper ore, stone). The smith's iron ore is hauled from it.
4. **Hides.** A herder at a byre keeps cattle and sheep: a primary trade
   that makes hides and wool by the clock, as the henwife makes eggs, until
   herds walk. Later, a hunter whose kills are the beasts the world spawns.
5. **Where the world puts them.** Generated places raise a lumbercamp
   beside woods and a pit beside stone, as farms beside fields.

## Done

1. The miller grinds (`8eaaef21`); the baker turns to flour once the laid
   towns have mills.
2. and 3. Gathering (server `gather.rs`): a row tagged `fells` or `mines`
   makes its villager a `Gatherer`, given in its working hours the nearest
   standing tree or stone out of town within 32 tiles of its work that no
   job or companion has claimed, as a `Job` (`JobKind::Fell`/`Mine`). What
   it fells or breaks pays as a player's would (`payout::earned_by`, a
   stone's node rolled by `payout::node_goods`) into the stores of the
   house it works in, and the ground forgets it until it grows back. Waits
   on City Expansion's woodcutter and miner rows and buildings to be used.
   A laid town's gatherer nobody is near gathers by the clock (`654b07d1`).
4. Hides and wool: the herder at its byre (City Expansion's `8113da8f`)
   makes them; the tanner's hides and the weaver's wool are hauled from it.
5. The weaver makes the chandler's linen from wool, the wandwright its
   wands from logs.

6. Tools (user, 2026-10-18: villagers need tools to gather, treated the
   same as a player): a gatherer works only with the tool for its deed in
   hand, by the player's own `Held::suits`. It takes the tool from its
   house's stores into its `Wearing`, puts it back when its body goes, and
   gathers by the clock only while the house holds one. A lodge or mine
   head is first found with one, and one with none in store or in hand is
   sent one by porter: the smith's forged picks and axes. A made or bought
   tool is the garment held (`Item::of`).

7. Tools wear and break (user, 2026-10-19: "treat them all as entities
   at the core"): one rule over every body. Each blow that counts, a
   player's, a companion's or a villager's job, is a `tools::Struck` on its
   body, and wears the tool in that deed's hand (`Held::hand`) by one; at
   its row's `durability` in blows it breaks out of the hand
   (`Wardrobe::strike`), and the body is stood down as a player's swing is
   refused. Clothes still wear by the clock (`items::age_kit`, shared by
   the client's `Worn`), tools never. Work done by the clock wears the tool
   in store by the blows it takes (`tools::wear_in_store`). A haul carries
   each tool as it is (`Haul::worn`). The farmer sows only with a hoe,
   taken from the farmhouse as a gatherer takes its axe; any house whose
   work wants a tool (`tools::wanted_by`) is found with one and sent one.

## Owners to keep told

- Buildings, their pieces and trade rows: City Expansion.
- Walking, jobs among crowds, and companions' `labour.rs`: c8.
- Stores, stalls and payout: a2.
