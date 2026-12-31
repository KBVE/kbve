---
audited: 2026-11-26
status: partial
issues: [124]
---

# rareicon economy

Tracked in #124.

Goods that come from somewhere and go somewhere. Agreed with the user
2026-10-17: close the town's loops end to end.

## Where it stands

A town looks busy and nothing moves through it:

- A barrel is filled once, when it is first looked in, and nothing but a
  player ever takes from it or adds to it. Crates, sacks and chests hold
  nothing.
- Workers stand at their oven, anvil or rack and make nothing.
- A stall lays out `restocks-<n>` of each ware a day from nowhere; a store
  brews its drinks back from nowhere; an inn's runner comes home from the
  city with food nobody sold it.
- Villager errands are walks; nothing changes hands and no villager pulls a
  cart.
- A shop has no purse. Coins paid in vanish, coins paid out are minted, and
  nobody is paid a wage. Prices never move.
- Villagers never eat.

## The rules it keeps

From `docs/plans/rareicon-city-simulation`: everything is a function of the
clock, the place and what players changed. A store is settled when somebody
looks (as `stock::Stock` is), never ticked; a journey is a `Trip`; a place
nobody is near costs nothing. Rules live once in `rareicon_world`, numbers
and recipes in `docs/*db` rows.

**Goods are conserved.** Past the primary trades (a field grows grain, a
pond gives fish), nothing appears: what a baker bakes was flour in the
bakery's barrel, what a stall sells was hauled to it.

## Order

1. **Every store holds.** Crates, sacks and chests take a `container` in
   their `docs/itemdb` rows, so the vessel rule (`vessel::squares`) already
   makes them stores. A cask rack: two casks a tile, one store.
2. **Goods as rows.** `grain`, `flour` and `bread` (and the market plan's
   apples and greens) in `docs/itemdb`, `bread` a `meal`.
