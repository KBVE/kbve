---
audited: 2026-11-26
status: partial
issues: [125]
---

# rareicon editor

Tracked in #125.

The museum's hall and focus panel, given tools that write the value on a
plinth back to where it lives: a `docs/*db` row. Agreed with the user
2026-11-12 as the museum plan's step 13. For
the user, in `--features dev` builds only; Steam and web keep the read-only
museum.

Paths below are under `apps/rareicon/game/src/` unless they start with
`crates/`, `docs/`, `schemas/` or `tools/`. Line numbers are at `b352ed77`.

## Rules

- **Rows are what is written.** The editor writes `docs/*db` mdx rows and
  nothing else. A value still in a Rust const is moved into a row first, as a
  step of its own, and only then gets a field in the editor
  (game-data-lives-in-mdx). The editor never writes Rust.
- **Never a generated file.** `kit/kit.kit`, the `.wings` packs, the carts'
  `palette.png`, `iso/rocks.json` and `items/icons.png` are build output of
  `tools/kit`, `dist/cart` and `tools/pack_icons.py`; the next build would undo
  an edit there. Their source is Blender and Python, which is out of scope.
- **One reader.** What a dev build shows after an edit is the row read by the
  same `kbve_registry::<table>::read` the generator runs. A second parser in
  the game would be a second answer to "what does this row say".
- **Real renderers still.** An edited exhibit is respawned by the wing's own
  spawn, as the museum's first rule asks; nothing previews in a viewer of its
  own.
- **Off the frame.** Re-reading a table and re-baking a repaint run on the
  tasker pool (`never-block-the-frame`); the swap lands when the work is done.
- **Compiled out.** Everything is `#[cfg(feature = "dev")]`. A later player
  override layer would reuse the field list and the draft (below) over a
  different store; it is not planned here.

## Where each value lives today

Four kinds of edit: **sheet** (which file, which atlas cell), **timing**
(frames, holds, play, facings), **placement** (anchor, card offset, shadow,
footprint), **tint** (layer recolours, seasons, dyes). "Row" means it is in an
mdx row and editable as soon as the editor is; "const" means it moves first.

