---
audited: 2026-11-26
status: draft
issues: [161]
---

# rentearth SQL audit

Tracked in [#161](https://gitlab.com/kbve/workspace/-/work_items/161).

Production's `rentearth` schema was written for the Unity/Axum RentEarth and
predates dbmate. This is the evidence for rebuilding it through migrations
against the Bevy game in `apps/rentearth/game`. Decisions are the owner's; the
mapping in section 4 is a draft.

Read on the standby `kilobase/supabase-cluster-8` (`pg_is_in_recovery() = t`),
2026-11-26. Full dump: [rentearth-schema-2026-11-26.sql](rentearth-schema-2026-11-26.sql).
Counts only; no row contents were read beyond the archetype and item slugs.

## 1. Snapshot

Schema size 1 MB. Tables owned by `supabase_admin`; every table has RLS on.
Schema ACL `{postgres=UC, service_role=U}`: `anon` and `authenticated` have no
USAGE and no table grants. `PGRST_DB_SCHEMAS` still serves `rentearth`
(`kube/postgrest/manifests/postgrest-deployment.yaml:42`).

### Tables

| Table | Rows | Columns |
| --- | --- | --- |
| `character` | 7 | id, user_id, slot (0-9), first_name, visual_type, behavior_flags, emotional_flags, archetype_flags, level, experience, created_at, updated_at |
| `character_appearance` | 7 | character_id + 20 smallint sliders (skin, body, face, eyes, brows, nose, mouth, hair, facial hair, scar, tattoo, accessory_1/2, voice) |
| `character_stats` | 7 | position + last-safe position + yaw; 8 attributes (STR AGI CON INT WIS CHA LCK FTH); unspent_skill_points; 3 pools cur/max; 19 derived stats; combat_rating, rested_xp, current_zone, last_login_at, total_playtime |
| `character_state` | 7 | state_proto bytea, session_revision |
| `character_progress` | 7 | story/dialogue/tutorial/achievement flag bitfields; rep_farmers/merchants/explorers/craftsmen |
| `character_progress_state` | 7 | dialogue_history, reputation_data, quest_state, npc_storylines (bytea) |
| `inventory` | 7 | items_proto bytea, gold, last_revision |
| `archetypes` | 12 | slug, description, archetype_flags, unlock_flags, companion_slugs[], sort_order, is_active, version |
| `archetype_states` | 12 | base_stats, stat_growth (bytea); prefab_local, prefab_network, icon_reference (Unity paths) |
| `item_definitions` | 19 | slug, display_name, category, rarity, bind_type, max_stack, equipment_slot (11 slots), required level/archetype, base_* stats, prices, icon/prefab/mesh paths |
| `chunk_modifications` | 0 | (world_id, chunk_x, chunk_z), mod_data bytea, modified_by -> auth.users |
| `world_config` | 0 | world_id, world_seed, terrain_config bytea (FastNoise), chunk_size, world_bounds |

What the 7 characters hold, in aggregate: 5 distinct users; created
2025-12-30, last written 2026-03-03; every one level 1 with 0 XP, zone
`starting_area`; every `items_proto` and `state_proto` is empty.

Archetypes: warrior, mage, rogue, healer, ranger, paladin, necromancer, bard,
merchant, craftsman, farmer, explorer.

Items: bread, cloth, cloth_pants, cloth_shirt, gold_coin, health_potion_small,
herb, hunting_bow, iron_ore, leather, leather_boots, leather_gloves,
mana_potion_small, rusty_dagger, stone, water_flask, wood, wooden_staff,
wooden_sword.

Every child table keys on `character_id` with `ON DELETE CASCADE`;
`(user_id, slot)` is unique.

### Functions

All `plpgsql`/`sql`, `SECURITY DEFINER`, `search_path = ''`, `REVOKE ALL FROM
PUBLIC`, EXECUTE for `service_role` only. All owned by `service_role` except
`grant_skill_points_on_levelup` (owned by `supabase_admin`). Every one takes
`p_user_id` as an argument and "validates ownership" against it, so it is safe
only while service_role is the sole caller.

| Function | Returns | Does |
| --- | --- | --- |
| `create_character(user_id, slot, first_name, username, archetype_slug, visual_type, spawn_x/y/z)` | json | inserts the character and all six child rows |
| `delete_character(user_id, slot)` | bool | |
| `list_characters(user_id, username)` | json | select screen, "first_name of Haus username" |
| `load_character(user_id, slot, username)` | json | |
| `load_party(user_id, username, primary_slot)` | json | all of a user's characters as a party |
| `save_character_state(user_id, character_id, state_proto, world_xyz, yaw, last_safe_xyz, hp/mp/sp, zone, level, xp, playtime_delta, behavior/emotional flags)` | bool | |
| `save_inventory(user_id, character_id, items_proto, gold)` | bool | |
| `get_appearance` / `save_appearance(user_id, character_id, 20 sliders)` | json / bool | |
| `allocate_skill_point(user_id, character_id, attribute)` | json | |
| `respec_attributes(user_id, character_id, gold_cost = 1000)` | json | |
| `recalculate_derived_stats(character_id)` | void | |
| `list_archetypes()` / `list_items(category, slot)` / `get_item(slug)` | json | catalogs |
| `get_world_config(world_id)` / `get_chunk_modifications(world_id, coords[])` / `save_chunk_modification(...)` | json / bool | terrain |
| `get_characters_for_profile(user_id)` | table, 14 cols | profile summary |
| `get_character_full_for_profile(user_id, character_id)` | table, 56 cols | profile sheet: position, stats, appearance |
| `grant_skill_points_on_levelup()` | trigger | +1 point per level |
| `trg_touch_updated_at()` | trigger | |

### Triggers and policies

- `trg_character_levelup` AFTER UPDATE OF level on `character`; a
  `touch_updated_at` BEFORE UPDATE trigger on every table except
  `chunk_modifications` and `world_config`.
- `service_role_all` (USING true) on all 12 tables.
- `authenticated` SELECT policies on archetypes, item_definitions,
  chunk_modifications, world_config and the owner's own rows of the character
  tables. All dead: `authenticated` has no USAGE on the schema.

### Migrations already touching it

- `schemas/sql/dbmate/migrations/20261119230000_index_foreign_keys.sql:62`
  creates `chunk_modifications_modified_by_fkey_idx` (guarded by `to_regclass`).
- `schemas/sql/dbmate/migrations/20261119220000_advisor_trigger_functions_and_mail_initplan.sql:19`
  revokes trigger-function EXECUTE across a schema list that includes rentearth.
- `schemas/sql/dbmate/prod-parity-ignore.txt:6-9` hides rentearth from the
  parity diff until #161 lands.

The functions name protobuf payloads (`CharacterState`, `Inventory`,
`CharacterAppearance`) that no longer exist in `schemas/proto`; only
`TerrainConfig` survives (`schemas/proto/kbve/map/v1/terrain.proto:45`).

## 2. Who uses it today

| Caller | What |
| --- | --- |
| `services/api/profile/src/rentearth.rs:284` | `rpc/get_characters_for_profile`, service-role key, `Content-Profile: rentearth` |
| `services/api/profile/src/rentearth.rs:351` | `rpc/get_character_full_for_profile` for the most recently played character (`:388-410`) |
| `services/api/profile/src/state.rs:171` | enriches every profile lookup with the above |
| `services/api/profile/src/http.rs:150,187` | `build_profile_json` emits the whole `RentEarthProfile`, active sheet included, on public `/api/v1/profile/{username}` (`:231`) |
| `services/api/profile/src/page.rs:237`, `templates.rs:38` | `/@{user}` character list and hours played |
| `apps/kbve/web/src/components/providers/AskamaProfileProvider.astro:45,70-77` | "RentEarth characters" block of the profile template |
| `apps/kbve/web/src/data/openapi.json:5123` | `RentEarthProfile` in the published API schema |

Nothing writes it. The writers were Axum (`"Called by Axum with
service_role"` in the function comments) and Unity (prefab paths, "consumed by
Unity/Rust during login"); neither is in the tree, and `axum-rentearth`'s last
manifests went in `8b7477bd2` (2026-11-21). The only live rentearth
deployment is `rentearth-web`, which has no credential or database
(`apps/rentearth/web/server/src/main.rs:3`).

The new game neither reads nor writes any of it: `apps/rentearth/game` has no
Supabase, PostgREST or HTTP client dependency
(`apps/rentearth/game/Cargo.toml`).

## 3. The new game's model

Everything is in-process ECS state, seeded from baked docs rows; nothing a
player does outlives the process except UI settings and the city kit.

| Concern | New game | Where |
| --- | --- | --- |
| Player character | one fixed MetaHuman, `rentearth-technician`; no creation, slots or names | `game/src/model.rs:22`, `docs/npcdb/rentearth-technician.mdx` |
| Companion | `rentearth-lucky`, spawned beside the player | `game/src/people.rs:371`, `docs/npcdb/rentearth-lucky.mdx` |
| Appearance | baked MetaHuman meshes; what is worn is `Wears`, per gear slot from an outfit | `game/src/gear.rs:89`, `game/src/inventory.rs` (Equipment -> Wears) |
| Gear slots | Head, Torso, Back, Hands, Legs, Feet, Weapon (7) | `game/src/gear.rs:47` |
| Inventory | `Bag(Grid<Item>)` cell grid (Diablo-style footprints) + `Equipment(BTreeMap<Slot, Item>)`; fixed starting kit | `game/src/inventory.rs:37,47,50`; `crates/bevy_inventory` |
| Item catalog | `docs/itemdb` baked as `kbve_registry::ITEMDB` (`kbve.item.v1.ItemRegistry`), plus the game's own gear rows | `game/src/items.rs`, `game/assets/gear/items.json`, `schemas/proto/kbve/item/v1/item.proto` |
| Stats | health/mana/stamina pools from npcdb `adventurer`; no attributes, levels, XP, skill points | `game/src/vitals.rs:8,79`, `docs/npcdb/adventurer.mdx` |
| Money | none | |
| Story progress | dialoguedb conversations played live; nothing remembered | `game/src/story/mod.rs` |
| Vehicles | vehicledb frames; a fit is proto state "but no table holds one" | `game/src/drone.rs`, `docs/plans/vehicledb-ships/README.md:39-41` |
| World | one planet on a hex grid; city from mapdb; edits only by the dev kit to `additions.json` in assets | `game/src/planet.rs`, `game/src/kit.rs:1,144`, `docs/mapdb/cirrus*.mdx` |
| Local files | `rentearth/settings.json`, `rentearth/windows.json` (config dir), bake cache | `game/src/language.rs:90`, `game/src/ui.rs:231`, `game/src/people/baked.rs:758` |

The nearest precedent for a game's persistence is rareicon's
(`docs/plans/rareicon-persistence/README.md`): server-side SQLite first, in a
shape Postgres takes over later.

## 4. Draft mapping (for the owner to decide)

| Production object | New-game counterpart | Draft | Reason |
| --- | --- | --- | --- |
| `character` | the one fixed player figure | rewrite | keep a per-user row only if accounts/saves are wanted; slots, visual_type and the three flag bitfields have no meaning now |
| `character_appearance` | outfit/`Wears` per slot | drop | 20 sliders for a Unity customiser; MetaHumans are baked, not slid |
| `character_stats` | `Vitals` (3 pools) + position | rewrite | 8 attributes and 19 derived stats do not exist; position/pools/playtime might |
| `character_state` | none | drop | opaque blob of a proto that no longer exists; all 7 empty |
| `character_progress` | story/dialogue state, not persisted | drop or rewrite later | four Unity-era factions; story progress would key on dialoguedb refs |
| `character_progress_state` | none | drop | bytea of undefined protos |
| `inventory` | `Bag` + `Equipment` | rewrite | grid + 7 slots, items by itemdb ref; a proto (`kbve.item.v1`) payload or rows, and no gold |
| `archetypes`, `archetype_states` | none (single fixed character); some slugs exist as npcdb/callingdb rows | drop | class data belongs in docs db rows, not SQL; Unity prefab paths are dead |
| `item_definitions` | `docs/itemdb` + `assets/gear/items.json` | drop | catalog lives in docs db; 7 of 19 slugs have an itemdb row (iron_ore, leather_boots, leather_gloves as kebab-case refs) |
| `chunk_modifications`, `world_config` | hex planet + mapdb; no player terrain edits | drop | both empty; FastNoise chunk model replaced |
| `create/delete/list/load_character`, `load_party` | none | drop | no character select |
| `save_character_state`, `save_inventory` | none yet | rewrite when saves exist | |
| `get/save_appearance`, `allocate_skill_point`, `respec_attributes`, `recalculate_derived_stats`, `grant_skill_points_on_levelup` | none | drop | systems not in the new game |
| `list_archetypes`, `list_items`, `get_item` | `kbve_registry` baked registries | drop | served from docs db at build time |
| `get_world_config`, `get_chunk_modifications`, `save_chunk_modification` | none | drop | |
| `get_characters_for_profile`, `get_character_full_for_profile` | none | rewrite or drop | the profile page is the only reader; its shape depends on question 4 |
| `trg_touch_updated_at` | | keep if any table stays | |
| `authenticated` policies | | drop | unreachable today |
| `rentearth` in `PGRST_DB_SCHEMAS` | | drop unless a new reader needs it | already flagged in `docs/plans/security-audit-2026-11/db-b.md:37,94` |

If the rewrite lands, it is one dbmate migration that creates the new schema
(owned by `postgres`, not `service_role`) and drops the old objects, with
`prod-parity-ignore.txt:6-9` removed in the same change, and the profile
service changed with it so its RPCs do not 404.

## 5. Open questions for the owner

1. **The 7 characters (5 users, all level 1, empty bags).** Drop them, or
   carry anything (existence, name, created_at) into the new model?
2. **The 12 archetypes and 19 item definitions.** Confirm they are dropped,
   not ported to docs db rows. Any of the 19 wanted in `docs/itemdb`?
3. **Does the new game persist per player at all, and where?** Client-local
   save file, a game server (rareicon-style SQLite then Postgres), or
   Postgres directly via an API? This decides whether any table is kept.
4. **What should `/@{user}` show for RentEarth?** Nothing until saves exist;
   a played/owned marker; or a sheet from the new model. Today the public
   `/api/v1/profile/{username}` returns the active character's world
   position, stats and appearance; should any of that stay public?
5. **One character per account, or several?** Slots and "of Haus username"
   naming go away with a single fixed Technician.
6. **Keep `rentearth` served by PostgREST?** Only the profile service calls
   it, with the service-role key.
7. **Order of the change**: drop the profile service's RentEarth enrichment
   first, or ship the rewritten RPCs and the profile change together?