3. **A trade makes.** A trade's npcdb row says what it makes and from what:
   `makes-<item>`, `makes-<n>` a day, `uses-<item>` one of each a thing made.
   While its worker is at work (their routine's `work` stops), the building's
   stores turn inputs into outputs, settled by the clock when looked in. A
   primary trade (the farmer) uses nothing. The building's stores are its
   vessels; what is made goes into them, what is used comes out.
4. **Restocked from goods.** A stall's, a store's and an inn's restock draws
   on goods brought to them, not on the clock alone: a stall with nothing
   delivered runs empty.
5. **Porters.** When a stall, a shop or an inn falls below a mark, the
   nearest store in the place holding what it sells sends a body with it: a
   `Trip` with a haul, walked by the one walker (`Navigating`), carried on
   the body and handed over on arrival. A load past what a body carries goes
   by hand cart, pulled as a player pulls one. The inn's runner to the city
   becomes the same haul between places.
6. **Purses.** A shop, a stall and a town keep coins (a place's wealth
   figure). A buyer's coins go into the purse; a sale to the shop comes out
   of it; a worker's wage is paid from it each day worked. Prices lean with
   stock: dear when short, cheap when full.
7. **Needs.** A household eats from its own barrels by the clock; below a
   mark one of them goes to market with the household's purse. An empty
   town goes hungry, which the place's food figure shows.

Each step is a commit (or a few), tested, played offscreen, and leaves the
game whole.

## Done

1. Every store holds (`f72a9116`): crates, sacks and chests take a
   `container`, and each kind of store is laid with its own goods by a
   `holds-<tag>` on its row (`vessel::kept_in`).
2. Goods as rows (`41b40aa8`): grain, flour, bread, apple, greens.
3. A trade makes (`330ee11b`): `rareicon_world::make`, settled in the
   server's `Beds` when a house's store is shown or stowed into. The farmer
   grows grain, greens, apples and carrots; the baker bakes and the
   innkeeper brews from grain; the smith and the tanner wait on ore and hides.
4. and 5. Restocked by porters (`aa1016f7`): server `haul.rs`. A trade short
   of what it uses, a stall at half of a ware a trade makes, an inn's larder
   low: the nearest house of the same place holding it sends its worker with
   up to twelve on an `Errand::Haul`; the goods land by the clock. A stall
   lays out of nowhere only what no trade makes.
6. Purses (`a8839fa1`): server `purse.rs`, a till a shop and a purse a
   house, a float and then only what changes hands; a porter's goods are paid
   for by whoever they are brought to; prices lean with the shelf
   (`stock::price_now`).
7. Needs: a household eats two meals a body a day from its house's stores
   (`make::Eaten`, settled with the making); below a day's food it is sent
   what its place makes to eat, paid for out of its purse.

8. Nothing from nothing (city-sim gap 2, 2026-10-18):
   - The farmer grows wheat, greens and carrots in its fields and makes
     nothing (`2730b5af`); a crop's yield counts as made by a trade.
   - An inn's runner comes home with what the city's houses had, paid for;
     a city's inn waits on its porters (`44f00085`).
   - A house's stores are first found with what it does (`make::seeded`):
     a farm half a harvest and seed, a trade two days' work, a household a
     day's food; anything else empty (`b289540f`).
   - The forager makes berries, mushrooms, herbs and wild apples, the
     henwife eggs and cheese (`d3605c63`), so every food a stall sells has a
     maker and is carried to it.
   - The physician makes the store's drink from herbs; a store holds only
     what is brought (`3cc52502`).
   A larder, store and stall are first found with what their place's
   trades made (`26b69f1c`). The weaver makes the tower chandler's linen
   from the herder's wool and the wandwright its wands from logs, so every
   ware anybody sells is made by somebody.

9. Between places: a house whose place holds none of what it wants is
   sent it from the nearest other place that does, within 600 tiles, by a
   worker of the house holding it. Long Field has no mine or byre, so its
   smith and tanner buy from Rareford.

10. One recipe (2026-10-18): a trade makes each thing by the ProfessionDB
    recipe a player at a station would (`e7e65a84`), quantities and all;
    `uses-` only where none makes it. Baking is from flour and milling a
    grindstone recipe, open to players. A trade short for one thing makes
    the next it can. The tanner stitches boots, gloves and pauldrons from
    its leather, sold at an outfitter's stall; a collier at the woodcutter's
    lodge burns logs into coal (a coal heap recipe), and the smith smelts
    iron from ore and coal, and copper bars from copper ore.

11. Hunger moves people (2026-10-28): a household is hungry from the meal
    it missed until it eats (`make::Eaten`), and each place's figures are
    read off its households (`figures`, server `places.rs`). One gone
    without the charter's `leaves-after-` days leaves its house: its bodies
    walk to the nearest empty house in a place that draws a household (fed,
    a day's food in hand, a float's copper a household), and it moves in
    there by the clock (`places::Movers`), or it leaves the realm when none
    does. A place that draws fills an empty house from outside after
    `stands-empty-` days, an emptied one after `resettled-after-`, first a
    house whose household worked. A left house eats nothing, its door
    stands shut, its household is paid and levied nothing, and a workshop
    stops while its worker's household is gone.

12. Prices by value added (2026-10-28): what a trade makes is dearer than
    what goes into it, held by a test over every row (coal, the smith's
    tools and sword, the tanner's boots and pauldron, the wand repriced). A
    herder raises its hides (`uses-nothing`) rather than taking the
    leatherworkers' scrape-pelt recipe, which had left the tanner nothing.
    Every trade that works is paid a wage (a test holds it).

13. Carried with nobody near (2026-10-28): a porter or an inn's runner with
    no body, its town never peopled for want of a player, carries by the
    clock all the same, a load at a time. A journey asleep or unraised runs
    its errand by the clock (`Travelling::settle`), each way back set out
    when the errand there was done, so a far inn is stocked. A haul lands
    when its porter does: a porter set out again after missing its ship
    moves its goods' landing (`Hauls::delayed`). A generated place's houses
    are forgotten when it streams out and found full when it streams in.

14. Everything made goes somewhere (2026-10-28), held by a test: the
    ironmonger sells copper bars, the inn serves its own beer, and the fish
    market's counter sells the fisher's salmon. A counter is any piece whose
    row is tagged `shop` (`furnished::sold_over`), a stall's or a trade's
    own. Players and villagers alike gather only with the tool in hand.

15. A house works every trade in it (2026-10-28): `make::makers`, each
    maker settled by its own day and stopped while its own household is
    gone, and the house sent what any of them uses.

16. Fishing (2026-10-29): a player with a fishing rod in the pick's hand
    casts at deep water (`Deed::Fish`, any tile `bridge::wet` holds), and
    the server lands a salmon every `casts::CASTS_TO_CATCH` counted casts,
    paid by ProfessionDB's `catch-salmon` (node `water`) with fishing
    experience. The fisher is a gatherer like the miner: a Job at the water
    off the bank nearest its work, with a rod taken up from the fish
    market's stores, and by the clock when nobody is near. The smith forges
    rods and the ironmonger sells them. The rod is drawn from its own
    sheet, the hoe's frames with the blade taken off (`tools/rod.py`,
    art pack 25).

17. A player's stall (#302): a market stall set down in a house its owner
    holds, stocked by them out of their bag, sells a day at a time (server
    `takings.rs`, rules in `rareicon_world::takings`, numbers on the
    `market-stall` row). Each house of its town that eats a ware, or works a
    trade that uses it, buys out of its own purse into its own stores; a
    house a player holds buys nothing. The copper waits with the rent.

## Next

Nothing open.

## Owners to keep told

- Stores, stalls and trade (`stow.rs`, `stock.rs`, vessels): a2.
- Walking, trips and `Navigating`: c8; a porter is their walker's errand.
- The city-sim plan: City Expansion.
