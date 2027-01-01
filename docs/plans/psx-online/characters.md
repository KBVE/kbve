# Characters on the zone

An account's character belongs to the zone. The zone holds it in memory while it is played, decides what it has, and writes it behind to
SQLite. The page does what the player does at once and tells the zone; where the zone disagrees, the page is put right, as with walking.
Guests play alone and keep theirs in the browser.

## What each side has

| Zone (`sheet`) | Page's save (`character.save`, JSON, only kept) |
| --- | --- |
| How many of each item, worn and carried together | Where each lies in the grid, wear, sigils, prints |
| Experience in each profession | Pins, chart, hunts, what was done to a dungeon of one's own |
| Health, energy and mana; where they are | Everything else |

At loading the page takes its save and mends it by the sheet: what is over goes, what is missing is put in.

## Deeds

`ZoneDeed` says what became of what they have and why (`ZoneDeedKind`). `src/tally.ts` finds them by itself: it counts all in the pack, grid,
worn, hand and thrown, compares with when it last looked, and tells the difference as `FOUND` or `USED`. Code that knows better wraps itself in
`tally.deed(kind, by, does)`, which settles the difference before, runs `does`, and labels what that changed. New systems work without
knowing of this; only a shop, a recipe, something put down to be had again, or a place that gives things needs the wrapper. The last is `takes`
in `src/tally.ts`, with a source of `src/sources.ts`, and tells it as `MOVED` from there.

A page numbers its deeds from 1 and keeps each until `ZoneOwn.kept` covers it, which is once it is on the zone's disk: a zone that is killed
between `ack` and that has lost it. One that is refused goes at once. The rest are kept with the local save and sent again on the next line,
also by a later page, under the `page` that did them. A sheet has what `ack` covers in it, so the page adds only what is newer. The zone remembers the last 64 pages
with the sheet, each from when it joins, so none counts twice.

## Rules

`zone/src/rules.json`, baked by `bake/rules.mjs` from the same rows and functions the page plays by; a vitest fails when it is owed.

- **BOUGHT / SOLD**: the keeper deals in it, and coins and goods match its prices to the coin.
- **MADE**: the action exists, its level is met by the sheet, inputs are paid in full, now or in a deed before; outputs and experience are no
  more than its row can give. Inputs paid ahead are owed to the player as that action's work. What the outputs are worth above the inputs
  draws on the allowance of what is found, as some of what the shops sell can be made into more than it costs; `rules.test.ts` lists those.
- **USED**: always, if they have as much.
- **LAID**: the same, and as much may be `FOUND` again without its costing anything.
- **MOVED** from a source: no more than is there, by `zone/src/sources.bin` for the props and the dead of the shared dungeon, and by `rules.json` for
  growths, contracts and bounties. It draws on the allowance as `FOUND` does, or a changed page could empty every chest at once.
  `psx_zone_moves_refused_total` says which kind and why; `unknown` means that what was baked is not what the page has.
- **MOVED** into a bag or out of one: no more than is there, nor than there is room for. `USED` can take from a bag too. Before a bag is filled
  what goes in and out is weighed as `LAID` and `FOUND` are, and what is used of it opens to no more than was laid down.
- **MOVED** from a shelf or onto one: one thing, by who stands at it, and answered only once it is on the disk. What is laid out draws on
  the allowance; what a character put down does not.
- **FOUND**: draws on an allowance of worth (by sell price, at least 1 each) that fills with time. It is well over what honest play comes
  by and well under what would be worth making up. Experience has one of its own. For each hour without a deed, up to eight, there may be
  more of both, which lasts for ten minutes: a page that had no line sends all it did at once.
  Of the 50,000 worth an hour no more than 10,000 may be `FOUND` rather than `MOVED`, also after a time away, and 25,000 at once: what lay
  on the ground in an old save is `FOUND`.

A refused deed changes nothing on the zone. It answers with `refused` and the whole sheet, and the page mends itself by it.

## Being kept

A sheet that changed is written within 5 seconds, when its player leaves, and when the zone is told to stop, before any socket is
closed: each stays open until the last write has returned. `ZoneOwn.kept` tells the page what is on the disk. A sheet stays in memory for a minute after its player leaves.

- A new character has the starter's kit and nothing else. One from before sheets has what its save comes to, and goes on
  doing so with each save until a page first joins with it: `GET saves` calls it `fresh`.
- A guest's characters come along with the first account to sign in there, once for an account, held to what a pack can hold.
  The rest of them may follow for 24 hours, each into a slot that was never used, and are `fresh` as well.
- One account, one live character: a newer page takes the place of the older, which is told so.
- While one zone gives way to the next both have the file open. A sheet has a holder; a zone writes only those it still holds.
- A page from before this may not write: a signed-in join without a page's number, or that `knows` less than the zone, is refused as `GROUND`, so that it loads again, and a `PUT`
  or `DELETE` without `page=` is answered with 409.

