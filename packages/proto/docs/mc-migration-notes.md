# `mc_items` / `mc_blocks` / `mc_enchants` migration notes

Captured 2026-09-15 from `kbve/kbve` @ `packages/data/proto/kbve/mc/`
(`mc_items.proto` 232 lines, `mc_blocks.proto` 121, `mc_enchants.proto` 114).

**Status: landed as `kbve/mc/v1/`. The Zod half has not moved.**

`kbve/mc/mc_lot.proto` has **not** migrated. It is a live claim-and-build
surface with its own request and response wrappers rather than a vanilla
registry, nothing here imports it, and it is the only one of the four with a
codegen registry entry today.

---

## 1. The catalogue was ahead of the schema

The MDX is the source of truth and it had grown past the proto. Surveyed
across 2168 pages:

| field | pages | in frozen proto |
|---|---|---|
| `mc_block.about` | 1104 | no |
| `mc_block.faq[]` | 4372 entries | no |
| `mc_block.uses[]` | 1605 entries | no |
| `mc_block.found_in[]` | 2115 entries | no |
| `mc_block.content_rev` | 1104 | no |
| `mc_item.faq[]` | 3862 entries | no |
| `mc_item.content_rev` | 999 | no |

`Block` was describing roughly half of what the catalogue carries. All seven
are fields now.

The Zod side had them, because `apps/kbve/astro-kbve/src/data/schema/mc/*.ts`
is hand-written and was kept current while the proto was not — the same split
`osrs` had before #17450, and the reason that file had **two** definitions of
the same FAQ shape (`MCFaq` in `items.ts`, `McBlockFaq` in `blocks.ts`). One
`Faq` message serves both.

## 2. One package, two spellings of its own prefix

`MCItem`, `MCRarity` and `MCRecipe` sat beside `McBlock`, `McBlockDrop` and
`McEnchant` in package `kbve.mc`. The prefix is gone rather than picked:
`kbve.mc.v1.Item` already says which game it is, the way `kbve.osrs.v1.Item`
does.

## 3. Defects fixed on the way in

### 3.1 Two rarity ladders in one package

`MCRarity` (4 values) and `MCEnchantRarity` (4 values) described the same
concept with different numbering, in the same package. `kbve.common.v1.Rarity`
already names both in the list it exists to replace:

> Replaces the per-domain rarity ladders (ItemRarity, NpcRarity, SpellRarity,
> MemeRarity, MCRarity, MCEnchantRarity) …

Both are that enum now. An enchant simply never emits above `VERY_RARE`.

### 3.2 Three representations of the tool ladder

- `MCItem.tier` — the `MCToolTier` enum
- `MCItem.mining.tier` — `int32`, "1 = wood, 2 = stone, ..., 6 = netherite"
- `McBlock.required_tool_tier` — `int32`, "0 = hand OK, 1..6 = wooden..netherite"

Three spellings of one ladder, and a block and the tool that mines it could not
be compared without knowing which. All three are `ToolTier`; zero is
`TOOL_TIER_UNSPECIFIED`, which is what "hand will do" meant.

### 3.3 Two tool enums, one of them a comment

`McBlockTool` typed the block side. The item side had
`MCMiningProfile.tool_type`, a `string` listing the same values in a comment,
so a typo on an item went unvalidated against the blocks it could mine. One
`Tool`, shared.

### 3.4 Stringly-typed fields with fixed value sets

`MCRecipe.kind` (10 values), `MCRecipe.station` (10), `MCEquipment.slot` (6)
and `MCFood.eatable` (3) each documented their legal values in a comment. Each
is an enum. The Zod side already had `McRecipeKinds` and `McCraftingStations`
as const arrays, so the values were agreed — just not by the schema.

### 3.5 `MCEnchantCompat` is kept, deliberately

It is a message wrapping a single `repeated string`, which usually means it
should be the list. It stays because the MDX authors it as `enchants.allowed`
on 523 pages, and flattening it would be a content migration for a cosmetic
gain.

## 4. Field names were preserved

Where a field changed type, the **number** is reserved and the name is not:
`rarity`, `kind`, `station`, `slot`, `tool_type`, `tier`, `best_tool` and
`required_tool_tier` all keep their spelling. These are MDX keys on thousands
of pages, and renaming them would have turned a schema change into a content
migration for no reason.

## 5. What the Zod flip will cost

Not done here, and it is not free. Two fields are authored as numbers and are
enums now:

- `mc_block.required_tool_tier: 0` — 1104 pages
- `mc_item.mining.tier: 3` — 24 pages

Both need the value written as the enum's string form. Everything else lines
up: `best_tool: axe`, `material: redstone`, `rarity: common`, `kind: shaped`
and `station: crafting_table` are already the lowercase strings the generator
emits.

The hand-written Zod schemas also carry `.default()` on most fields, which the
generator does not emit. 142 of 1104 blocks omit `best_tool` and rely on the
default, so the flip needs those defaults expressed in the config rather than
assumed.

## 6. Open questions

1. **`kbve.mc.v1.Item` and `kbve.item.v1.Item`.** They stay separate, for the
   reason `kbve.osrs.v1` is separate: this describes a different game's data,
   with that game's numeric ids, stack sizes and data versions. It is not the
   `rows.v1.Item` case, where a placeholder table duplicated KBVE's own
   catalogue.
2. **`mc_lot.proto`.** Its own migration. It carries `price_credits` and
   `price_khash` as two fields, which is the pattern `kbve.vm.v1.VmCharge` had
   before it took `kbve.wallet.v1.CurrencyKind`, and an `MCOkResponse` that is
   `kbve.common.v1.Result`.