| Wing | Sheet | Timing | Placement | Tint |
| --- | --- | --- | --- | --- |
| People | const: `memao::sheet_path` `actor/memao.rs:1252`, `LAYERS` :53, `Look` :1105 | const: `CLIPS` :542, `HOLD` :1944, `hold_for` :2459, `WATERING` :620 | const: `GROUND_ROW` :1954, `FEET` :1958, `POOL_FITS` :1971, anchor in `refit` :2190 | const: `SKINS` :774, `GOBLIN_SKINS` :815, `HAIRS` :849, `IRISES` :902, `CLOTHS` :944 |
| Attire | const: `SHIRTS` `actor/attire.rs:280`, `JACKETS` :365, `RACKS` :470 | memao's clips | memao's `LAYERS` | const: `LEATHERS` :72, `GARMENTS` :95, `FORGED` :115, `METALS` :137, `WOODS` :156 |
| Beasts | row: `docs/npcdb/<slug>.mdx` `sprites.N.{folder,file,columns,rows}`, `clips.N.{file,row,column}`, `facings.N.{row,file}`; const: bird `DEAD_ROW` `actor/fauna/bird.rs:77`, worm `COPIES` `worm.rs:70` | row: `clips.N.{frames,hold_secs,play,lands}`, `facings.N.{mirror,aim_*}`; const: worm `IDLE_FROM` `worm.rs:68`, dragon puff `dragon.rs:69-98` | row: `ground_row`, `origin_*`, `clips.N.{ground_row,foot_column}`; const: shadows `slime.rs:177-189`, `bird.rs:212-245`, `turtle.rs:48`, `dragon.rs:60`; girth `crates/rareicon_world/src/fauna.rs:244`, `:753`, `TURTLE_HALF` `turtle.rs:45`, `WORM_HALF` `worm.rs:113` | const: `graded` and `KINSHIP` `actor/fauna/mod.rs:24-55`, per kind `slime.rs:100`, `turtle.rs:230`, `dragon.rs:56` |
| Minions | golem, risen: row `docs/npcdb/minion.mdx` `sprites.0/1`; Agis: const `Act::file` `actor/summoning.rs:90` | golem, risen: row; Agis: const `Act::frames` :98, `AFTER_HOLD` :144 (agis.mdx only mirrored by test :1054) | row `ground_row`; const `MINION_GROUND` `actor/minion.rs:535`, `LOOM` `summoning.rs:147`, `RIDES` :154 | const: `STONE` `minion.rs:108`, `swatch` :152, `SKIN` :1754 |
| Spells | const: `bolt.rs:32-51`, `shard.rs:21-33`, `frost.rs:12-15`, `blessing.rs:15-27`, `ailment.rs:19-31`, `dozing.rs:21-60`, `scenery/portal.rs:25-31` | const, same lines; the bolt's forming hold is spelldb `cast_time_ms` (`museum/wing/spells.rs:134`) | const: `BOLT_SCALE`, `IN_HAND` `bolt.rs:71-75`, `CHEST` `shard.rs`, `OVER_HEAD`, portal `GROUND` `portal.rs:62-67` | const: `AIM_INK` `bolt.rs:460`, `HALLOWED` `blessing.rs:41`, `VENOMOUS` `ailment.rs:85`; blood `actor/blood.rs:521` |
| Goods | row: `docs/itemdb` `img`, packed offline into `items/icons.png` by `tools/pack_icons.py` (`ui/icons.rs:64`) | none | `ITEM_ICON` `ui/icons.rs:15` | none |
| Grove | drawn by code (`scenery/tree.rs`, `leaf.rs`): no sheet | const: year curve `scenery/canopy.rs:141-182`, wind `:139` | const: `GROUND` `tree.rs:28`, shadow `tree.rs:311-318` | const: `SUMMER`/`AUTUMN` `scenery/leaf.rs:15-37`, copied in `canopy.wesl` and pinned by `canopy.rs:1172`; bark `tree.rs:225-242` |
| Flora | drawn by code: `FLOWERS` `scenery/flora.rs:116`, stones `stone.rs` | const: `WIND` `flora.rs:709` | const: `FOOT` `flora.rs:32`, shadow `:716-735`, stone shadow `stone.rs:64-68` | const: `FLOWERS` colours (keyed by mapdb `node`), stone ramp `stone.rs:44-47`, ore `LOOKS` `:111-118` |
| Builds | row: `docs/mapdb` `building_layout` names kit pieces (`crates/kbve-registry/src/mapdb.rs:397`); generated: `kit/kit.kit` | const: `FLAG_SWING*` `scenery/built.rs:2643-2653`, `SWINGS_FOR` :3173, flag `RATE` `scenery/flag.rs:50` | generated: kit `foot`; const: `flag.rs:29-47` | row: `docs/mapdb/factions/*.mdx` `banner.{primary,secondary,tertiary}` (`flag.rs:307-317`) |
| Carts | generated `.wings` and `.idx` (`iso/packed.rs:110`), paths `scenery/cart.rs:73`, `transport/boat.rs:30-34` | const: `POSES_A_TILE` `cart.rs:35-39`, boat `HOLD` `boat.rs:53`, airship `FLAP`/`BEAT` `transport/airship.rs:123` | const: `DENSITY` `cart.rs:32`, hubs :51-63, boat `HALF_LONG` `boat.rs:45` | row: the sail dye is the faction's `banner.primary` (`sailcloth_of` `boat.rs:158`); generated: cart `palette.png`, `boat/sails.png` |
| Ground | drawn by code (`world/tileset.rs`); generated rocks | shader (`water.wesl`) | generated `rocks.json` | row: `docs/habitatdb` `grass`, `dry`, `spring/autumn/winter` (`iso/ground.rs:80-125`), `docs/grounddb` `rock`, `earth`, `moss`, `face` (`iso/ground.rs:186-235`); const: `world/terrain.rs` `PALETTE` :11, `DIRT_*` :41-89, `CLIFF_*` :136 |

What is editable on day one is therefore: every npcdb sprite field (Beasts,
golem, risen); the item `img`; habitat and ground colours; faction banners,
and through them flags and sails. Everything else is a move.

