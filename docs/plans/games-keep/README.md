---
audited: 2026-12-25
status: draft
issues: [610]
---

# What each game keeps of its players, and what they could share

Read from the code at `08b518d29e`. No game was built or run, so every claim is from reading; what else is unsure is under [Not verified](#not-verified).

## Ways to lose things, found on the way

Nobody is known to have lost anything to the first four. RentEarth paths are under `apps/rentearth/game/src`.

1. **RentEarth: changing the size of a bag or crate empties it.** A kept grid is only taken back at its old size (`apps/rentearth/game/src/items/storage.rs:244`, `:358`). Otherwise the starting kit or first-found goods take its place (`items/inventory.rs:119-138`) and are written over it a second later. Neither size has changed so far. #619
2. **RentEarth: what is in the hand or on the ground is not saved.** An item held with the pointer has left the bag (`ui/inventory/mod.rs:108-111`), and only closing the screen puts it back (`:428-442`). Dropped things are entities nobody writes (`items/loose.rs:361-367`). #620
3. **RareIcon: raising a row's version deletes the older rows**, on the server and on Steam players' machines (`apps/rareicon/server/src/saving.rs:596-604`). #622
4. **RentEarth: two writes of one file can land in the wrong order**, and a new file is not synced before it replaces the old (`base/kept.rs:43-57`). #621
5. **RareIcon: the server's world has no copy off its disk.** One replica (`kube/agones/rareicon/manifests/world-save.yaml:12`) and daily snapshots on the same disk (`kube/storage/manifests/recurring-jobs.yaml:87-101`). `rareicon-server export` exists, but nothing runs it. Known: #110.

## Today

Paths are under `apps/rareicon/server/src`, `apps/rentearth/game/src` and `apps/chuckrpg/game/zone/src`.

| | RareIcon | RentEarth | ChuckRPG, signed in |
| --- | --- | --- | --- |
| Held where | The server's world. Played alone, the same server inside the game (`apps/rareicon/game/src/saves.rs:1-11`) | The game itself; there is no server | The zone's memory; the page keeps the layout |
| Who decides | The server. A client names a recipe; the server checks reach, level and bag, then pays (`craft.rs:1-4`, `:95-116`) | The player's machine | The page acts, the zone weighs it (`sheet.rs:351`). Finds are only capped (#618) |
| What is kept | Body, bag, purse, gear, skills, quests, companions; also ground, deeds, tills, houses, carts, wages, rent (`saving.rs:65-104`) | Bag, gear and crates; fleet; skills and mined nodes; meal; scans; hour, weather and place; story; quests and their pay | Counts of items, skills, vitals, place, last deeds weighed (`sheet.rs:174-185`) |
| Form | SQLite: scope, key, version, JSON body (`vault/sqlite.rs:276-283`) | JSON files of shared protos (`base/save.rs:1-4`); story and quests are binary protos | SQLite: a row per character, JSON sheet (`saves.rs:118-157`) |
| Written when | Every 5 s, all changes at once, and on closing (`saving.rs:106`, `vault.rs:24`, `:182`) | 1 s after bag, gear or crates settle, 2 s for skills, every 10 s for world and meal, quests at once; on closing, those with a wait | Every 3 s, on leaving and on stopping (`live.rs:18`, `:313`) |
| Process dies | About the last 5 s, and goods on the ground, which last 5 minutes anyway (`crates/rareicon_world/src/lying.rs:31`) | About the last second of the bag, up to 10 s of place and meal; hand and ground | Nothing the page still has: it sends again what was not on disk |
| Power is cut | Possibly more: `synchronous=NORMAL` (`vault/sqlite.rs:99`) | Possibly the file being written (4 above) | As above: `FULL` (`saves.rs:108`) |
| Disk dies | The world, back to a copy made by hand, if any | Everything; there is no cloud save | Up to a day: 14 daily copies on the node's other disk (`kube/chuckrpg/manifests/psx.yaml:20-22`) |

Three habits are worth knowing:

- RareIcon never writes over a row it cannot read (`vault.rs:119-129`). A player with such a row plays on, but nothing of theirs is written until a build can read it.
- RentEarth sets an unreadable file aside, and never writes over one it could not copy (`base/kept.rs:59-68`).
- RentEarth writes the quest journal before the pay, so a crash pays too little rather than twice (`ui/story/quests.rs:480-490`). The items then reach the bag's file up to a second after they leave the pay file, so a crash in between loses them.

## What fits whom

**ChuckRPG's deeds** (numbered, weighed, sent again) are for a client that acts first.

- RareIcon does not need them: its clients ask and the server acts. Adopting them would be a step back.
- RentEarth has nobody to weigh them while it is played alone. They fit if it gets a server and keeps deciding in the client.

**ChuckRPG's sheet** (a count per item) is too small for either.

- RareIcon's garments have a slot, dye and wear and no itemdb row (`crates/rareicon_world/src/items.rs:481-490`, `:831-832`), and its wear follows the world's clock.
- RentEarth needs places in a grid, tier and whose an item is. `kbve/item/v1` already says all of that (`schemas/proto/kbve/item/v1/held.proto`), and RentEarth already keeps its items in it.

**ChuckRPG's storage habits** fit both: a copy before a new shape is first written, earlier saves, daily copies on another disk.

**What the shared one should take from the others:**

| From | What | Into |
| --- | --- | --- |
| RareIcon | The making rule: level, inputs, outputs and experience read from professiondb (`crates/rareicon_world/src/craft.rs:124-135`, `:265`, `:321`). It is what replaces `rules.json`; reach and stations stay RareIcon's | #609 |
| RareIcon | The server deciding what is paid (`payout.rs:1-10`), as a pattern rather than code | #618 |
| RareIcon | The storage seam: `Shelf`, one batch all or nothing, a version per row, and held rows (`vault.rs:45-56`) | #608 |
| RentEarth | `HeldItem` for items and `WorkKept.experience` for skills, instead of new messages | #607 |

**What should stay apart:** the tables. RareIcon has one owner for the whole file (`vault/sqlite.rs:317-329`); ChuckRPG has one per character, so that two zones can share the file while one gives way (`saves.rs:388-402`). One table for both would change a live save for no gain to players. Share the trait, and move RareIcon's storage only if a third game needs a server.

## Cost and order

Sizes are guesses from the code touched: small is one file and its tests, medium a few, large a crate or a change to a live save.

| # | Step | Cost | Waits on |
| --- | --- | --- | --- |
| 1 | RentEarth: a bag or crate that changes size keeps its contents, #619 | Small | Nothing |
| 2 | RareIcon: an older row is brought forward, #622 | Medium | Nothing; before the next version is raised |
| 3 | RareIcon: a scheduled copy off the disk and a restore drill, #110 | Medium | The owner, for the drill |
| 4 | RentEarth: hand and ground, #620 | Hand small, ground medium with a proto | The owner's say on what the ground keeps |
| 5 | RentEarth: writes in order and synced, #621 | Small | Nothing |
| 6 | The shared proto, #607, on `HeldItem` | Medium | ChuckRPG's characters being stable; the owner's sign-off |
| 7 | The shared crate, #608, its trait shaped after `Shelf` | Large | 6 |
| 8 | Rules from the registry, #609, from RareIcon's making rule | Large | 7 |

#619 to #622 are new and under `hold::owner`; the owner decides which start. Steps 1 to 5 mend what each game has and need nothing shared. Steps 6 to 8 keep to ChuckRPG until its characters are stable, and anything shared is a proto first.

No ticket was filed for these, as neither is worth starting now:

- **RareIcon on the shared crate.** Large, since garments would need itemdb rows and live saves would change, and players would see nothing new.
- **RentEarth's characters on a server.** It is not released (`apps/rentearth/ci.yml:2`) and has no server. When it gets one, it should start from steps 6 to 8, with the server deciding as RareIcon's does.

## Not verified

- None of the losses was reproduced; each ticket asks for a test that does.
- Whether the live volumes match the manifests: the snapshot job is bound to RareIcon's volume by hand, and the cluster was not looked at.
- What a power cut does to either SQLite file or to RentEarth's files on players' disks.
- Whether anyone but the owner plays RentEarth's Windows build from CI, and so has a save to lose.
- Whether Steam Cloud is on for RareIcon's worlds (#46). Until it is, a world played alone is on one machine only.
- RentEarth's things on the stove or in the drone's hold were not traced.
