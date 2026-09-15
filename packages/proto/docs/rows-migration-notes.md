# `ows.proto` + `rows.proto` migration notes

Captured 2026-09-14 from `kbve/kbve` @ `packages/data/proto/ows/ows.proto`
(482 lines, 37 messages, 2 enums) and `packages/data/proto/rows/rows.proto`
(351 lines, 5 services).

**Status: landed as `kbve/rows/v1/`, and the Zod half moved with it.**
`apps/rows` still compiles the frozen protos — it vendors its generated `.rs`
and only regenerates under `BUILD_PROTO=1` — and is the follow-up.

---

## 1. ROWS replaces OWS, so there is one module

`rows` imported `ows` and `CharacterPersistence.GetByName` returned
`ows.Character` directly. Two packages, one server, and the seam was load
bearing in the worst way: the Zod generator filters by package, so nothing in
`rows` could resolve the `ows` types its RPCs returned, and `rows-schema.ts`
shipped referencing an undefined `CharacterSchema` — the only generated schema
in the repo that was genuinely broken rather than merely stale.

| file | what |
|---|---|
| `rows.proto` | tenancy, accounts, sessions, queue, `Pose`, the two shared enums |
| `rows_character.proto` | characters, stat blocks, classes, races |
| `rows_world.proto` | world servers, maps, instances, areas of interest |
| `rows_inventory.proto` | items and bags |
| `rows_ability.proto` | abilities and bars |
| `rows_social.proto` | chat and player groups |
| `rows_service.proto` | the five services and their wrappers |

Every message is still one table, and `customer_id` — the tenant key the whole
schema partitions on — stays on every row.

## 2. Defects fixed on the way in

### 2.1 Money was floating point, and the consumer knew it

`Character.gold`, `.silver`, `.copper`, `.free_currency` and
`.premium_currency` were `double`. The Postgres columns are integers, so
`apps/rows/src/convert.rs` casts every one of them at the proto boundary:

```rust
gold: c.gold as f64,
silver: c.silver as f64,
copper: c.copper as f64,
```

`xp`, `score` and `size` were widened the same way. They are `int64` (and
`int32` for `size`), which is also what `kbve.wallet.v1` counts in.

### 2.2 A field named for a name held an id

`Character.class_name` was the only place `apps/rows` could put a class id, so
it stringified one into it:

```rust
class_name: c.class_id.map(|id| id.to_string()),
```

`class_id` is a field. `class_name` is the display name it always claimed to be.

### 2.3 Three spellings of one server status

`WorldServer.server_status` was the `ServerStatus` enum,
`MapInstance.status` was a bare `int32`, and `ServerHeartbeat.server_status`
was a `string`. The heartbeat takes the enum; the instance gets
`MapInstanceStatus`, which is its own thing because an instance can drain while
its host is online.

### 2.4 A position could not be passed as one

`x, y, z, rx, ry, rz` appeared as six loose doubles on `Character`, again on
`AreaOfInterest`, and again in `UpdatePositionRequest`. They are `Pose`.

Not `kbve.common.v1.Transform`: that carries a quaternion and a scale, and
these are Euler degrees on things that have no scale. `Pose` holds
`kbve.common.v1.Vec3D`, which this migration adds — `Vec3F` is float and the
Postgres columns are double precision, which an open world needs.

### 2.5 Fourteen hand-rolled result types

Fourteen responses were `bool success` plus, in half of them, an
`optional string error` — so a caller could not tell a silent failure from a
success without knowing which half it was holding. All fourteen carry
`kbve.common.v1.Result`, which has a code as well as a message.

### 2.6 An RPC that could not report a miss

`GetByName` returned `ows.Character` directly, so a character that does not
exist and one with every field defaulted decode identically.
`GetCharacterByNameResponse` has a `Result` and an `optional Character`.

### 2.7 An RPC named for reading instances returned none

`GetZoneInstancesResponse` was `bool success` and a
`// TODO: define ZoneInstance message when needed`. `ZoneInstance` is defined.

`ZoneAssignmentRequest`/`Response` were defined in the file with a
`TODO(iris-grpc)` above them saying they were REST-only; `GetZoneAssignment` is
an RPC.

### 2.8 Foreign keys named as the rows they point at