## Where the moved values go

- **The owning row, when there is one.** A creature's shadow, card offset and
  footprint go on its npcdb `sprites.N` block, beside `ground_row`. A flower's
  colours go on the mapdb `node` row `FLOWERS` already keys by. Agis's sheets
  go on `docs/npcdb/agis.mdx`, which already carries the ritual's frame counts
  as a mirror.
- **A new `docs/artdb`, when there is none.** The memao rig, the colour ramps
  and the effect films belong to no creature, item or spell: one rig dresses
  players and villagers alike, one bolt film is drawn for several spells.
  `docs/artdb/rigs/memao.mdx`, `palettes/<name>.mdx`, `effects/<name>.mdx`,
  `attire.mdx`. A new proto in `schemas/proto/kbve/art/v1`, a reader module
  and an `ARTDB` const, the way `crates/kbve-registry/src/lib.rs` says a table
  is added.
- Proto changes are additive, and each regenerates kbve-proto (buf) and
  `packages/proto-zod` together (proto-change-regenerate-both). A new row
  field is also one the site's content schema must accept, since
  `kbve-registry:check` depends on `kbve-web:sync`.
- A move transcribes the const exactly and proves it with a test that the row
  reads to the old value. That test is deleted in the step after, because
  from then on the row is the truth and a pin on its value would only fail
  every edit.

## Reaching a running build

`kbve-registry` is not built at compile time from the rows. `registry-gen`
(`crates/kbve-registry/src/main.rs`, `moon run kbve-registry:generate`) writes
`data/*.binpb`, which is committed and pulled in with `include_bytes!`
(`crates/kbve-registry/src/lib.rs:49-90`). The game decodes those bytes once
into statics: creature art in `ARTS` (`crates/rareicon_world/src/art.rs:482`),
items in `ROWS` (`crates/rareicon_world/src/items.rs:62`), and habitat, ground
and map the same way. So an edited row reaches a build only through a
regenerate and a rebuild, minutes even with `dynamic_linking`.

**Chosen: in a dev build, read the rows themselves at runtime and swap the
decoded table.**

- A `docs` asset source rooted at the workspace's `docs/` is registered in
  dev builds, as `pack.rs:72` registers the pack's. bevy's `file_watcher`,
  which `dev` already turns on (`Cargo.toml:254`), watches it. No new
  dependency, and the same `AssetEvent::Modified` path loose sheets take
  (`dev/reload.rs:45`).
- On a change, that table is read again with the generator's own
  `kbve_registry::<table>::read(dir)` on the tasker pool. A row the reader
  refuses keeps the last good table and puts the `Fault` in the panel.
- A dev-only seam in `rareicon_world` swaps it in: each static becomes a
  pointer the reload replaces with a freshly leaked table. Leaked, because
  `NpcId::art()` hands out `&'static Art` (`art.rs:464-473`) and every caller
  keeps that signature. A row is a few kilobytes and a session saves a few
  hundred times, so the leak never matters. Release builds keep the
  `LazyLock` over the baked bytes.
- `Rig`s cached in statics read the table once and would never see a swap.
  These are `GOLEM` and `RISEN` (`actor/minion.rs:36`, `:1750`), and the
  `ART`/`LAID`/`JAY` statics in `worm.rs:40`, `dragon.rs:34`, `bird.rs:38-40`
  and `turtle.rs:32`. They become lookups made where they are used. Atlases
  stitched from the art (`minion.rs:738`, worm `worm.rs:580`) are rebuilt
  through `dev::reload::remade` on a swap.
- After a swap, every exhibit whose slug the change touched is respawned in
  place by its wing, keeping its `Shown`, so the facing, clip and frame being
  looked at stay put.

Rejected:
- **Regenerate the binpb and reload it.** The bytes are compiled in, so this
  still needs a build, and `registry-gen` reads every table on every save.
- **A `notify` watcher of our own.** It watches what bevy already watches,
  with a second debounce to tune.
- **Overrides held only in memory.** An override that is not a row is the
  player layer, and that is not this plan.