This only rolls forward. No release opens a file of a later shape than its own, now 5, so a fault is mended with the next version. Just before
it is changed it is copied to `saves-before-5.sqlite`, beside the daily copies or else beside the file, and a zone that cannot make that copy
does not start. To go back all the same is, with the zone stopped, to move `saves.sqlite` away together with its `-wal` and `-shm`, which SQLite would replay into another file, and to put that copy in its place, without what was done since.

## Every thing is somewhere (#618)

The messages are signed off. All of it is built. A thing is with the player, in a bag of theirs, on
the ground, on a shelf or in what it comes from, and a deed of the new kind `MOVED` takes it from one to the other. The zone holds
all of them, so no page can say that there is one more.
Deeds stay numbered, kept and sent again as they are, and the page still acts at once: a refusal puts it right.

| Place | What the zone knows | Who may take |
| --- | --- | --- |
| Bag of an ally, saddlebag, tack | A bag of its own on the sheet, gear together with what they carry | Their player |
| Ground | A heap with an id from the zone, each thing in it by a number, in the file | Anyone, the first has it; gone after 30 minutes, but for horse deeds and outlaws' rings |
| Shelf in a house | What it is laid out with, and what was taken or put there, in the file | Anyone, the first has it; 30 minutes, as now |
| Chest, barrel, the dead | What is in it, by the same function and id as the page | Anyone, the first has it; full again when that part of the dungeon is laid out anew |
| Vein, tree, plant, nest | The most its action gives, and when it has grown back | Each player their own |
| Contract, bounty | Its pay by its row, or the most that place on the board pays | Each player, once for each name and day by the zone's clock |

What the zone has to hold to:

- **One moment.** What leaves one place and comes to another is written in one transaction, copied from memory under one lock. A sheet the
  zone no longer holds takes the heaps, shelves and sources of its deeds down with it.
- **Two zones at once.** While one gives way to the next, a heap, a shelf or a source is taken by a delete or insert in the file that has to
  change a row. Memory answers at once and only says what is likely: if the file then says otherwise, within some 5 seconds, that deed and those
  that rest on it are undone, and the page is put right. A shelf is answered only once the file has said so.
- **Restarts.** What was taken of a chest or the dead or off a shelf, what was put there, and what a growth or a contract gave, is in the file, with when it is full again.
- **Old and new.** `knows` turns an old page away from a new zone, and has a new page wait for one. Neither sends what the other cannot read.
- **Filling the bags.** Each is filled once from the save, held to what it can hold, and as much is taken off `laid` in the same step, so that
  it is not found again. The first gear of an ally and of a horse is baked into the rules, as the starter's kit is.
- **Days.** The zone's ticks go on from a fixed moment by the wall clock and not from its start, so a day has one number over releases and for
  two zones at once. The welcome's tick tells the page, and needs no new field. Done, before anything is paid by day.
- **Pay.** Only for what hung on the board that day, not from before the character was made, nor more than 1800 days (30 of ours) back. All of it
  draws on the allowance, as what is `FOUND` does, or a changed page could be paid for every one of those days at once. The zone has no blocks of the dungeon to work out a bounty's own coin, so it holds it to the most its place pays.
- **Limits.** Only the names of allies, thrall and horses there are. 60 heaps of 200 entries together a character, the oldest going first but none with a horse deed or an outlaw's ring, and
  arrows counted apart, 96 and 100, so that they push out nothing else; at 20,000 heaps in all, the account with most loses its oldest.
  Part of an entry is taken by an update that has to find as many.
- **Laying and taking.** A `LAID` with a heap lies there for all, one without stays its player's own and is `FOUND` again by its pile's name: what a fallen ally
  has on them, a dungeon of one's own, an arrow still in flight. It is laid within 16 m of where the player or an ally was in the last minute,
  arrows within 80, and taken within 6 m of the player, into a bag within 25 m of any of them. 120 of either at once and 4 a second after that; more waits and is not refused.
- **What it is like.** Wear, tier, print and sigil go with a thing on the ground. The rules say which items have a print, how many, and
  which are a sigil, and a heap that says otherwise is refused. `ZoneSheet.taken` tells the taker, until a save has it.
- **New characters.** What one made less than a day ago lays or shelves draws on the allowance of whoever takes it, themselves too, or its
  first gear could be had again and again. Kept for a day, a character can still hand its first gear on, once.
- **Guests.** They see what lies there and can neither lay nor take it.
- **From before.** What lay on the ground in a save stays its player's own.
- **Piles.** What lies for its player alone has a name in `ZoneSheet.piles`: the page that laid it, that page's number for it, and each thing as it is.
  The sheet says which there are, not the save. A `LAID` makes a pile or adds to one, a `FOUND` with piles takes at most what is there, draws on no
  allowance and is refused otherwise, and a `USED` with piles and no changes is of what is no more: arrows past the 48, a burnt-out torch, what was on
  a body that went. An arrow may come off as a broken one, never the other way. A page has no more lie there than the sheet has, and lays what the
  sheet has and its save does not at the player's feet.