`Ability.class` and `Ability.race` were `optional int32`. `class` is also a
keyword in two of the four languages this module generates — the C# generator
emits `Class_`. They are `class_id` and `race_id`.
`AreaOfInterest.area_of_interest_type` is `area_of_interest_type_id`.

### 2.9 Every timestamp was a string

`create_date`, `last_access`, `login_date`, `message_date`, `date_added`,
`debug_date`, `last_update_from_server`, `last_server_empty_date`,
`active_start_time`, `start_time`, `free_trial_started`, `join_dt` — twelve
`optional string` fields. All `google.protobuf.Timestamp`.

### 2.10 A 68-field character

`Character` was the table and not a shape anyone could pass around. The groups
are sub-messages — `Pose`, `Skills`, `Vitals`, `Attributes`, `CombatStats`,
`CharacterWallet`, `CharacterFlags`. The row is unchanged.

That also fixes `Class`, which ended with
`// Class uses same stat block as Character — omitted for brevity`: the class
template has never had one, and with the blocks as messages it is four
optional fields rather than a transcription.

### 2.11 `*_guid` strings → `kbve.type.v1.Uuid`

The Postgres columns are `uuid` and `apps/rows` holds them as `Uuid`, so the
string was a rendering that only the proto asked for.

## 3. Naming

- `ows.ChatMessage` is `RowsChatMessage`. `kbve.chat.v1.ChatMessage` already
  exists and is a live socket envelope with a platform and a sender identity;
  this is a per-tenant table row keyed by character. Sharing the name would
  read as a mistake at any call site importing both.
- The services gained the `Service` suffix buf's STANDARD lint asks for.
- `GetByName` → `GetCharacterByName` and `GetZoneInstancesForWorldServer` →
  `GetZoneInstances`, so each RPC matches its request type.
- `OWSVersion` → `SchemaVersion`, named for what it is rather than for the
  server this one replaces.

`ServerHeartbeat` and `ServerCommand` keep their names and are in `buf.yaml`'s
`ignore_only`. `HealthStream` is bidirectional and open for the life of a game
server; neither message is a request or a response, and `HealthStreamRequest`
would name a heartbeat after the stream that happens to carry it — the same
reasoning already recorded there for Redis's `RedisCommand`.

## 4. Open questions

1. **`rows.v1.Item` and `kbve.item.v1.Item`. RESOLVED: the catalogue wins.**
   `rows.v1.Item` and `rows.v1.ItemType` are deleted, and the inventories carry
   `item_key`, which is `kbve.item.v1.Item.key` -- the int32 that message
   already documents as "authored per item and stable across builds, primary
   lookup key for engines".

   The identity objection dissolved on a second look: `kbve.item.v1.Item`
   carries both a `Ulid id` and that `key`, so the integer ROWS wants was
   already there. Every field the ROWS message had -- name, weight, stacking,
   prices, tier, mesh, icon, description -- the catalogue has, usually with
   more behind it.

   The tenancy objection was real but moot. `ows.Items` is keyed
   `(CustomerGUID, ItemID)`, so a customer could in principle author an item
   the catalogue had never seen. Nobody had decided they should, because
   nothing implemented it: `apps/rows` has no item repository, no item service
   and no item model, and the seed creates an empty bag and no items. Deleting
   the second definition costs nothing and stops the two drifting before
   either has a consumer.

   This is a breaking change to a package that landed the same day, against a
   module that is not published -- `@kbve/protobuf` is `private`, there is no
   `buf push` in CI, and `kbve.rows.v1` has no consumers.

   Not resolved here: the `ows.Items` and `ows.ItemTypes` Postgres tables still
   exist and are now unreferenced. Dropping them is a dbmate migration.
2. **`custom_data` and `*_custom_json`.** Seven free-text JSON fields. They
   stay text, for the reason `kbve.wallet.v1.CouponTemplate.reward_payload_json`
   does: the service parses exactly those bytes.
3. **`SetZoneInstanceStatusRequest.instance_status` is still `int32`.** It
   predates `MapInstanceStatus` and the mapping between them is the app's to
   confirm.

## 5. Follow-up

`apps/rows/build.rs` compiles `ows/ows.proto` and `rows/rows.proto` from the
frozen tree into vendored `src/proto/*.rs`. Repointing it at `kbve.rows.v1`
means rewriting `convert.rs`, `grpc.rs` and `service/*.rs` for the renames
above — and deleting the casts in 2.1 and 2.2, which is the point.
