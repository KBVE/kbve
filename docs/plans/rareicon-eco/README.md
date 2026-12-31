---
audited: 2026-11-26
status: partial
issues: [123]
---

# Rareicon — Eco Update

Tracked in #123.

The world has landforms now (cliffs, rivers with beds, mountain ranges) but one
ecology. A biome changes only the colour of rock: the lawn, its flowers and
tufts, the trees, the creatures and the map are the same green field from the
desert's edge to a mountain's heart. This update makes each biome a place you
can tell you are in by everything in it, and makes biomes something the world
lays out rather than a stand-in noise.

Two rules from the rest of the game hold throughout:

- **Data, not code.** What a biome looks like and what lives in it is a row in
  `docs/*db`, baked by `kbve-registry`; code holds the rules only.
- **One world rule.** Where a biome is, and anything the server rules on
  (what spawns, what can be gathered, where trees stand), is decided once in
  `rareicon_world` and read by both ends. A change to it moves the protocol and
  ships client and server together.

Rock, cliff faces and river beds are baked offline in `tools/kit` (fixed
camera, tint-only day and night). Trees and plants are not: new species are
grown by the game's own procedural painters (`scenery/tree.rs`, `flora.rs`), so
they keep the feel the world's trees already have.

## Decided

- **Biomes in the first cut:** grassland, forest, mountain — the three the
  world lays today. Desert, wetland and tundra wait for a later cut.
- **Lawn:** the turf already has its variants (25 tuft sheets, dry grass,
  three tones); each biome repaints and reweights them so its grass has its own
  feel, rather than new art.
- **Trees:** new species through the procedural tree painter, not Blender.

## Where things stand

| Layer | Today | Biome-aware? |
| --- | --- | --- |
| Rock, earth, moss of walls, stones, stairs | `docs/grounddb` rows, painted by `iso/wall.wgsl` | yes |
| Where a biome is | `ground::biome_at`: mountain where a massif rises, else a 72-tile noise of grassland or forest | stand-in; desert, swamp, tundra never laid |
| Lawn | `game/world/terrain.rs` `PALETTE`, `DRY_GRASS`, 243-layer tileset | no |
| Flowers | `props::has_plant`, `yields::flower_species_at`, five species in code | no |
| Tufts | `iso/tufts.rs`, one `RAMP` | no |
| Trees | `props::tree_at` one density, `shape_at` 64 shapes of one species | no |
| Creatures | `fauna.rs` hash per tile; npcdb `spawn_rules` has only zone and weight | no |
| Map | `ui/map.rs` ramps generated from the lawn constants | no |
| Rivers, mountains | constants in `river.rs`, `height.rs` | n/a, not data |

## Phases

Each phase lands on its own, green, behind nothing: the world is playable
after every one.

### 1. `habitatdb` — what lives in a biome, as data (landed)

A new table beside `grounddb`, one row per biome, written the way grounddb was
(`schemas/proto/kbve/map/v1/habitat.proto`, `kbve-registry/src/habitatdb.rs`,
`data/habitatdb.binpb`, drift test, moon inputs), read at runtime by
`rareicon_world::habitat`. The grassland row holds today's numbers exactly, so
nothing changes until a consumer reads it. A row holds:

- **lawn**: grass ramp (shade, sun, light), dry-grass ramp and how much of the
  biome goes dry, tuft ramp, how bare the ground wears;
- **flora**: tree density, the tree builds it grows and their weights, flower
  species and weights, how thick the meadow is;
- **fauna**: creature weights by npcdb row, so a wolf is a forest's and a
  chicken a farm country's;
- **its ground**: the grounddb row it stands on.

Fauna weights join the row in phase 5. Rows: grassland, forest, mountain.

### 2. Laying biomes out

`biome_at` becomes a rule rather than a stand-in, in `rareicon_world`:

- **climate fields**: warmth and wetness, each a slow warped noise, with
  height cooling and rivers wetting what is near them;
- **landform first**: a massif is mountain whatever its climate; a river's
  floodplain leans wet; a dry warm region far from rivers is desert;
- **edges as ecotones**: a band where two biomes mix tile by tile, so a forest
  thins into grassland rather than stopping at a line;
- **memoised at whole points** as the river course is (`memo::Points`), since
  every lawn tile, tree and spawn will ask it.

Offsets are searched (as the rivers' were) to keep the baked towns, the spawn
and the shared test wall in biomes that suit them. World rule change: protocol
bump, paired release.

### 3. The lawn follows the biome, and the seasons (landed)

The lawn and its tufts are still baked in the grassland's colours; the ground
shader knows those seven colours and paints each as the habitat it stands in
grows it. Which habitat is read off the shade field's blue, laid per chunk off
the frame, and each pixel reads it a little way off where it stands, so one
biome's grass gives into the next as a scatter over a tile rather than at a
line. Each habitat turns toward its spring, autumn and winter tints by how far
the year is into each (`iso::globals` slot 2), summer being the lawn as it is.

Still to follow: `wall.wgsl`'s copied lawn constants (the turf on a cliff's
lip), the minimap, and **snow** -- a winter cover per habitat, deepest on the
mountains, laid over the winter tint as the season deepens.

Client only: no protocol change.

### 4. Flora

- **Trees**: density and species per biome. Species are builds the tree
  painter already has (upright, spreading) plus new ones it learns to grow:
  conifers for the mountains and the deep forest first. `tree_at` reads the biome's density, so a
  forest is a forest and a desert has a tree an acre. Trees are gathered, so
  this is world rule: protocol bump.
- **Flowers and tufts**: species and weights from the row; new flower sprites
  (heather, cactus flower, marsh marigold) as kit renders or pixel sheets.
- **Ground cover** where it isn't lawn: sand ripples and scrub in desert,
  scree and alpine grass on mountains, reeds at wet shores.

### 5. Fauna

npcdb `spawn_rules` gains `biomes` with weights; `fauna.rs` picks the creature
for a tile from the biome's weights instead of one list. Birds by biome
(gulls on rivers, hawks on mountains), slimes by ground. Server-ruled:
protocol bump.

### 6. Map, and the rest of the landscape

- The minimap paints each biome its own ramp from biomedb, so a range and a
  desert show from the air.
- `landformdb`: river spacing and width, massif scale and rise, as data, with
  the offset searches kept as ignored tests.
- Cliff faces baked per facing, so an east wall is lit as one.
- Desert ground (`docs/grounddb/desert.mdx`) finally laid, now the lawn can be
  sand.

## Order and releases

Phases 1 and 3 go first: they change nothing the server rules on, and they are
the biggest visible step (a forest that is darker and denser, a mountain that is
grey-green and scrubby). Phase 2 is the first world rule change; 4 and 5 ride
on it and can share its protocol bump if they land before the release. Every
world-rule phase is measured as the river cache was: the cold ground round the
spawn and the server suite, before and after, so the next CI boot does not
fail on load.

## Open questions

None open: the lawn turns with the seasons, and snow follows as a winter
cover.
