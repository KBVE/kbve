---
audited: 2026-12-15
status: partial
issues: [77, 376]
---

# proto-source-of-truth — one contract from schema to every reader

Tracked in [#77](https://gitlab.com/kbve/workspace/-/work_items/77); the flow
and its audit in [#376](https://gitlab.com/kbve/workspace/-/work_items/376).

Goal: `schemas/proto` is the only definition of every content shape, and every
reader of `docs/*db` (the site, the game, outside projects, agents) gets its
data through it. Numbers are at `801b8d77`, measured against the 1.0.350 build.

## The flow

Every content table (`docs/*db`) moves through one path, with proto as the
contract. A new table, field or consumer follows it; anything off it is drift
and is listed under [Audit, 2026-12-15](#audit-2026-12-15).

```mermaid
flowchart TD
  P[schemas/proto] --> G[Generated types: kbve-proto Rust, proto-zod TS, Unreal headers]
  A[docs/*db MDX] --> B[Frontmatter]
  B --> R[kbve-registry generate: validate against proto]
  G --> R
  R --> E[Committed .binpb, drift-checked]
  E --> J[Rust and Bevy: bevy_items, bevy_npc, ...]
  E --> K[Unreal: KBVERegistry decoders]
  E --> F[proto-bundle decode]
  F --> L[Web API: /api/proto, /api/registry]
  A --> H[Astro content collections, proto-zod validated]
  G --> H
  H --> I[Website and wiki]
```

Rules:

- **Proto is the shape.** `schemas/proto` defines every table's shape.
  Generated types (kbve-proto via buf/prost, `packages/proto-zod`, Unreal
  `KBVE*ProtoTypes.h`) come from proto, never from the MDX.
- **MDX frontmatter is the data.** `docs/*db/*.mdx` is the only place a row is
  written.
- **One encode.** `kbve-registry` validates the frontmatter against proto and
  writes the committed `.binpb` (`crates/kbve-registry/data/<db>.binpb`). Its
  `check` task fails if the bytes drift from the rows.
- **JSON is decoded, not re-converted.** `apps/kbve/web/src/lib/proto-bundle.ts`
  decodes the `.binpb` for `/api/registry/<db>.json`, so web consumers read
  exactly what the game embeds.
- **The site validates with the same schema.** Astro collections use proto-zod
  schemas (`@kbve/proto/*-schema`), not hand-written zod.

### Adding a table

1. The message and its `<Db>Registry` in `schemas/proto`; regenerate every
   target (`kbve-proto:generate`, `kbve-proto:descriptor`, `proto-zod:generate`,
   `KBVERegistry:generate`) and add the mirror review line.
2. A reader in `crates/kbve-registry` (by the descriptor) and the committed
   `data/<db>.binpb`.
3. The table in `REGISTRIES` (`proto-bundle.ts`) and in the `changes:` list of
   `kbve-registry-check` (`crates/kbve-registry/ci.yml`), which names tables by
   hand.
4. An Astro collection whose schema is the proto-zod one, extended only by the
   page keys (`IPageKeys`).
5. Consumers read `kbve_registry::<DB>`, the `.binpb`, or
   `/api/registry/<db>.json`; nothing parses the MDX.

## Where things stand

Done (2026-11-18):

- kbve.com serves the contract: `/api/proto/<path>` (include root),
  `/api/proto.json` (index), `/api/proto/<db>.json` (closure bundles),
  `/api/proto/kbve.binpb` (descriptor set). `apps/kbve/web/src/lib/proto-bundle.ts`.
- kbve.com serves the data in it: `/api/registry/<db>.{binpb,json}` are
  kbve-registry's committed bytes and their canonical proto3 JSON, for all
  twelve registries. Proven: buf decodes the published JSON back to the exact
  bytes the game embeds.
- CI holds the generated views to the schemas: `proto-contract`
  (`schemas/proto/ci.yml`) and `kbve-registry-check` (`crates/kbve-registry/ci.yml`).

Step 1 landed (2026-11-18): `Item.effects`/`equipped`/`model` (`ItemModel`,
with `covers`), `Npc.role`/`ritual` (`SummoningRitual`). The site's item and npc
schemas are `.strict()` over the proto plus `IPageKeys` (Starlight page keys and
`i18n`), so a top-level key with no field fails `astro sync`. Nested keys are
still stripped silently by Zod; the generator's objects are not strict yet.

Part of step 2 landed with it: the flat `Front` reader filed every top-level
block scalar written after a block under that block (`sidebar.description`),
which is why 541 of 541 item/npc descriptions never reached a registry. Fixed;
the registries now carry description and lore for every table (+228 KB raw,
+77 KB brotli on what the game embeds). Bucket 1 below is what remains after it.

Verified in step today: `@kbve/proto` (Zod) and `kbve-proto` (prost) regenerate
byte-identical; every registry is current with its rows.

Step 2 landed (2026-11-19): `kbve-registry/src/reflect.rs` reads every path of
an item or npc row onto its message by the descriptor set kbve-proto now
commits (`DESCRIPTOR_SET`), and lays the hand reader's message over it. Bucket 1
below is empty, and two tests hold it there (`every_*_row_reaches_its_registry_whole`).
A row path with no field outside the page keys, or a value its field cannot
hold, now fails `registry-gen`, so a misspelt nested key is caught as well as a
top-level one. Found on the way and fixed: 18 creatures carried 3 of their 6
abilities (the flat reader folded `stat_changes` into the ability list), and
soldier's flavour lines read as the literal `>-` (`Front` did not know chomped
or list-item block scalars). Content-package maps are `BTreeMap` now, since a
`HashMap` encodes a committed registry in a different order every run.

`bonedb` (`kbve.bones.v1`) is the first table read by its descriptor alone:
one rig per row, starting with DirectorCuts' MetaHuman technician and the 144
hand joints its body never poses. `relicdb` and `bonedb` are published under
`/api/registry/`, and a site test fails if a baked registry is not.

## The gaps

### 1. The registry reads a hand-picked subset of each row

`registry-gen` converts rows field by field in hand-written Rust
(`crates/kbve-registry/src/<db>.rs`). A field the proto has and the reader does
not name is dropped without a word. Row paths with a value that the published
registry does not carry:

| db | proto has the field, registry drops it |
| --- | --- |
| itemdb | `scripts` (66), `equipment.bonuses` (10, `.extra` 22), `equipment.special`/`specialValue` (8), `food.buffEffects` (1), `equipment.movementPenalty` (1) |
| npcdb | `unitType`/`nameKey` (45), `credits` (33), `abilities[].{category,pp,maxPp,target,highCrit,statChanges,element,mpCost,statusEffect,statusChance,healAmount}` (≤19), `pet` (19), `dialogueGraphRefs` (13), `spatial` (8), `defaultWeapon` (5), `spriteAtlas` (4), `phaseRules` (3), `creatureConfig` (3), `dialogueTreeId` (2), `interaction` (2), `shopItems` (1) |

Some of this is deliberate (the npcdb reader's header leaves dialogue and phase
rules "for the consumer that first needs them"), but the effect is that the
registry is not the rows: an outside consumer of `/api/registry/` gets less
than the site renders.

### 2. Row keys with no proto field

| db | key | read by | proposal |
| --- | --- | --- | --- |
| both | `template`, `sidebar` | Starlight | page-only; declared site-only, never in the proto |
| both | `i18n` | registry-gen → `data/i18n/*.json` | stays a catalog, not a field |
| itemdb | `effects` (66) | `ItemDBPanel.astro` | prose; fold into `description` or add `effects` |
| itemdb | `equipped` (74) | `ItemDBPanel.astro` | add to proto or drop; nothing in a game reads it |
| itemdb | `model` (33) | nothing found | sidekick mesh pack/set/nodes: add a `ModelRef` message or drop |
| npcdb | `role` (18) | `NpcLeaf.astro` | add `role` (string) to `Npc` |
| npcdb | `ritual` (1, agis) | rareicon `summoning.rs` test via `docs::Row` | per-creature tuning: add a message, then read it from the registry |

The site schemas end in `.passthrough()` (`IObjectSchema.ts`, `INpcSchema.ts`),
so any new key like these lands without anything noticing.

### 3. Readers beside the contract

- `/api/itemdb.json`, `/api/npcdb.json`, `/api/mapdb.proto.json`: the row
  dialect (ULID strings, short enum names). 0 of 541 item/npc rows decode
  against the proto. `npcdb.json.ts` keeps `ENUM_FIELDS`/`NPC_DEFAULTS`, a hand
  copy of the proto's enums that has already drifted (≥10 enum fields missing,
  a `dialogue` default for a field the proto does not have); `mapdb.proto.json.ts`
  keeps `ENUM_PREFIX` the same way.
- `crates/bevy_dungeon` embeds committed snapshots of those endpoints
  (`data/{itemdb,npcdb,mapdb,questdb,dialogue}.json`) and parses them with
  prost serde, which is why the hand enum list exists.
- rareicon's `crate::docs::Row` reads rows untyped to check constants against
  them (`summoning.rs`); test-only.

### 4. Pre-existing red

`cargo test -p kbve-registry`: `every_value_in_the_tables_can_be_moved_alone`
fails on main over `docs/workflowdb/poem-to-shout.mdx` (the `${…}` templates in
`windmill.args` / `firecracker.env`). Kept out of the CI gate until fixed.

## Steps

Each lands green on its own and is released before the next.

1. **Close bucket 2.** Add `role` to `Npc`, a ritual message, and decide
   `effects`/`equipped`/`model` (above). Mark `template`/`sidebar`/`i18n` as the
   only site-only keys in the proto-zod configs and drop `.passthrough()`, so a
   key outside the contract fails `astro sync` on the change that adds it.
2. **Make the registry the rows.** Replace field-by-field reading with a
   descriptor-driven reader: the row's YAML mapped onto the message by the
   descriptor (snake_case keys, ULID strings → `Ulid`, short enum names by the
   enum's prefix, which is what the proto-zod configs already encode), with the
   hand readers kept only for the checks they make (required identity, strict
   numbers). A field added to the proto then reaches the registry, the game
   and `/api/registry/` with no reader to update. A test asserts bucket 1 is
   empty: every row path with a value appears in the registry.
   Cost to weigh: the game embeds these bytes, so prose (`description`,
   `lore`) grows the wasm. Measure; if it matters, the game decodes and drops
   prose at load rather than the registry omitting it.
   Read by the descriptor and gated: itemdb, npcdb, spelldb, callingdb,
   statusdb, ruledb, dialoguedb, bonedb. What is left, from a probe of each
   row against its registry's element message (2026-11-19):
   - grounddb: done. `Color` is read as a one-value message, like `Ulid`.
   - habitatdb: done 2026-12-16. Rows nest under `lawn:` and `flora:` as
     `Habitat` does, and every row is read by the descriptor and gated.
   - battledb: a row is not one `SquadStanceRule`; 43 keys need a home.
   - mapdb: done 2026-11-20. Every row is read by the descriptor and gated,
     the hand reader laid over the 59 built rows for their checks. Rows spell
     the layout `building_layout` (Astro takes `layout`), so it is renamed
     before the descriptor reads it. Unity's sprite import keys
     (`pixels_per_unit`, `pivot*`, `sorting_*`, …) are site-only.
   - professiondb: done. `kind` and `profession` are its site-only keys.
   - relicdb: done 2026-12-10. `Relic.description` is field 9, and every row is
     read by the descriptor and gated.
   - questdb: done 2026-11-20 (`kbve_registry::QUESTDB`), read by the
     descriptor alone. YAML `null` now reads as unset rather than "null".
3. **Move bevy_dungeon onto the registry** (`kbve_registry::ITEMDB` etc.), delete
   its JSON snapshots, then delete `ENUM_FIELDS`/`NPC_DEFAULTS` and
   `ENUM_PREFIX`. `/api/itemdb.json` and `/api/npcdb.json` remain as the site's
   search feed only, documented as the row dialect.
   Items moved (2026-11-20): bevy_dungeon decodes `kbve_registry::ITEMDB` and
   its 180-item `data/itemdb.json` (a September snapshot) is gone. `simgrid`
   keeps its own `ItemDb::from_json` over the row dialect, outside this crate's
   reach.
   Npcs moved (2026-11-20): the dungeon's cast is the npcdb rows tagged
   `dungeon` (the 26 the snapshot held), read from `kbve_registry::NPCDB`.
   Rows the snapshot had read without abilities now open with their own
   (venomfang's poison is one stack, not the legacy table's two).
   Professions and map moved (2026-11-20): `kbve_registry::PROFESSIONDB`, and
   `kbve_registry::MAPDB` filtered by `WorldObjectDef.tags` (new, field 80) to
   the 65 rows tagged `dungeon`. Quests moved the same day, the six tagged
   `dungeon`. bevy_dungeon's `data/` holds only `dialogue.json`, which is
   hand-authored and no table's copy.
   Done 2026-11-20: `ENUM_FIELDS`/`NPC_DEFAULTS`/`ENUM_PREFIX` are gone.
   `/api/mapdb.proto.json` serves the registry's canonical JSON, and
   `/api/npcdb.json` the rows as written, like the other search feeds.
4. **Point rareicon's row checks at the registry** once the fields they check
   are in it.
5. **Questdb and the other `docs/*db` tables without a registry** get one, so
   `/api/registry/` covers every table the site renders.

## Audit, 2026-12-15

At `3c8a8e258`, against the rules above.

| Check | State |
| --- | --- |
| Every table has a proto message and a `REGISTRIES` entry | partial |
| Every Astro collection uses a proto-zod schema only | partial |
| No consumer parses MDX directly | partial |
| No hand-written type mirrors a proto message | partial |
| `kbve-registry:check` runs in CI for every baked table | pass |
| A proto change regenerates every target | partial |

**Tables.** 15 are baked, committed and in `REGISTRIES`. Not baked: `tiledb`
(17 rows; `tilemap.proto` names it as its source of truth, but it reaches only
the site), and `abilitydb` (4) and `workflowdb` (2), which have no proto
message, collection or registry.

**Site schemas.** Every `I*Schema` builds on `@kbve/proto/*-schema`; the drift is
hand-written zod on top:

- `IObjectSchema` omits proto `scripts` and re-declares it as
  `AstroScriptBindingSchema`, though `kbve.item.v1.ScriptBinding` exists.
- `IQuestSchema` adds a flat top-level `objectives`; in proto objectives belong
  to a stage, and quest.proto calls the flat list superseded.
- `IMapSchema` hand-writes animation clips, rendering fields
  (`pixels_per_unit`, `pivot`, `sorting_layer`, …) and faction `heraldry`, none
  of which are in proto.
- `ITileSchema` hand-writes `role` and `animation`.
- battledb, bonedb, callingdb, statusdb, ruledb, grounddb, habitatdb and
  vehicledb render through the Starlight `docs` collection with no proto-zod
  check (the Rust baker still validates them). `IVehicleSchema` exists but is
  not wired into `content.config.ts`.

**Readers off the flow.**

- `/api/{itemdb,npcdb,mapdb,questdb}.json` re-convert from content collections
  instead of decoding the `.binpb` (`mapdb.proto.json` is fine). Read by
  `ItemLeaf`/`NpcLeaf`, the search palette, `llms-full.txt` and arcade solitaire.
- `crates/bevy_items/src/json.rs` maps `/api/itemdb.json` onto proto `Item` by
  hand; nothing outside the crate calls `parse_itemdb_json`.
- rareicon keeps twinned tables: creature stats, drinks, harvest yields and
  item keys hard-coded in Rust and held to the MDX by tests in
  `apps/rareicon/game/src/docs.rs`.
- `apps/arpg/web/registry-data.ts` repeats the `.binpb` → JSON decode that
  `proto-bundle.ts` does.
- Fine: `dev/rows.rs` (dev hot-reload through the registry's own reader) and the
  build-time art tools (`pack_icons.py`, `pack_adventurer.py`, `relic-art`).
- On the flow: arpg web (`@kbve/itemdb-data` from the `.binpb`), cryptothrone
  (`kbve_registry::ITEMDB`) and the bevy_* crates.

**Generation.** `proto-contract` covers buf format/lint, kbve-proto, the
descriptor and proto-zod, and fails on drift. `protoc-gen-kbve-ue-test` does the
same for `unreal/KBVERegistry`, and runs its decoders over the `.binpb`.

### Follow-ups, in order

6. Done in #71: Unreal is generated in CI and reads the `.binpb`.
7. Build `/api/{itemdb,npcdb,mapdb,questdb}.json` from `proto-bundle`, or retire
   them and move their consumers to `/api/registry/`. Delete `bevy_items::json`.
8. Move the site-only map, tile and item fields into proto, or drop them. Reuse
   proto `ScriptBinding` and stage objectives.
9. Bake `tiledb`; decide on proto for `abilitydb` and `workflowdb`.
10. Swap rareicon's twinned constants for registry reads as each system is
    touched (step 4).
11. One registry decode helper shared by kbve-web and arpg.
12. Derive `kbve-registry-check`'s `changes:` list, or test that it names every
    baked table.
