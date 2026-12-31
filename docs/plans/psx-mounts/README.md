---
audited: 2026-12-20
status: partial
---

# psx: horses the party owns, packs and rides

The valley has a wild herd and one saddled horse that can be ridden. This plan turns that into horses the party owns: each one has a deed and a saddlebag, there is one for each member of the party, and some carry two. Allies get a short queue of errands, so that a call to mount waits for what they are doing instead of cutting it off.

## What is there

| Piece | Where |
| --- | --- |
| Horse and tack, 19 clips, baked from Moore's RPG Template | `bake/horse*`, `public/models/horse.glb` |
| Herd, saddled horse, riding with BP_Horse's numbers | `src/horse.ts`, `src/ride.ts`, `src/systems/horses.ts` |
| Rider astride, feet in the stirrups | `src/legs.ts` (`Seat`) |
| Horses as ECS bodies that take room | `Bulk` in `src/game.ts`, `src/systems/crowd.ts` |
| Bags: a grid per id in the saved pack, 4 by 3 | `bag(kept, id)` in `src/ally.ts` |
| Allies' errands: torches and things to carry, chosen fresh each frame | `Fray` lures in `src/fray.ts` |

## Decisions

- **A horse is owned through its deed.** `horse-deed` is an itemdb row tagged `psx`: not stackable, not tradeable between allies, kept in the horse's own saddlebag. Whoever holds the deed owns the horse; a deed in another horse's bag, or in the pack, still counts.
- **The saddlebag is a bag like an ally's**: `bag(kept, 'saddle:<horse>')`, shown beside the pack when the inventory (Tab or I) is opened beside a horse the party owns or while riding it. E stays mount and dismount.
- **One horse for each member of the party.** The party starts with the saddled horses by the altar, one each. More are bought in a town's stable when there are towns; until then the altar's stand holds as many as the party is big.
- **Some horses take two.** A horse row says how many seats it has, 1 or 2. A second rider sits behind the first: their seat is the first one's moved back along the back bone, and they have no reins. An ally with no horse of their own takes a free back seat.
- **Allies finish what they are doing, then catch up.** Mounting is queued behind an errand, not put in its place. Allies who are still on an errand when the player rides off finish it, take their horse and follow at a canter until they are back in line. The player is never kept waiting.

## Ally errands

An ally keeps what it is doing now, and a short queue of what it has been asked to do next.

- **Now**: the errand in hand, which runs to its own end. Arrows being picked up go in the bag; a torch being taken is lit or put away; food being cooked comes off the fire.
- **Next**: at most three orders: mount, dismount, follow, gather here, wait here. A repeat order replaces the one already queued.
- **A fight comes first.** It pauses the errand in hand, and once it is over the errand goes on where it was left, or is dropped if the thing is gone.

This is one change in `Fray`: a mind gets `now` and `next`, and the lure choice becomes "choose an errand when `now` is empty". It is the other session's ground (give-way and crowd), so it is agreed with them before work starts. Cooking is the first new errand to use it.

## Steps

1. `horse-deed` itemdb row (run the registry tests), a saddlebag per horse, and the deed in it. Save the saddlebag with the rest of the pack.
2. Ownership: each horse entity keeps who owns it. Only the owner can ride or open the bag; the wild herd belongs to nobody.
3. One saddled horse for each member of the party at the altar's stand, each with its own deed. Three stand there (`STABLE`), 2.6 m apart; the player gets on the nearest one the party owns.
4. Allies ride (done, without the queue): once the player is in the saddle and all is quiet, each ally whose horse the party owns walks to its left side, climbs on and rides behind the player to one side; they get down when the player does or a fight starts. An ally on its way to pick something up finishes first (`Fray.busy`). Still to do: the errand queue in `Fray`, so a longer errand (cooking) finishes before mounting too.
5. The rail (done, without its model): each of the party's horses has a place at the rail by the altar (`stall`). Left within 4 m of it (allies' horses 12 m) it is tied there: it heals fully in a minute and goes from unhappy to happy in a minute and a half. Left anywhere else it heals slowly and pines; a long gallop tires it of its rider and a wound frightens it. Below 0.3 it will not gallop, and says why. Its mood and whether it is hurt head its saddlebag. Still to do: the trough and fence models (`SM_Trough_A`, `SM_Fence_C`) from the template, asked of the session that exported the village; saving horses' health and mood with the rest.
6. Back seats: `seats` on the horse row, the second seat, and allies with no horse of their own taking one.
7. Towns' stables, which sell horses and their deeds, once there is a town.

Riding that is left over goes alongside, in any order: the reins in the rider's hands (IK to `cc_rein_l/r`), a canter you can ask for, jumping and rearing from the template's clips, the horse's wind on the HUD, and hooves set on the ground (IK).
