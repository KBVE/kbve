# Operations of Zeta

A town of zombies, seen from above and aslant, and the bots that help you live
in it. Godot 4.8 draws it; `crates/simgrid` runs it.

| Part | Holds |
| --- | --- |
| `town/` | The layout: one street, ten houses, and stair links. Server and client share it |
| `figure/` | The people: painted pieces, and the skeleton that turns them |
| `server/` | The horde, noise, companion bots, and duels with wild ones |
| `bridge/` | `TownLink`, the wire and the player's prediction, `TownMap` and `Figures` |
| `game/` | The Godot project |

The isometric landscape follows `town/`'s shared tiles and walls. `game/town.gd`
instances the ground and opens houses near the player; `game/ground.gdshader`
draws grass, road markings, paving, floorboards and roof slate without art files.
House windows are fixtures on the walls that hide when a house opens. The
trees grow from `town/`'s shared tree tiles, so their trunks block movement
and sight for the server as well as the player. Their crowns fade near the
player to keep the action visible, and trees in front of an open room hide. No RareIcon assets are used.

The blue house north of the street has an upper floor and a basement. Walk onto
the brown stair treads to climb or the grey treads to descend. Step off a stair
and back on it to return. The server tracks the floor, and the client uses that
floor for walls, other players, combat reach, and which part of the house opens.

## Running it

Once per clone, write the path of Godot 4.8 to `godot/.path` (see
[godot/](../../godot/README.md)). Then, each in a terminal of its own:

```bash
moon run opsz:server                     # the town, on 127.0.0.1:7985
moon run opsz:play                       # a player
moon run opsz:play -- --name=bea         # and another
moon run opsz:editor                     # the Godot editor
```

The title screen loads the game scene while you choose a name and either play
solo or join a server. Solo play saves a character under Godot's `user://`
directory using the operator name. It restores position, health, inventory,
and companion roster, as well as the world seed. Saves are written periodically
and when leaving the game. Server play stores the same character state by
operator name through `embeddb` in a SQLite-format file, then restores it after
the server restarts.

WASD moves and Shift runs. Space or a click strikes a zombie, E or a click
challenges a wild bot, the wheel or a trackpad zooms, and B changes between a woman and a man.

```bash
moon run opsz:test opsz:lint opsz:format
moon run opsz:smoke                      # both clients, a duel and the horde, no window
```

`moon run opsz:play -- --alone` needs no server: the town runs inside the game, for
one player. `server/src/solo.rs` has it, and the browser build always plays so.

`OPSZ_ADDR`, `OPSZ_SEED` and `OPSZ_ZOMBIES` set the server up. The server stores
characters and its world seed in `opsz.sqlite3` in its working directory. Set
`OPSZ_DB_PATH` to place the SQLite file on durable storage. The first start
records `OPSZ_SEED`; later starts reuse it, and an explicit conflicting seed
stops the server. Online characters save every minute, on disconnect, and when
the server receives Ctrl+C or SIGTERM. It lets anyone on the same machine in by
name, so it refuses an address others can reach unless `SUPABASE_JWT_SECRET` is
set. The client cannot sign in yet.

## In a browser

```bash
moon run opsz:web                        # game/export/web, to zip for itch.io
```

To release it, `moon run version-sync:sync -- bump opsz <version>` in a pull request.
That raises the version on the project page, `docs/project/opsz.mdx`, and in
`version.toml`. Once it is on `main`, `.github/workflows/opsz-itch.yml` builds the
game and ships it to kbve.itch.io/opsz. It can be started by hand there too.

It needs `nightly-2026-12-24` with `rust-src` and `wasm32-unknown-emscripten`,
Emscripten 6.0.12 on `PATH`, and Godot 4.8's `web_dlink` export templates. The page
has to send the headers for SharedArrayBuffer, which is a setting on itch.io.

The game it ships has the real `pieces.bin` and `gaits.bin`, so it stops if either is
still an LFS pointer. `OPSZ_STAND_INS=1` builds with the stand-in figures instead, as
a pull request does; only `main` ships.

## Rules

