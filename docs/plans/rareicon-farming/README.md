---
audited: 2026-11-26
status: partial
issues: [127]
---

# rareicon farming

Tracked in #127.

Fields that grow something you can see, a farmer who works them, and a
harvest that is what fills the farmhouse's stores. Agreed with the user
2026-10-17, after the economy (`docs/plans/rareicon-economy`) left the
farmer standing at a plough indoors while grain appeared in its barrels.

## Where it stands

- A field is a `garden` ground: the same furrows and greens baked into the
  ground on every tile, all year. Nothing says which farm it is.
- The farmer works at the `plough` piece in the farmhouse store; `makes-30`
  a day of grain, greens, apples and carrots lands in the farmhouse's
  stores from nothing, worked out by the clock.
- The clock has a twelve-day year whose growth stops in winter
  (`clock::GROWTH_RATE`); trees grow in stages by it, the same on both ends.

## The rules it keeps

Everything is a function of the clock and what players changed: a field's
stage is worked out from the day, never ticked; client and server agree by
computing it. Layout is data (`docs/mapdb`), rules live once in
`rareicon_world`. A field's art changes only when its stage moves, re-laid
off the frame thread, never per frame.

## Order

User, 2026-10-17: "we should make the farming part of the ECS, it should be
closer towards a farming simulation, allowing different types of crops, but
we start with a couple basic ones right, like wheat", and fruit from trees
that are harvested rather than cut down.

1. **A field names its farm.** An optional `farm: '<lot id>'` on a garden
   ground row (`GroundArea.farm` in `kbve/map/v1/layout.proto`, additive);
   the registry refuses an id that is none of the row's lots, and a test
   holds every named farm to a building that works a plough.
   `farming::fields_of(house)`. Generated places pair a field with its farm
   by construction, from `settle_gen`'s `Belt`.
2. **Crops are data.** A crop is a `crop` block on its plant's `docs/itemdb`
   row (additive in `kbve/item/v1`): the seed it is sown from, what it
   yields and how much a tile, the days it takes to ripen at full growth,
   the days of the year it may be sown, and its art. Wheat first (sown from
   grain, yields grain), then cabbage and carrots.
3. **Farming in the ECS.** A field is an entity while its place is
   streamed, as a building is: `Field` (its farm, its tiles) and `Crop`
   (what is in it and when it was sown; or fallow). Systems sow a fallow
   field in its season from the farm's seed, ripen it by the clock and
   `clock::GROWTH_RATE` (a `Growth` stage written only when it moves), and
   reap it ripe into the farmhouse's stores, by the field's size. What a
   field holds is kept server-side by field, as a store's goods are, so a
   place streamed again finds its fields as they were, and a field nobody
   watched is worked out from when it was sown. `makes-<n>` stops minting a
   farmer's produce: the farm makes what its fields yield.
4. **The farmer works the field.** Sowing and reaping are the farmer's work:
   its work spot moves out into the field being worked, along the rows (a
   spot by the hour, as a stallholder stands at a stall); otherwise the
   farmhouse.
5. **A field you can see.** `Field` and `Crop` replicate; the client pulls
   farm fields out of the ground bake (house gardens stay baked) and draws
   each tile by its crop and stage: bare furrows, shoots, green rows, ripe
   ears, stubble. Re-laid only when a stage moves, off the frame thread. New
   kit pieces in the next art pack.
6. **Fruit trees.** Some trees are apple trees: a tree kind that fruits in
   its season and is harvested for apples (`Deed::Harvest`), not felled;
   its fruit comes back by the next season, worked out by the clock as a
   picked flower is. Orchards are where a row plants them; a farm with an
   orchard has its apples brought in as a field's yield.
7. **Whose crop.** A town's field and orchard are its farm's: a player buys
   their produce and does not reap it; taking it can be theft later.

## Done

1. A field names its farm (`8d91a469`, `bed02637`): `GroundArea.farm`,
   `farming::fields_of`, generated belts paired by construction.
2. Crops are data (`7c7777ee`): `CropInfo` on an item row,
   `rareicon_world::crop`; wheat.
3. Farming in the ECS (`ff93dd1c`): `Field` entities under their settlement
   on every end, `Sown` on the server, server `farm.rs` sowing from seed and
   reaping into the farmhouse; the farmer grows wheat.
4. The farmer works the field: a server `Job` (`job.rs`) any body can be
   given, walked by the one walker (`NavSet::Decide` after `GoAbout`, a spot
   the walker stalls on given up) and swung at with `Toiling` (Till to sow,
   Harvest to reap); a `Worked` per spot is its giver's. `farm.rs` hands a
   free farmer a stretch of its field's rows to sow or reap, a seed out or a
   tile's harvest in per spot; a farm nobody is near settles by the clock.
   Later: a companion's claim hands its body a Job (labour.rs; ping c8
   before touching its claim and spurn paths), and other trades' work.
   Watch in play (c8): `crowd::jostle` can ease a farmer just out of reach
   of its spot, and a re-ask resets the blow timer; if farmers twitch at a
   spot without finishing it, keep the timer running within ~1.5 × reach.

5. A field you can see: `Sown` replicates (protocol `0040`, a paired cut);
   `farming::Look` says what each tile in row order is drawn as, fallow
   (`crop_fallow`), the crop's stage, or stubble, the same on both ends.
   The client leaves farm fields out of the ground bake and lays each as a
   mesh a chunk on a worker, again only when its `Look` moves; a kit without
   the crop pieces draws it a garden. Wheat's pieces and `crop_fallow` in
   `tools/kit` (`village.py`).

6. Fruit trees, partly (#127). `props::fruits`/`ripe` (!860): about one
   tree in six is an apple tree, in fruit days 6..9 of the year. A ripe
   one (Young or Mature, standing, unpicked this season;
   `props::ripe_tree`) is a server `Harvest` against its trunk tile: it
   pays `yields::apples` and is picked (`Overlay::pick`), not felled. The
   picked day is the server's alone, never sent or saved, so no protocol
   move; a restart puts the fruit back. Still open: the client drawing
   fruit and offering Harvest on a tree (art; whether the picked day
   crosses the wire), orchard rows, the farmer picking, the forager's
   `makes-apple` dropped once orchards bring apples in, and a town
   orchard refusing a player.

7. A farm for sale (`e13f42e7` and the commit after): a lot for sale keeps
   its trade, its worker lodged in a spare bed elsewhere and nobody sleeping
   in it; a farm's price adds its fields at `homes::HARVESTS_PAID_FOR`
   harvests of what they grow. Long Field's farmhouse is for sale. A held
   house's door opens for those who work in it, as for its holder's
   companions, so a bought farm's farmer still gets in. Its harvest is its
   holder's already: a held house's barrels are theirs.

## Decided

- User, 2026-10-17: a farm bought by a player keeps its farmer, who works
  the fields for the holder, paid a day's wage in crop out of its stores
  (server `wages.rs`). A farm's lot may be for sale with its trade kept: its
  worker placed, nobody sleeping in its beds; its doors will need to admit
  the holder's people (`Comer.player`).

## Owners to keep told

- Fields, farm belts and the garden piece: City Expansion.
- A villager's work spot and walking: c8 ("Rareicon Combat").
- Making, hauling and stores: this plan's author, with a2 for `stow.rs`.
