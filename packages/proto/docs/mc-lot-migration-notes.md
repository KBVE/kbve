# `mc_lot` migration notes

Captured 2026-09-15 from `kbve/kbve` @ `packages/data/proto/kbve/mc/mc_lot.proto`
(288 lines).

**Status: landed as `kbve/mc/v1/mc_lot.proto`, and the Zod half moved with it.**

This is the fourth and last file of the frozen `kbve.mc` package, and the only
one that was not a content registry. It describes a live JSON transport rather
than MDX, which changes what "migrating" it means: the wire had to come out
byte-identical.

---

## 1. Four copies of one set of shapes

The lot surface is described four times, and only the last two are connected:

| where | what it is | enums as |
|---|---|---|
| `packages/data/sql/schema/mc/mc_lot.sql` | the tables and the `public.proxy_*` RPCs | `SMALLINT` domains |
| `crates/kbve/src/lot/types.rs` | `*Row` structs read from those RPCs | Rust enums |
| `apps/kbve/axum-kbve/src/transport/mc_lot.rs` | `*Dto` structs — **the wire** | `i16` |
| `packages/data/proto/kbve/mc/mc_lot.proto` | this file | proto enums |

Nothing generates any of the first three from any of the others. The proto
generates only the browser client's Zod, so it is a description of a wire it
does not produce — which is how the defect in §2 survived.

## 2. The enums disagreed with the wire, by one, on purpose

The frozen enums bought a proto3 `UNSPECIFIED` zero by numbering every real
value one higher than the SQL domain:

```protobuf
MC_LOT_STATE_UNSPECIFIED  = 0;
MC_LOT_STATE_VACANT       = 1;  // SQL 0
...
MC_LOT_STATE_DEMOLISHING  = 5;  // SQL 4
```

The transport puts the SQL value on the wire. So a consumer decoding `4` as
`MCLotState` got `UNDER_BUILD` for a lot that was `DEMOLISHING`, and every
other value was wrong the same way. The same offset was applied to
`MCBuildApplyState` and `MCBuildActionKind`.

Nothing hit it, because nothing decodes these as proto enums: the Zod config
overrode all ten enum-typed fields back to `z.number().int().min(0).max(4)`,
and the generated Rust never included the frozen tree. It was a trap rather
than an outage, but it was a trap aimed squarely at the next consumer.

The canonical enums number their values as the domain numbers them:

```protobuf
LOT_STATE_VACANT = 0;
```

`buf.yaml` carries an `ENUM_ZERO_VALUE_SUFFIX` ignore for this file, with the
reason written out: each zero here is also the column's own `DEFAULT`, so an
unset field decodes to what the database would have stored — vacant, queued,
build.

### The const arrays now line up by construction

`MCLotsShell.tsx` renders a state as `MCLotStates[state]`. That worked only
because the generator drops the zero value by default, which cancelled the
offset exactly. The comment in the frozen proto even said so:

> the SQL/wire value is one less than the enum number so the const_array Zod
> literals come through in SQL-order: `MCLotStates[sqlValue] === proto label`.

Two deliberate off-by-ones cancelling is not a design. With the numbering
fixed, the config sets `skipUnspecified: false` and the array is the enum, in
order, indexed by its own values. The emitted array is unchanged.

## 3. The value sets the SQL knew and the wire schema did not

`mc.schematic.category` is `TEXT` with a `CHECK` constraint naming seven
values. Between the database and the browser nothing restated them: the proto
had `string category`, the generated Zod had `z.string()`, and
`listSchematics(category?: string)` would send any string at all.

It is `SchematicCategory` now. A proto enum is a string in protojson and a
`z.enum` in the generated Zod, so this tightens validation without moving the
wire.

The seven values were confirmed against a third, independent copy:
`apps/kbve/astro-kbve/src/data/schema/mc/schematic.ts` hand-wrote the same
`MCSchematicCategorySchema` for the MDX catalogue. That file now takes
`MCSchematicCategories` from the generated module, so the ladder has one
definition instead of two.

## 4. Request shapes the proto never had

