# kit

rareicon's building kit. Every wall, roof, stair, fire and stall is modelled in
Blender on the game's own grid and camera, at the sizes in
`rareicon_world::sizing`, rendered a piece a cell, pixelled to one palette and
packed into the one atlas the game draws every structure from
(`apps/rareicon/game/assets/kit/kit.png` + `kit.kit`, read by
`scenery/built.rs`).

```sh
moon run kit:check      # every module byte-compiled, both scripts parsed (no Blender; CI)
moon run kit:test       # the rows read as the kit reads them (no Blender; CI)
moon run kit:render     # every piece into out/pieces          (Blender)
moon run kit:pack       # out/kit.png, kit.kit, error.json, contact.png
moon run kit:verify     # sizes, atlas size, plans raised, clearances (Blender)
moon run kit:install    # into the game's assets/kit (after a passing verify)
moon run kit:rocks-pack # every boulder grown in Blender, into the game's src/iso
moon run kit:face-pack  # a cliff's face modelled in Blender, into src/iso/rock_face.png
moon run kit:bed-pack   # a river's bed modelled in Blender, into src/world/river_bed.png
```

Blender 5 must be on `PATH`, or named by `$BLENDER`. Everything else is either
Blender's bundled Python or a `uv run --script` with its dependencies inline.
`kit:verify` runs `check.py`. It is not called `check` because the CI plan runs
every task of that name, and this one needs Blender and Pillow.

CI runs `kit:check` and `kit:test` only. Nothing is rendered there: the pieces
need Blender, which CI does not have.

## Layout

| path | what |
|---|---|
| `render.py` | The Blender entry: `--mode pieces`, `buildings --plans <dir>`, or `city --plans <dir> --site site.json [--open-front]`. |
| `pack.py` | k-means palette (48 colours by default), hard alpha, crop, shelf-pack at 2048 wide; refuses an atlas over 4096 a side. |
| `check.py` | The kit against `sizing.rs`; every `docs/mapdb` layout through the plan rules and raised whole and cut away; stand-ins and controls. `--plans <dir>` adds plan json. |
| `kit/sizing.py` | `sizing.rs` and `height.rs` read and evaluated, so nothing here holds a copy of a size. |
| `kit/grid.py`, `kit/scene.py` | The grid, camera, sun and the render calls. |
| `kit/materials.py`, `kit/geom.py` | Every material, and the shapes pieces are made of. |
| `kit/pieces/` | The pieces by family: `tower`, `house`, `village`, `city`, and `rotation` (what backs onto a wall, backed onto each of the others). |
| `kit/rules.py`, `kit/rows.py` | `house.rs`'s plan rules, and plans read out of `docs/mapdb`. |
| `kit/building.py`, `kit/town.py` | A plan raised into placements, with its stand-ins; a whole settlement. |
| `kit/px.py` | Renders through the atlas's palette, and the contact sheet. |
| `kit/rocks.py`, `pack_rocks.py` | Boulders grown from a seed -- noise, Voronoi creases, broken along planes -- rendered grey and packed as five tones and a line, painted in a region's rock by the game (`iso/rocks.png` + `rocks.json`). |
| `kit/face.py`, `pack_face.py` | A cliff's face: earth, clods and stones grown by `rocks.py` set into it, in three tileable layers (topsoil, buried, courses), rendered lit, by kind and by depth, and packed as kind, tone and height (`iso/rock_face.png`). |
| `kit/bed.py`, `pack_bed.py` | A river's bed from above: silt with gravel and worn pebbles in drifts and the odd cobble, tileable, rendered lit and by kind and packed as kind and tone (`world/river_bed.png`); the water paints it. |

A new piece is a function returning its parts about its origin (a tile piece
about its tile's middle, an edge piece about its edge's middle, a point piece
about its grid point), added to its family's dict, and to its `_FLAT` list if
the game lays it flat.

## Output

The renders, the atlas and the logs go to `tools/kit/out`, which is gitignored.
Four commands write into the game instead, and each takes its destination as an
argument or a variable:

| command | writes | to name another place |
|---|---|---|
| `install.sh` | `apps/rareicon/game/assets/kit/kit.png`, `kit.kit` | `KIT_INSTALL_DIR=<dir>` |
| `pack_rocks.py` | `apps/rareicon/game/src/iso/rocks.png`, `rocks.json` | `--out <dir>` |
| `pack_face.py` | `apps/rareicon/game/src/iso/rock_face.png` | `--out <file>` |
| `pack_bed.py` | `apps/rareicon/game/src/world/river_bed.png` | `--out <file>` |

None of them creates the game's tree: `install.sh` makes only the `kit` folder
inside an `assets` that exists, and the packers need their folder to exist. The
game has not been moved into this repository, so until it has the defaults stop
with an error; name a place that exists.

`kit/sizing.py` reads `crates/rareicon_world/src/{sizing,height}.rs`, and
`kit/rows.py` and `kit/pieces/bridge.py` read `docs/mapdb` (`rows.py` also
`docs/itemdb`), all from the repository root.

## Textures

Five diffuse maps from [Poly Haven](https://polyhaven.com), at 1k. Every Poly
Haven asset is [CC0 1.0](https://polyhaven.com/license), public domain with no
attribution required; they are credited here all the same. Each file is the
unmodified `Textures/jpg/1k/<id>/<id>_diff_1k.jpg` download, identical byte for
byte to the file Poly Haven publishes under that name.

| file | texture | author | licence | source | used for |
|---|---|---|---|---|---|
| `rock_wall_16_diff_1k.jpg` | Rock Wall 16 | Amal Kumar | CC0 1.0 | <https://polyhaven.com/a/rock_wall_16> | stone, cobbles, setts |
| `oak_wood_planks_diff_1k.jpg` | Oak Wood Planks | Dimitrios Savva | CC0 1.0 | <https://polyhaven.com/a/oak_wood_planks> | timber, boards |
| `clay_roof_tiles_diff_1k.jpg` | Clay Roof Tiles | Amal Kumar | CC0 1.0 | <https://polyhaven.com/a/clay_roof_tiles> | clay roofs |
| `roof_slates_02_diff_1k.jpg` | Roof Slates 02 | Rob Tuytel | CC0 1.0 | <https://polyhaven.com/a/roof_slates_02> | slate roofs, spires |
| `white_stucco_02_diff_1k.jpg` | White Stucco 02 | Dimitrios Savva | CC0 1.0 | <https://polyhaven.com/a/white_stucco_02> | plaster, thatch |