- **How many piles.** 384 entries in all and 128 a deed, past which the laying is refused and nothing forgotten. The page stays at 300: it gives up
  the least worth first, arrows and torches before all else, and says so.
- **What falls of no place the zone knows** (a chest far out, a nest, one who was raised) is `FOUND` as it falls and laid at once under a name. Refused, it
  lies there without one.
- **Sheets from before the names.** The first load names the drops of the save that have one, up to as many as `laid` has of them. The rest of `laid`
  stays, for what has no name. A drop with a name that `laid` has nothing for goes.
- **Houses.** `houses.json` is baked with what each is laid out with.
- **In order.** A bag is filled once the page's owed deeds are weighed: just before the first deed that the save does not have in it, by the save's
  `told`, also one of the page before that made the save, or after 5 seconds without one. Until then `ZoneSheet` names no bags, and the page keeps its own. `ZoneSheet.taken` loses only what the kept save has in it.
- **A dungeon of one's own** has the ids of the shared one, so its page names no source and stays on `FOUND`.
- **Thralls.** What one has falls to the ground with it, so that the next has none of it.
- **Late deeds.** The 30 minutes begin when the zone weighs the deed.

`FOUND` and `LAID` stay for what has no place: the blows that teach, a dungeon of one's own that the zone does not hold, and whatever a new
system has not named. All of them share one allowance with what is `MOVED`, and have a smaller one of their own within it: a character of an
account is always in the shared dungeon, so what is left is what is fished, picked from pockets, webs and bushes, a second harvest while
there is no line, and what chests and the dead have more than 22 blocks from the middle of a level. A vein out there is named, and gives what
one of its ore does, from the shared allowance. Best worked, all but the last come to
some 3,500 an hour by their own times: a giant fish every 15 minutes, 19 pockets every 20, and the ring of stones in between.

A cheating page can still have the best a vein may give rather than what it would have rolled, and can say that a foe or a chest was opened
that was not, once each. It cannot have more than is there. It can say of what it lays that it is not worn or has a sigil on it, as the
zone does not track which sigil is on what, and that an ally is up to 60 m off, and gather from there into a bag.

These came in this order, each a release of its own: finds, then bags and shelves, then the ground. Each changed the shape of the file, and copied it
first, as `saves-before-2.sqlite` was.

## Between two players (#690)

- **One table.** Both offer and both agree to a numbered table. Any change of either offer, also by a deed that leaves less than was
  offered, makes it another table, to which nobody has agreed. Only what is with a player can be offered, not what is in a bag.
- **Who.** Two characters that are alive, within 6 m and both below or both not, one trade each. Guests have none, nor does a character
  whose slot has no save yet, as it can still be replaced by one. Who is asked has 20 seconds.
- **Asking again.** After an ask that was refused, taken back or left for 20 seconds, the same one is asked again after 5 seconds at the earliest, twice
  as long each time up to 5 minutes, until 10 minutes have gone by. Who is asked may ask someone else, which is a no.
- **Being told.** A table is told of 5 times a second at most, and the last always. That it is done or over is told at once.
- **One moment.** Both sheets change in memory under both locks, and from then on neither is written without the other: both rows go in one
  savepoint, `write_together`. If one is not held or falls short, neither is written, both go back, and all deeds since are weighed again.
  Neither player is told, of the trade or of any deed after it, until it is on the disk. A page that asks for its saves meanwhile
  waits for that write, and gets what the file has.
- **Locks.** `Live.swaps`, then the two characters by key, then sources, things and heaps. Only who has the first may lock two characters.
- **Room.** What a character has may take no more cells than a pack holds, with the largest pack and all that can be worn. Who had more
  than that may still not have more of it. What is taken from the ground by the player is not held to this.
- **What it is like.** `ZoneSheet.deals` has each trade as that player has it, with all that went and came, and `taken` has nothing of it.
  A trade is no deed of the page, so only the character's save says, in `settled`, which tables it has settled. Those are told of still, the
  last 16, as an older save from another device can take the place of that one, and then they are open again. With 16 that are open a
  character has no other trade. All of those together have 256 piles at most, as they are written with every save: the oldest settled go
  first, and if that is not enough the new trade is `UNSETTLED` and can be agreed to after the next save. One that is open never goes. The numbers begin anywhere when a zone starts, and none that either sheet or save still has is used again.
- **New characters.** What one made less than a day ago gives draws on the allowance of whoever gets it. Over that it is `TOO_NEW`.

## Left for later

Dungeon walls and harm are still the page's word, and what lies in a chest further out than what is baked: the zone bounds what they can
bring in, but does not work them out.