Swapping the decoded table, rather than patching a running entity, also means
a hand edit to a row in any text editor shows on its plinth with the editor
closed. That is step 3, and it is useful before any tool exists.

## Writing back

`crates/kbve-registry/src/front.rs` reads a subset of YAML into flattened keys
(`sprites.0.clips.2.hold_secs`) and keeps no positions. The writer goes beside
it:

- `Front::spans` keeps, for each flattened key, the byte range of its value.
  `front::set(text, key, value)` replaces only those bytes. Indentation, quote
  style, key order, trailing `# comments`, comment lines and the prose below
  the fence are untouched.
- A key that is absent (an optional `offset_x` read as 0) is inserted after
  its last sibling at the siblings' indentation. A value inside a block scalar
  (`|`, `>`) or anywhere `set` cannot place is refused, never guessed.
- Numbers are written in the shortest form that reads back to the same value,
  so a hold nudged to 0.09 is written as `0.09`. Colours are written as
  `'#rrggbb'`, as the rows have them.
- **Round-trip tests, over every row of every table:** `set(text, k, get(k))`
  is byte-identical for every key; setting a new value parses back to it,
  with every other key unchanged; and the edited row still passes its table's
  `read_row`.

A save:

1. Reads the file into memory. It never opens a file for writing before
   reading it (never-open-write-before-read).
2. Checks the text is still the one the draft was made on. If another session
   changed the row, the draft's edits are key-to-value, so they are applied
   again on the new text. If one of them lands on a key the other session
   changed, the save is refused and both values are shown.
3. Applies `set` for each pending edit and runs the table's reader on the
   result.
4. Writes a sibling temp file and renames it over the row, so a crash leaves
   either row whole.

**Save is explicit (Ctrl or Cmd+S), not every edit.** An offset is nudged a
pixel per keypress. Writing each nudge would make every press a watcher
event, a table re-read and a diff in a tree other sessions share, and a bad
intermediate value would land on disk. Until a save, edits live in a
**draft**: the disk text with the pending `set`s applied, read through the
same reader and swapped in the same way. So the plinth changes on the
keypress and the file changes on the save. The panel shows how many edits
are unsaved and in which files. Leaving the museum keeps the draft for the
rest of the process.

**Undo** is a stack of `(file, key, before, after)`. Ctrl or Cmd+Z and
Shift+Z walk it. Undo past a save is an edit like any other, written at the
next save.

**The bake.** A save changes rows, not `data/*.binpb`, so
`the_baked_*_are_what_the_tables_say_today` (`crates/kbve-registry/src/lib.rs:225`
and after) fails until the rows are regenerated. That is intended: it is the
check that a release does not ship rows its bytes do not say. Committing an
editor session is:

1. `moon run kbve-registry:generate`.
2. `cargo test -p kbve-registry -p rareicon-server`, and
   `-p rareicon_world --features bevy`.
3. Update any test that pins a value the user changed on purpose (for
   example a mapdb lot count) in the same commit.

The game does not run the generator itself: the bake belongs to the commit,
not to the session.

## The panel

Edit mode lives in a new `museum/edit/`, added to `museum/panel.rs`'s board
when built with `dev`.

Keys the museum already takes:
- `museum/camera.rs:204-213` and `:282-289`: Tab, WASD and the arrows.
- The mouse and wheel.
- `museum/panel.rs:116-129`: Q E R Space `.` `[` `]` `-` `=` N J L, with
  Shift spreading a key to the whole wing.
- `museum/report.rs:215`: F.

Free: F2, Z, X, O, Enter, and Ctrl or Cmd chords.

- **F2** enters and leaves edit mode. While it is on, the camera's keyboard
  stepping and panning stand down, by a run condition on `step` and the free
  pan. The arrows and WASD are the editor's then. Tab, the mouse and the
  wheel still move the camera. Q/E, `[` `]`, Space and `.` keep working, so
  the facing, clip and frame being edited can be chosen while editing.
- **Fields.** The wing that drew the exhibit lists its editable fields:
  label, file, key, and kind (whole, real, pixel pair, path, cell, colour,
  choice). Fields under a clip or a facing follow `Shown.clip` and
  `Shown.facing`, so pressing `]` moves the editing to the next clip's
  `hold_secs`.
