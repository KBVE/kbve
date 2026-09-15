# Retiring `kbve.schema` and `kbve.enums`

Two files leave the frozen tree in this change: `packages/data/proto/kbve/schema.proto`
(309 lines) and `packages/data/proto/kbve/enums.proto` (107 lines). Neither is
migrated into `packages/proto`, because the canonical packages already say, in
their own comments, that they replaced them.

## What reached what

`enums.proto` was imported by exactly one file: `schema.proto`. Nothing else in
the frozen tree imported either.

`schema.proto` produced two artefacts:

- `packages/data/codegen/generated/schema-schema.ts`, re-exported from the
  `generated/index.ts` barrel — and the barrel has **no importers anywhere in
  the workspace**. Every consumer imports the subpath
  (`@kbve/proto/mc_lot-schema`, `@kbve/proto/osrs-schema`, …), never the root.
- prost modules in `apps/kbve/axum-kbve`, via a `build.rs` that compiled
  `common`, `enums`, `snapshot`, `pool`, `schema` and `rcon` and a
  `src/proto/mod.rs` that `include!`d all six behind `#[allow(dead_code)]`.
  Grepping the crate's 88 source files for any of those six module paths
  returns zero hits. The attribute was load-bearing: without it the compiler
  would have said so.

## The canonical replacements

They are already written down:

```
// packages/proto/kbve/item/v1/item.proto
// Supersedes kbve.schema.Object, which carried a single flat set of fields with
// ...

// packages/proto/kbve/quest/v1/quest.proto
// Supersedes kbve.schema.Quest, which modelled objectives as a flat list with
// ...
```

The map half is `kbve.map.v1.WorldObjectDef` and friends in
`kbve/map/v1/object.proto`, which carries `WorldObjectType`, `ResourceType`,
`ContainerType`, `CraftingStationType` and `FootprintShape` — a superset of
`kbve.schema`'s `MapObject` / `MapResource` / `MapStructure` split, with the
`MapObjectType` two-value discriminator dissolved into `WorldObjectType`.

Enum by enum:

| `kbve.enums`         | Canonical                                | Note                                            |
| -------------------- | ---------------------------------------- | ----------------------------------------------- |
| `ItemCategoryFlag`   | `kbve.item.v1.ItemTypeFlag`              | Same bits; canonical adds CURRENCY, COSMETIC, DEPLOYABLE |
| `QuestObjectiveType` | `kbve.quest.v1.ObjectiveType`            | Canonical adds ESCORT, DEFEND, CRAFT, EXPLORE   |
| `QuestCategory`      | `kbve.quest.v1.QuestCategory`            | **Renumbered** — see below                       |
| `ResourceType`       | `kbve.map.v1.ResourceType`               | Canonical drops METAL/FOOD, adds FLOWER, MUSHROOM, CRYSTAL, WATER, ORE |
| `StructureType`      | `kbve.map.v1.WorldObjectType`            | BUILDING/WALL/TOWER/DECORATION fold into the 13-value archetype |
| `MapObjectType`      | `kbve.map.v1.WorldObjectType`            | Discriminator no longer needed                  |
| `BonusKey`           | —                                        | `kbve.schema.Bonuses` was already a flat message with the same six fields; nothing read the enum |
| `SpriteMeshType`     | —                                        | Unity sprite-import metadata; see below         |
| `PivotAlignment`     | —                                        | ditto                                           |
| `TextureWrapMode`    | —                                        | ditto                                           |

### `QuestCategory` was off by one

`kbve.enums.QuestCategory` numbered `QUEST_CATEGORY_MAIN = 0`;
`kbve.quest.v1.QuestCategory` numbers `QUEST_CATEGORY_UNSPECIFIED = 0`,
`QUEST_CATEGORY_MAIN = 1`. Identical names, shifted by one, and both were
generated into the Unity project side by side — `Generated/Proto/Quest.cs` is
built from the canonical file, so anything that had read a `kbve.schema` quest
blob and written a `kbve.quest.v1` one would have shifted every category by a
step. Nothing did, because nothing decoded `kbve.schema` at all. Retiring the
file is the fix; renumbering the canonical one to match a dead schema would not
have been.

## The Unity sprite-import fields have no canonical home, and that is deliberate here

`MapObjectBase` carried `pixels_per_unit`, `pivot` + `pivot_x`/`pivot_y`,
`mesh_type`, `extrude_edges`, `sorting_layer`, `sorting_index`,
`static_sorting`, `wrap_mode` and a whole `AnimationData` / `AnimationClip`
tree. Canonical `WorldObjectDef` has `optional string img = 25` and nothing
else visual.

Those fields are live, but not through this proto — they live in the Astro
content collection and are explicitly stripped on the way out:

```ts
// apps/kbve/astro-kbve/src/pages/api/mapdb.proto.json.ts
const ASTRO_ONLY_FIELDS = new Set([
    'pixelsPerUnit', 'pivot', 'pivotX', 'pivotY', 'meshType',
    'extrudeEdges', 'sortingLayer', 'sortingIndex', 'staticSorting',
    'wrapMode', 'animation', 'title',
]);
```

Giving them a canonical home belongs with the `mapdb` migration, where the
content that actually carries them lives. Inventing a `kbve.asset.v1.sprite`
here, from a file nobody writes, would be guessing at a shape.

## Recorded, not done

1. **`ItemCategoryFlags` exists three more times, hand-written.**
   `packages/unity/mmextensions/.../Common/ItemCategoryFlags.cs` and
   `apps/kbve/astro-kbve/src/data/types/ItemCategoryTypes.ts` both spell out the
   same twenty bits by hand, and both stop at `Pet`/`Soul` — neither has
   CURRENCY, COSMETIC or DEPLOYABLE, which `kbve.item.v1.ItemTypeFlag` has. Both
   are live. Generating them from the canonical enum is the follow-up.

2. **The `generated/index.ts` barrel exports 103 ambiguous names.** Across the
   33 generated schema files, 103 exported names are declared in more than one
   file — `RegistryMeta` and `Vec3D` in ten files each, `Extension` in nine,
   `QuestSchema` in two, `export type Object` in one. Under `export *` an
   ambiguous name is silently not re-exported, so a future
   `import { QuestSchema } from '@kbve/proto'` would fail or resolve by
   bundler order. It has never bitten because the barrel has no importers. The
   fix is either explicit re-exports or dropping the barrel; both are a
   separate change from this one.

3. **`apps/jobboard/build.rs` and `apps/rows/build.rs` still compile the frozen
   tree.** They are the two remaining prost consumers of `packages/data/proto`
   after this change, and unlike axum-kbve theirs is real — the generated types
   are used.

## Verification

- `cargo check -p axum-kbve` clean before and after; `Cargo.lock` loses `prost`
  and `prost-build` from the crate's dependency list.
- `moon run protobuf:lint` green end to end — format, build, verify-gen
  (ts 99, rust 40, csharp 97, python 97), breaking against `dev`.
- `buf lint packages/data/proto` reports 596 lines where `dev` reports 672. The
  76-line drop is the two deleted files; no new diagnostic appears, and no
  missing-import error does either. The frozen tree's lint failure is
  pre-existing on both sides.
- `check-descriptors.mjs` — 39 descriptors match their sources (was 40).
- `barrel-check.ts` clean.
- `astro-kbve:check` — 795 files, 0 errors, 0 warnings.
- `public/data/dashboard/proto.json` regenerated with the same script the daily
  content route runs; the diff is the two protos and the timestamp. Its own
  counters move `utility_only` 1 → 0 — the dashboard already classified
  `enums.proto` as reaching nothing.
