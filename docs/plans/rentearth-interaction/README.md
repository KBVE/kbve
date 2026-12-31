---
audited: 2026-11-26
status: partial
issues: [183]
---

# RentEarth — Interaction

Tracked in #183, which
carries the same steps as a checklist and links back here. Touches
[the languages plan](../rentearth-languages/README.md),
[the SQL audit](../rentearth-sql-audit/README.md)
(#161), npc loot
(#177) and the crowd's
animation (#156).

What the player can do to what they pick: open a store, talk to a passerby
or a named character, and send the drone. A click picks (`select.rs`); a
click on what is already picked acts on it (`select::Clicked { again }`).

## Principles

- **One rule for what a click does.** Reach, and what a picked thing does
  when acted on, are decided in one place and read by the click, the key and
  the hint, so the three cannot disagree.
- **The crowd pays nothing to be talked to.** The city holds hundreds to
  thousands of people. Talk, hints and reactions cost per person spoken to or
  near the player, never per person in the city; a system that would visit
  the whole crowd each frame goes through the citizen spot grid or runs only
  when what it reacts to changes.
- **Shapes in protos, content in docs rows.** Crate sizes and names, loot,
  places and lines are itemdb, mapdb, npcdb and dialoguedb rows. A new shape
  goes into `schemas/proto` first; SQL only through dbmate migrations.
- **Every word through the language.** Lines, store names and hints are
  catalog keys read through `Script::text` or the item catalog, English
  beneath.
- **Seen in the game before it is done.** Anything drawn (bubbles, glow,
  hints) is checked in the running game, not only in tests.

## Steps done

| Step | What | State |
| ---- | ---- | ----- |
| 1 | Stores (`ba1141167`): `storage.rs` `Store { name, grid }` on any entity, picked like a figure and glowing instead of ringed. Clicked again or I within 3 m opens its grid beside the bag (`inventory_ui.rs`); shift-click moves across, right-click from store to bag. Stores are 6x4 crates and 4x3 barrels; the F / Shift+F drop that made them is gone (`064bcfaa7`), and none stand in the world until 12. Contents in memory only. | done |
| 2 | Passersby talk (`83933cdf7`): `people/talk.rs`. A picked passerby clicked again within 4 m stops, faces the player and says a line of `docs/dialoguedb/rentearth-passerby.mdx` in a bubble; the bubble goes when read or 10 m off. The ally clicked again opens her comic conversation, as H does. | done |
| 3 | The drone and the weapon (`093b37c30`): the player's drone takes the pick as its target only while `people::Sighting.armed`. | done |
| 3b | The drone on guard (`a2a5728b5`): with the weapon away, or out with nothing picked, it goes only for a `Foe` within 12 m of the player (area 18). | done |
| 3c | A passerby faced with a drawn weapon (`d2f406372`): the passerby graph's `armed` node answers instead of a greeting or chatter (the line of area 17). | done |
| 3d | The starship's hold (`9de2a217e`): every kit crate a scene places (`Placed` piece `crate__*`) is a `Store` of that scene's hold, numbered ("Crate 7", "Canister 3"), first found with up to three of a fixed consumables list, seeded by its key. Near any store of a hold (6 m), the open one has the whole hold listed beside it, those holding something first with what they hold; a row clicked opens that store and moves the pick, and the glow covers the model's child meshes. Stores, the bag and the gear are kept in `save.json` in the config dir (`RENTEARTH_SAVE`), serde JSON of `Grid<Item>`, written off-thread a second after the last change. Seen working in a run: 40 stores, 23 with loot, the file written and read back. | done |
| 3e | The hold finished (`6d2eaeac2`, `4487ba54a`): the crates are itemdb rows `ship-crate` and `ship-canister`, their grid and first finds in `ContainerInfo.storage_grid` and `found_with`; the list is searched by a store's name or its contents, scrolls with the wheel and fits the window under the open store; saves are `kbve.item.v1.ItemsKept` in `save.binpb`. Seen in a shot (`RENTEARTH_DEMO_SEAT` + `RENTEARTH_HOLD=1`). | done |
| 6–8 | One rule, its hint and its keys (`afaf4b8f4`): `act.rs` `act(Thing) -> Act { Open, Talk, Story, TooFar, None }` with one `REACH`, read by the click, by H, J and K (one per thing in reach, people first) and by the hint under the cursor, in the language spoken. | done |
| 18 | Whatever struck is a threat: a beast's blow on the player or a drone writes `hostile::Assault { by, on }`; the player's drone holds a grudge against that foe for `GRUDGE` (10 s) and goes for it anywhere it senses (20 m), before the nearest foe within 12 m. | done |

## Areas of focus

Ordered by value to the player for the work. Sizes S/M/L.

| # | Area | First step | Size | Needs |
| - | ---- | ---------- | ---- | ----- |
| 4 | **Fixes to what landed.** (a) and (b), F's crate drop and the dropped crates never removed, went with the drop (`064bcfaa7`). (c) With the weapon out, left press fires (`rifle.rs`) and its release picks, so a shot picks whoever is nearest the cursor on screen, sends the drone there, and a second shot within 4 m of a passerby has them greet the shooter. Armed, an `again` click opens nothing and a passerby answers from `armed` (3c). (d) went with `77c325443`: the drone's `Picked` filter leaves out the ally and other drones. (e) `Says` is honoured only by `wander`, which moves figures; a talker re-tiered to `Sim::Drift` walks off with its bubble. `crowd::tier` keeps a talker a figure. (f) The ally clicked again opens the nearest ally's conversation (`Beside::ally`), not the clicked one's; one ally today. | (c) or (e) next. | S | — |
| 5 | **Bubble and glow seen in the game.** The hold's panels are seen (3e); the glow and the bubble are not yet. The bubble over a passerby at 1x and 2x UI scale, by day and night, over the bag window and near the screen edge; the store glow on a crate in the water and on land. | Offscreen capture of the iso canvas, or the owner's angle and screenshots. | S | — |
| 9 | **Picking that does not fight the camera.** `Press.travel` sums raw device motion (`AccumulatedMouseMotion`), not cursor pixels, so a high-resolution mouse turns a click into a drag; unarmed, the camera starts turning on press, so every click nudges the view. Measure travel in logical cursor pixels; turn the camera only once a press passes `CLICK`; drop clicks over UI (map, windows, bubbles); among candidates near the cursor prefer the nearest to the eye, and skip one behind a wall with a ray to its middle. | Cursor-pixel travel and a held-back orbit, tested with the existing `track` inputs. | M | — |
| 10 | **Crates and barrels are itemdb rows.** Done for the ship's (3e). Their name, grid and mesh from a row with `ContainerInfo` and `DeployableInfo` (`kbve.item.v1`), replacing `CRATE_CELLS`, `BARREL_CELLS` and the English `"Crate"`/`"Barrel"`. `ContainerInfo` has `storage_slots` but no grid shape: append a `GridFootprint storage_grid`. | The proto field, then two rows. | S–M | — |
| 11 | **A grid's contents as a proto shape.** Done (3e): `GridContents` in `kbve/item/v1/held.proto`. A message for what lies in a grid (item ref, count, cell, turned), used by stores, the bag and equipment alike; appended to `item.proto`, kbve-proto and proto-zod regenerated, the descriptor rebuilt and its mirror review line added. | The message and a round-trip test against `Grid<Item>`. | S–M | — |
| 12 | **Stores placed in the city, with loot.** The starship's hold is done (3d, 3e), its first finds from its rows. mapdb rows place crates and barrels on the Concourse and the docks; each place's contents rolled once from a `kbve.npc.v1.LootTable`, seeded by the place, through the same roller as npc drops. The glow then has to light a store whose mesh is on its children, not only one with `MeshMaterial3d` on itself. | One crate row on the docks with a table of two items. | M | 10, #177 |
| 13 | **Store contents saved, on the player's machine.** The owner's call: offline first. Done for stores, the bag and the gear (3d), as `ItemsKept` (3e). A local save beside `settings.json`, in the message of 11, keyed by the place's row id, until the game's whole save system comes; online or multiplayer saving (server, Postgres through dbmate) waits for that (#161, question 3). | Write and read one store's contents through the message of 11. | M | 11, 12 |
| 14 | **Lines by kind of person, from npcdb.** The owner's call: a person's kind comes from their npcdb row. Each kind (human, robot, alien) is an npcdb row naming its own passerby graph; the crowd carries the row it was made from (an index, so nobody holds more than they do today), and talk reads the graph from it. | npcdb rows for the three kinds, and the crowd keeping its row. | M | #156 |
| 15 | **Passerby lines translated.** Their keys already resolve through `Script::text`; no catalog in `schemas/i18n/locales` holds RentEarth lines yet. The bubble draws through `ui::text`, whose faces carry Devanagari and Japanese. Store names (10) and hints (7) join the same catalogs. | `es`, `hi`, `ja`, `pt` entries for the passerby graph. | S | languages 12 |
| 16 | **Named people talk in comics.** Anyone with a `model::Cast` whose npcdb row names `dialogue_graph_refs` opens that conversation when clicked again; the nameless crowd keeps bubbles. Cost is per named person, who are few. | `Beside::graph` takes the clicked cast rather than the nearest ally. | M | 6 |
| 17 | **People react to a drawn weapon.** When `Sighting.armed` turns on, and every `SELDOM` frames while it stays on, those within ~12 m (through the spot grid) step aside or hurry off. A `Wary` timer on those near, nothing on the rest. The clicked line is done (3c). Toward the owner's aim of a sci-fi sandbox in the manner of an open-world crime game: guards answer a drawn weapon, and a shot fired near people scatters them. | A stepping-aside test on a small crowd. | M | 4 |

## Known limits

- A store's reach is measured to its centre; a large store would need its
  bounds.
- The passerby graph is shared by the whole crowd and remembers nothing: a
  passerby greets the player afresh after the bubble goes.
- Bubbles are not hidden by walls between the speaker and the eye.
- Picking is by distance on screen within 60 px, with no depth or occlusion
  (until 9).
- The hold's list shows as many rows as the window has room for, and scrolls.
- The panel and the glow are not yet seen in the game by a person (5).