- **Z / X** pick the previous or next field. Each field shows as
  `key = value (saved value)`, with its file.
- **Arrows nudge.** Left/Right step a scalar: one frame, 0.01 s of hold, one
  pixel. A pixel pair takes all four arrows. Shift makes a step 8 pixels or
  ten times. For a colour, Left/Right turn its hue and Up/Down its lightness.
- **Enter** types a value (a number, `#rrggbb`, a path). While typing, every
  museum key goes to the text line.
- **O** opens the sheet picker on a path field. It lists the files under
  `assets/` in the row's `folder` (for Goods, `apps/kbve/web/public/assets/items`),
  narrowed as you type. Up/Down move, and the highlighted sheet is already
  drawn on the plinth as a draft. Enter keeps it; O or F2 puts it back.
  Licensed sheets are gitignored, so the list is what is on this disk.
- **Overlays.** In edit mode the focused exhibit shows its anchor, card
  rectangle, footprint and shadow extent, as `Hall` sprites, so a pixel nudge
  is seen against the thing it moves.
- **Ctrl or Cmd+S** saves. **Ctrl or Cmd+Z** undoes and **+Shift** redoes. A
  refused row shows its `Fault` in the panel in red.

## Tint and palette

How a repaint works today:
- **Memao and attire: a CPU grey-ramp repaint.** A grey pixel is sorted by
  value into outline/shade/mid/light at `OUTLINE` and `SHADE_UNTIL`/`MID_UNTIL`
  (`actor/memao.rs:764-769`). Each step is replaced outright by a `Tone`
  (`:667`), via `Paint` (`:698`) and `Paint::repaint` (`:729`). `refit`
  (`:2105`) picks each layer's `Paint` from `Look.tones` and the dyes; sheets
  are baked off-thread by `repaint_bytes` (`:1462`) and cached by
  `(path, Paint::key)` in `Painted` (`:1325`). A palette is one `Tone` row in
  the const tables above.
- **Boat sails: an indexed palette.** `boat/sails.png` is a strip: index 0
  clear, 1 ink, greys after. `dyed` (`transport/boat.rs:134`) scales the dye
  colour by each grey's lightness. The dye is the flying faction's
  `banner.primary` (`sailcloth_of` :158), and `IndexedMaterial` looks each
  pixel up in the dyed strip.

What an edited palette writes:
- **Memao and attire tones:** the stop's `'#rrggbb'` in
  `docs/artdb/palettes/<skins|hairs|irises|cloths|leathers|forged|metals|woods>.mdx`,
  a list of `{outline, shade, mid, light}`. The repaint code does not change.
  A new tone is a new `Paint::key`, so the cache bakes it beside the old one
  and nothing is invalidated by hand.
- **Sails and flags:** the faction row's `banner`. The grey strip is a
  generated asset and is not written.
- **Lawns, seasons, rock and earth:** the habitatdb or grounddb row, which
  `Lawns::baked` and `Grounds::baked` already turn into shader uniforms.
- **Leaves:** `docs/artdb/palettes/leaf.mdx`, once `canopy.wesl` takes the
  ramp as a uniform rather than a copy, which retires the match test at
  `canopy.rs:1172`.
- **Fauna grades and minion ramps:** the source ramps (`minion.rs:108`) and
  each kind's `kinship` go to rows. `graded` and `swatch` are rules and stay
  in code.

## Steps

1. **Writer.** `front::spans`, `front::set`, and the round-trip tests over
   every row in `docs/*db`. No game change.
2. **Live tables.** The dev-only swap seam in `rareicon_world` for creature
   art, items, habitat, ground and map; the static `Rig`s become lookups.
   Test: a swapped table changes `NpcId::art()`.
3. **Rows watched.** The `docs` asset source, the off-thread re-read, the swap
   and the respawn of touched plinths. A hand edit in a text editor shows on
   its plinth.
4. **Edit mode.** F2, the camera standing down, fields, Z/X, arrows, Enter,
   the draft, undo, save, and the overlays. Fields for every npcdb sprite
   field (Beasts, golem, risen).