- A rule or a number goes into `server/`, never into GDScript.
- Zombies go for who they see, and else for what they hear: running, blows, and
  each turn of a duel, which is the loudest. Walls hide you, but noise goes
  through them.
- The town does not wait for a duel. Walking off or dying ends it, and a turn
  not taken in ten seconds is taken for you.

## People

Everyone is a paper puppet: painted pieces, one to a bone, which a skeleton turns.
The skeleton decides where every joint is, and the art what there is between them.

- **One skeleton.** Its bones are Manny's, and a piece is drawn out from the joint
  it starts at to the one it ends at. So whatever else is put on those bones, be it
  gear or a skeleton under the skin, lines up. `Build::fit` has what is special to a
  body, such as narrower shoulders, and changes the bones and not the pieces.
  Joints of the same name are not in the same place in every library, so the bake
  scripts put them where Manny has them.
  A face has its eyes, nose, mouth and chin where the skull has them: see `head.rs`.

- **A skeleton** is the same bones with nothing on them. `skeleton.rs` hangs a small
  model of each bone on its joint and draws it point by point, nearest first, so
  nothing in it can be in the wrong order. Its colours are the `Bone` part of each
  scheme. It goes and cuts as the player does, and one in five of the horde is one.
  `bake/skeleton.py` makes `skeleton.bin` from ChuckRPG's, with its hands closed:
  `git lfs pull -I 'apps/chuckrpg/game/public/models/*.glb' -X ''`, and then
  `blender -b --factory-startup -P skeleton.py -- <folder of the GLB> ../src/skeleton.bin`.
  It is CreativeMachine's, under CC BY 4.0, so the credit in `game/CREDITS.txt` and
  in the help panel has to stay for as long as it is used.

- **The goal** is the art put together as painted. `moon run opsz:goal -- <file> 2`
  draws it beside how people stand in the game. Sizes across a piece and
  its colours have to match; lengths are the skeleton's. Look at it after any change here.
- `bake/pieces.py` takes the pieces out of the eightfold atlas. Their boxes and
  joints are in `draw.rs`, in the atlas's own pixels. New gear is a new box.
- The atlas is its artist's, so `pieces.bin` is in the private LFS store and not
  in this repository. With access: `git lfs pull -I 'apps/opsz/**' -X ''`.
  Without it, and in CI, `body.rs` paints a head, plain clothes and a blade by
  rule, and everything else is the same.
- `body.rs` also paints what is under the clothes. `Wear` says what is on, piece
  by piece: `moon run opsz:wardrobe -- <file> 2` shows it. New gear is one more
  piece over the same joints, and moves and casts a shadow with no more work.
- `Build` is the shape of a body. A man has the same face and legs, and differs
  in his hair, chest and arms. Others do not see which one you chose yet.
- The art has eleven flat colours, so a teammate or a zombie is a row of other
  ones in `looks.rs`, and no new art.
- Everything is drawn in pixels as large as the finest of the artist's. `main.gd`
  has Godot draw the world in them and enlarge it by a whole number, which is what
  zooming changes, and the camera and figures keep to their grid.
- A foot stays where it is put until the body is too far from it, and then steps.
  `Actor::tread` says where.
- `light.rs` lights the jacket and arms from the sun of the ground shadows: a side
  turned from it is dark, the body shades an arm behind it, and an arm shades the
  jacket as it goes over. The art has one arm dark, which would change arms as she turns.
- A hand that holds something is a fist, drawn by rule around the handle (`Fist`), and
  not the open hand of the art. The blade is carried across the palm, 30 to 60 degrees
  from the forearm.
- Where something stands before the player, `hidden.gdshader` shows their outline over it,
  from the same picture. Of others there is none.
- There are three views, front, side and back, turned over for the other way.
  The jacket and arms have the view the ribs face, and the hips their own.
  Where the sword arm goes beyond its clip, `Actor::follow` bends the back with it.
- `bake/clips.py` takes the motion out of Quaternius's Universal Animation
  Libraries (CC0). The 21 bones have the names and parents of Unreal's Manny, so
  other clips made for those names can be baked too.