Six of the transport's request shapes had no message. Three of them the
browser client hand-rolled instead — including the keyset cursor, whose three
fields must be supplied together or the SQL raises `22023`, and which was
three loose optional parameters on both sides. `LotCursor` makes the
all-or-nothing rule a type.

All six are messages now, with the transport's defaults recorded in comments:
`world` = `minecraft:overworld`, list `limit` = 256, viewport `limit` = 1000,
claim `limit` = 32, stale sweep = 300s/128, failed listing = 100, repair
`dry_run` = true.

The browser client sends `limit: 64` for the lot lists, where the transport's
own default is 256. Both are legal; they were simply never written down in the
same place before.

## 5. Constraints applied to requests, not to responses

The SQL enforces eight invariants that nothing between it and the browser
stated: `lot_id` matches `^[A-Za-z0-9:_-]{3,96}$`, `schematic_id` matches
`^[A-Za-z0-9:_/-]{3,128}$`, `world` is a namespaced dimension id, `anchor_y`
is between -64 and 319, `tier` is 1..10, `dims_y` is at most 384, prices are
non-negative, chunk area is at most 262144.

These are refinements on the **request** messages only. On a request the
client is the producer, and catching a malformed id before the round trip is
a win. On a response the producer is the database, which already enforces
them; tightening the read schema would only convert a server bug into a
browser exception. The invariants are written into the response messages as
comments instead.

## 6. What deliberately did not change

**The four lot views still repeat their bounds fields.** `VacantLot`,
`OwnedLot`, `ViewportLot` and `ServiceLot` restate up to twelve coordinate
fields each, and a shared `LotBounds` message is the obvious cleanup. It would
nest the JSON, and these four are projections of one table onto one flat shape
that a live client parses. The repetition is the cost of not moving the wire.

**Identifiers stay textual.** `kbve.type.v1.Uuid` is 16 bytes; this transport
carries UUIDs as the 36-character text form, and so do the timestamps
(RFC 3339 strings, not `google.protobuf.Timestamp`). A proto that described
them as anything else would be describing a different wire.

**`price_credits` and `price_khash` stay two fields.** This is the pattern
`kbve.vm.v1.VmCharge` dropped in favour of `kbve.wallet.v1.CurrencyKind`, and
the lot surface should follow — but the SQL derives one wallet idempotency
slot per currency leg from `mc._derive_idem_key`, the axum DTOs carry the two
fields, and `MCLotsShell.tsx` renders `fmtPrice(credits, khash)`. Collapsing
them is a change to a live purchase path, and it belongs in a PR that moves
all three together.

**`OkResponse` stays `{ ok: bool }`** rather than becoming
`kbve.common.v1.Result`. Same reason: the transport emits `OkDto`, and `Result`
carries `success`, `message` and `code`.

## 7. The schematic catalogue is the next piece

`mc_schematic` is an MDX frontmatter key on eight pages, parsed by
`MCSchematicFrontmatterSchema` in `schematic.ts` and rendered by
`MCSchematicPanel.astro`. It is ahead of `Schematic` in the same way the block
catalogue was ahead of `Block`:

- five fields the API projection withholds or lacks — `resource_path`,
  `enabled`, `tags`, `about`, and the display name
- the MDX calls it `display_name`; the column and the wire call it `name`
- `about` is `{ summary, lore }`, where `kbve.mc.v1.About` is
  `{ description, lore, note }` — a third spelling of the same block of prose

No message was added for it here, because nothing generates that schema yet
and an aspirational message in a file that otherwise describes a live wire is
how the two drift apart again. It is cheap when it happens: eight pages, so
renaming `summary` to `description` is eight edits, not a corpus migration.

## 8. Verification

The generated Zod was diffed against its previous output. Every existing
export kept its name and its meaning: `schemaNames` and `typeNames` hold the
`MC` prefix on the TypeScript side, so `api.ts` and `MCLotsShell.tsx` needed
no edits at all. The three const arrays are byte-identical. The only changes
to existing schemas are tightenings: ten `z.number().int().min(0).max(4)`
fields became literal unions derived from the enum, and `category` became the
seven-value enum.

`buf build`, `lint`, `format --diff --exit-code` and `breaking` against `dev`
pass. `barrel-check` is clean. `astro check` is unchanged.