5. **Sheet picker.** O, over `assets/`.
6. **Colours already in rows.** Habitat and ground colours (Ground), faction
   banners (Builds' flags, the boat's sails).
7. **Goods.** The `img` field. A row whose `img` is ahead of `icons.icons` is
   drawn from its loose image until `tools/pack_icons.py` is run again.
8. **Move: creature placement.** Shadow (`slime.rs:177-189`, `bird.rs:212-245`,
   `turtle.rs:48`, `dragon.rs:60`), card offset and footprint
   (`rareicon_world/src/fauna.rs:244`, `:753`, the `*_HALF` consts) onto
   `sprites.N`. The server collides by the footprint, so this one ships as a
   paired server and web cut.
9. **Move: Agis.** `summoning.rs:90-158` onto `docs/npcdb/agis.mdx`
   `sprites`; the mirror test at :1054 goes.
10. **New table: artdb**, with the memao rig: `CLIPS`, `HOLD`, `hold_for`'s
    multipliers, `GROUND_ROW`, `FEET`, `POOL_FITS`. People gets its timing and
    placement fields.
11. **Move: palettes.** The memao and attire tone tables into
    `artdb/palettes`, and the minion source ramps and fauna `kinship`. Colour
    fields for People, Attire, Beasts, Minions.
12. **Move: attire.** `SHIRTS`, `JACKETS`, `RACKS` into `artdb/attire.mdx`.
13. **Move: effects.** Every spell film (`Film`, `museum/wing/spells.rs:48`),
    with its scale, offsets and ink, into `artdb/effects`.
14. **Move: grove and flora colours.** Leaf and bark ramps to
    `artdb/palettes`, with `canopy.wesl` given a uniform. `FLOWERS` colours
    onto the mapdb node rows. The stone ramp and ore `LOOKS` onto grounddb.
15. **Move: terrain palettes.** `world/terrain.rs` `PALETTE`, `DIRT_*`,
    `CLIFF_*` into grounddb.

Steps 1 to 7 are the editor; 8 to 15 widen what it reaches, one wing at a
time, and can be taken in any order after 4. Each step lands and ships on
green.

## Left out

- **Painting pixels.** A sheet is picked, not drawn; drawing stays in the
  user's own tools, and hot reload already shows a saved sheet.
- **Blender and Python outputs.** Kit pieces and their feet, cart and boat
  packs, the cart palettes, the sail strip, the rocks. Their source is
  `tools/kit` and `dist/cart`.
- **Shapes drawn by code.** Tree, leaf, flower, stone and tileset drawing
  consts are how a thing is drawn, not data about one. Their colours move;
  their geometry does not.
- **Behaviour timings that are not art:** door swing, boat furl, airship
  beat, drawbridge, water and blood shaders, the dragon's glTF matcap. The
  dragon's frames times hold is already a row and is editable.
- **Special-case rows in fauna:** bird `DEAD_ROW`, worm `RIDGE` and
  `COPIES`, dragon fire. These are later moves.
- **The player override layer, and any editing in Steam or web builds.**
- **Running the generator from the game.**

## Risks

- **Another session edits the same row.** The base check on save re-applies
  or refuses; it never overwrites.
- **A static or cache holding art past a swap shows the old art in silence.**
  Step 2 lists every `Rig` static. A new one is caught by a test that swaps
  creature art and respawns each Beasts and Minions exhibit.
- **The in-process server reads the same swapped tables.** That is what keeps
  one rule (a windup is read from the art). Bodies already spawned keep what
  they were given until they respawn. The museum hosts no server, so this
  only shows in a dev play session.
- **The site's content schema refuses a new field.** Each move adds it there
  in the same step; `kbve-registry:check` would catch it.
- **The YAML subset.** `set` refuses what it cannot place. A row the editor
  cannot write is edited by hand, and the watcher still shows the result.
- **Licensed sheets are gitignored.** A picked sheet missing on another
  checkout leaves that plinth empty there, as the world would. A pack carrying
  it needs the user to publish (asset-pack-publish-needs-user).