- `bake/gaits.py` takes a walk, two runs and a sprint out of Epic's Game Animation
  Sample, whose speeds are about those people go at here. It is licensed from
  Fab, so `gaits.bin` is in the private LFS store as the art is. Without it, and
  in CI, people go along by Quaternius's clips, sped up.
- Each person is drawn afresh as they move, into a layer of one texture. So they
  turn smoothly, and `actor.rs` can blend a walk into a run or a blow.
- A head goes first and the body after it. It is not a piece of the art but a rule,
  in `head.rs`: for each point, what is seen there of a ball with a face and hair
  on it. So it turns without a seam, blinks, looks about, and its hair swings.
  `moon run opsz:head -- <file> 6` draws it close by, with the art's own first.
- A cut and the one back from it are Quaternius's `Sword_Light_A` and `B`, from
  the same library ChuckRPG's blows are. `actor.rs` says when in the clip the
  blade is drawn back and through (`CUTS`), and tips the cut over to show best
  from the camera and come down the picture. Once it is through, hand and blade
  go on by their own weight to a guard, and a blow that follows is the one back.
  They lower it if none does. Another cut is another line in `bake/clips.py`.
  `moon run opsz:cut -- <file> 2` draws it moment by moment.
- Zombies run when they come for someone, and claw or bite. Whoever is struck
  flinches as the clip for that side does, on top of whatever they are doing.
- What a body does of itself is springs in `actor.rs`, and not clips: its knees
  give as it stops, a blow rocks it the way it goes, and a blade is held
  steady as it runs. `moon run opsz:flow -- <file> 2` draws each, moment by moment.
- `figure/src/looks/sweep.rs` poses everyone in every clip, and in swings, runs and
  turns, from sixteen sides, and fails when a part is painted over one that is nearer
  the camera, comes loose, or flickers. For all it finds, and where:
  `cargo test -p opsz-figure sweep -- --nocapture`. A new clip, cut or piece of gear
  is to be in it.
- When a pose looks wrong, see whether the bones or the paint are at fault:
  `moon run opsz:angles -- <file> 6.6` draws both, from sixteen sides, at that speed.
  A third number, a side from 0 to 15, draws a cut and the one back from there.
- A blow is for whoever is at the blade when it gets there, and not when it began:
  `Actor::lands` says when that is, and `crowd.gd` then asks the server. That
  goes by how far apart the two are, with no wall between, and allows a little
  more for the delay. What the horde does is settled at once, and shown as it lands.
- A shadow is the same picture again, along the light of `main.tscn`'s Sun.
  `shadow.gdshader` looks up what is seen at each pixel and whether the picture is
  between that and the light, so it goes up walls and over curbs. It leaves people
  out. `figure.gd` has the light's direction, and `opsz:smoke` checks it.

`moon run opsz:strip -- <folder> 2` draws film strips of everyone on the move.

## Not there yet

- Loot, hunger, injuries, building, and doors that shut.
- Duels between players; experience, evolution and a choice of active bot.
  `simgrid` has the parts, and `apps/arpg/server` shows their use.
- The server does not limit how often a player strikes; the client does.
- Pictures for the bots, sound, and a desktop export.

## Next

Each of these stands alone. Say on a draft pull request which one you take.

1. **Pieces laid by the shader.** `looks::arrange` gives where each piece goes,
   and `Cell::lay` paints them on the CPU. Hand the shader that list and the
   pieces as a texture instead, so that more people, and patterns or wear on
   cloth, cost no more art. `Cell::lay` stays, as what the tests compare with.
2. **Gear and body in the game.** `Wear` is only in `figure/`, and B changes your
   `Build` for you alone. The server has to hold what each player has on and is,
   and send it, and `Figures` has to take it.
3. **Bots and houses in the people's style.** They are plain boxes: `crowd.gd`
   and `town.gd`.
4. **Shorter duels, and loot from them.** `server/src/duel.rs`.

The atlas is not for the public: no picture of it in an issue or a pull request.
`moon run opsz:wardrobe` in a clone without it draws one that can be shown.
