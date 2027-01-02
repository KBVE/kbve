# ChuckRPG

A first-person RPG drawn as a PlayStation would, meant to run as a Discord
Activity: WebGL2, no `SharedArrayBuffer`, no compute. It is served at chuckrpg.com/play.
A valley with its village, farms and barrows, endless dungeons under it, and the valley shared online.

```bash
./kbve.sh -lfs chuckrpg pull                   # models from git.kbve.com
moon run chuckrpg-game:dev                      # http://127.0.0.1:5230
moon run chuckrpg-game:test
moon run chuckrpg-game:test-models               # full asset checks after LFS pull
```

WASD walks, space jumps, click swings, right-click blocks, holding Q draws blood to the
hand and letting go throws it, E opens and shuts doors and takes what is looked at, F kicks, Z rolls, M opens the map, B the spells
and K the professions; 1 to 9 and the wheel choose a spell.

The page takes one flag, `?boss`. In dev, `psx` in the console holds the game's parts: stop it with
`psx.renderer.setAnimationLoop(null)`, move things, and draw one moment with `psx.frame(0, 1)`.
`/dungeon.html?seed=7` walks a chosen one with a map beside it, also in dev only.

## Online

Whoever is signed in plays online, always: that is where their character is. A guest does where the zone takes them, unless `Play online` is
off in the settings (`?online` in dev goes before that). An account's character is not played without the zone: while the line is gone all
stands still (`kept.parts`, by `src/online/parted.ts`), after 1 s with a screen that says so and leads to the title, after 30 s with one that says
the server cannot be reached. The page tries again within 3 s each time, and at once when it is looked at or the browser is online again. A guest plays on. Both only in a build that was told of a zone
(`VITE_PSX_ZONE`, a `wss://` address, with `chuckrpg-game:wasm` run first; in dev it is `ws://127.0.0.1:7211/ws`). What the zone has is in `docs/plans/psx-online`, the one cage of the lift, and which veins of ore are worked out.

```bash
moon run chuckrpg-game:wasm          # sim/ and client/ into src/online/wasm
moon run chuckrpg-game:zone-dev      # the zone; without SUPABASE_URL it takes anyone
moon run chuckrpg-game:bake-valley   # after any change to the valley's ground, houses, trees or walls
```

`sim/` walks on `sim/src/valley.bin`, baked from `src/valley.ts`, natively in `zone/` and as wasm in the page. Page and zone tell each other its
hash, and a page with another valley is told to load again: a changed valley is a release of both. More in
[docs/plans/psx-online](../../../docs/plans/psx-online/README.md).

## How it is put together

- **One character file, one skeleton.** `bake/character.mjs` cuts the MetaHuman
  to 67 bones, one 1024x512 page and three meshes on the same rig: `arms` and
  `legs` for the player's own view, `body` for everyone else. Bone names and rest are the
  source's, so its clips play on all. Hair is the fullest
  third of the source's cards and those along the hairline, cut out rather than blended, over a closed
  underside; brows, lashes and the hairline are drawn onto the skin.
- **A kind of enemy is a body on that skeleton.** `Shape` in `src/figures.ts` is its mesh, its shadow's and its skin, and
  `game.kinds` has them cut up, with what a cut shows of the inside; `who.kind` is its row in npcdb. All else, clips, limbs, falling
  and fighting, is shared. `bake/skeleton.mjs` refits CreativeMachine's
  [Skeleton Rig](https://sketchfab.com/3d-models/skeleton-rig-ee87f94159cf4767b1977659db3fb7aa) (CC BY 4.0): each bone is laid
  from joint to joint of ours and goes with one of them, whole. Skeletons do not bleed (`foe.bleeds`): they chip, and give the
  Blood Spike nothing to draw on. They keep some blocks of the dungeon, and bandits the others (`keeps()` in `src/haunts.ts`).
- **The dead can be woken.** A portrait is taken off a wall with E (`src/systems/portraits.ts`); a heap of bones or a fallen skeleton
  drinks Blood Spikes that come down on it, and handed the portrait it gets up as the player's thrall (`src/systems/necromancy.ts`).
  There is one at a time. It has the portrait on its back, goes ahead and opens doors: `Ways.ahead()` says where to, `Fray.scout()` walks it.
- **An altar opens a way to the soul realm.** `src/systems/afterlife.ts` swaps
  the scene that `Stage` draws for `src/realm.ts`, and `main.ts` runs only a few
  systems meanwhile, so the dungeon stands still. The keeper there brings dead
  allies back for coins (`src/keeper.ts`). `bake/keeper.mjs` cuts him from
  rentearth's technician in his soldier's gear; his bones are longer than the
  others', so he keeps his own rig. The sky is one function in `src/heavens.ts`.
  A portal shows the place it leads to as it is: `Stage.peer()` draws that first, from where the player's eye would be
  there (`Portal.look()`), and either side looks out of the front of the other. Each `Place` (`src/place.ts`) has its own
  fog, lamps and shadows. `pass()` takes the player through just before the picture would be cut open, so no frame jumps.
  Those who were paid for wait beyond the way back.
- **Bees fly about the valley by day.** `bake/bee.mjs` cuts sikoro's bee (CC BY 4.0) to a fiftieth of its triangles,
  one 64-pixel picture and fewer keys, and keeps its rig. `src/insect.ts` steers it, rolling into turns and tipping with
  its speed, and lands it, sits it and gets it up; the clips only beat its wings and move its legs. `src/systems/insects.ts`
  keeps a few about the player as `Insect` entities, loads the model the first time the player is outside, turns a bee's head
  to whoever is near, and sends it off from anyone who comes at it. `src/bee.ts` lags its tail and feelers, beats its wings as
  hard as it flies and sets its feet with a small CCD (`reach`). Bees land on the flowers the grass draws (`src/flowers.ts`
  works out the brush shader's pick on the CPU from one read-back of its ground), stay out of houses, walls and trees, come
  to look the player in the face now and then, sit on the sword's crossguard when the player stands idle, and can be swatted.
- **Robins hop along the road by day.** `bake/robin.mjs` cuts Nestaeric's robin (CC BY 4.0) from 33,000 triangles to 1,900:
  its coat of small feathers is left off, as the body under it is painted whole, and the body filled out to where the coat
  lay. Of its 609 bones the 64 are kept that move the skin nearest to how all of them did, found by trying each on every
  clip, and the clips are written again for those. `src/bird.ts` stands it, hops it and flies it; `src/systems/birds.ts`
  keeps five about the player, on the road where no grass hides them, and off they go from whoever comes too near.
- **Birds have their own places.** `bake/critters.mjs` cuts 3DRT's animals out of their one long track each. `src/fowl.ts` has sparrows hop by the houses and
  ducks, seagulls and storks swim, wade and feed on the tarn, all off when someone comes near, and the swallows and the eagle go round over the roofs and the land;
  `src/systems/fowls.ts` puts them there, and `src/systems/butterflies.ts` butterflies on the flowers, by the bees' own flight (`src/insect.ts`).
- **Dusk bats show the way down.** `src/onward.ts` finds the way to the nearest stairs down through blocks that are laid out; `src/bat.ts` has the bats fly on
  along it from whoever comes near and hang until they are followed, and before a shut door until it is open (`src/systems/bats.ts`). They are each player's own, so there are none while another player is near.
- **Cave spiders hang over the way.** `src/spider.ts` is a `Target` with npcdb's `cave-spider` for its numbers: it drops on whoever walks under it, or rears and
  comes, and a bite that is not warded leaves venom, which an antidote ends. `src/systems/spiders.ts` keeps two about the player, offline only: the zone does
  not know them.
- **Blood under the sky lies on what it hits.** `src/outdoors.ts` tells what that is: a house as it is drawn (`src/shell.ts`), a trunk, or the
  ground, whose blood `src/spatter.ts` draws into one map about the player that the ground, rocks and grass read.
- **Robins sleep in nests by night.** `src/nest.ts` weaves the nests and their eggs and finds them places, the same for everyone:
  in the ivy of the village's houses and in low forks of trees by the road. Who runs near one wakes it.
- **Boughs are cut off trees, and nests come down with them.** With the felling axe out at a tree, a stroke at a bough that is nearer
  than the trunk cuts that: two to four strokes at the mark, fewer branches for each that goes wide. `src/bough.ts` parts it from its
  tree, stub and all, by which bough each corner is on (`Shape.bough`), and has it fall; `src/systems/lopping.ts` draws trees that
  lack some and keeps what is cut in the save as `<tree>#<bough>` until it has grown. `felled` in `src/felling.ts` is what others
  read of it: `src/spill.ts` has a nest ride down on its bough or tree and tip out, some of its eggs whole, and its robin is off at
  the first stroke. Like felled trees, this is each player's own and is not seen by others online.
- **A pack of wolves keeps a den in the woods.** `bake/wolf.mjs` exports the Moore template's wolf (Fab Standard License)
  headless, leaves its fur shell off, cuts it to 2,200 triangles and one 512-pixel picture, and puts its clips on as they
  are, since they rest as its rig does. `src/den.ts` finds the den: a clearing in the thickest grove a long walk from the
  altar, the herd and the road. `src/wolf.ts` strolls each wolf about it, howls and runs at a player who comes within
  `aggro_range`, takes turns to bite or leap while the others circle, staggers when struck and goes home whole past its
  leash; its row is `timber-wolf` in npcdb. It goes for whichever of the player and their allies is nearest, and the
  allies fight back. Its tail comes off to a blow, its head and legs once it is down. `src/systems/wolves.ts` keeps three
  as struck targets while the player is near, one in each of the template's coats (`wolf-dark.png`, `wolf-arctic.png`),
  names the one looked at over its health, and lets the dead be skinned for a pelt and fangs. The dead are kept in the
  save, and stay dead until the player has been away a while.
- **Clothes and armour are worn on the body.** `bake/armour.mjs` takes the Moore template's women's clothes and armour
  (Fab Standard License) out of its Unreal editor (`bake/armour_export.py`: each mesh as glTF, for all its cloth, and as
  FBX, which Blender turns into clean weights with `bake/armour_fbx.py`) and moves each from the template's MetaHuman
  rest onto our one skeleton, bone by bone by where its joints stand. Corners the FBX left out take the weights of the
  body under them, evened out across a skirt so it does not crease between the legs; the cloaks' tails, laid out level in their rest, are hung down the back. Each piece is cut down, its
  tints baked into one small picture, and drawn three ways: whole, for others; below the elbow, for the hands; below the
  waist, for the body looked down at. Each carries the skin's triangles it covers, which `figures.dress` leaves out.
  Trousers are drawn in a little under each coat and dress, so that a bent leg stays inside the skirt.
  Plate comes bright, blackened and green; jackets, trousers and dresses in four dyes. Everyone wears what they carry
  (`outfit` in `src/belongings.ts`): a bandit what it will drop, an ally what is in its places, the dead what is left
  on them once looted. Worn pieces come apart with the limb under them (`Remains.dress`, `Anatomy.covering`).
  `?wear=blue-dress,hooded-cloak` puts some on the player to try.
- **The village's doors swing for whoever comes to them.** `bake/houses.mjs` writes where the template hung each that it leaves out to `src/leaves.json`, `bake/boards.mjs` finds room for a sign on each house's wall, `bake/gaps.mjs` measures each way in for a leaf, or two, to fill it, `bake/door.mjs` makes the one leaf they all are,
  and `src/doorways.ts` says which way each opens, where each house's sign hangs and what it is called. A house that is shut stops the player before its door, but never one who is within: `src/closing.ts` has the hours, by the kind of house or by who works and sleeps there. Only the page knows of them, not the zone.
- **A village stands up the road.** `bake/moore.py` exports the houses of the Moore RPG template (Fab Standard License)
  from its Unreal editor, headless, as its example map places their pieces; `bake/houses.mjs` puts each together, builds it a fifth larger for its doorways, sets it on a stone foundation with a stair down from each door
  it finds in its walls, takes away what stands loose in the way out of them, cuts it down, cuts every triangle where its
  picture would repeat and lays all its pictures on one page, so that a house is one draw. Where it had a bed, a table, a stool, a bench,
  a chest, a barrel, a shelf, a jug or a rug, the dungeon's like of it is set in its place (`src/household.ts`), as a second draw
  of its own; the rest of what was within it, but arms and armour, is drawn as a third, small things whole enough to keep their shape, their pictures 128 a side at least, a shelf
  the template stood things on kept with them, each thing set on
  one of those pieces carried onto it where the game lays it. Each of those things is its own entity (`src/systems/things.ts`), its
  range of the draw its own (`src/things.ts`): looked at, it is named, food can be taken, and what is taken stays gone in the save. Bowls, baskets, buckets and plates know what lies in them, and food from the pack can be put in one of their fixed places (V). The houses are the same for everyone, so all that changes is a diff of what was taken and put down, by each house's key in `STEADS`; `src/ledger.ts` says whether a change is made, the save's own diff alone or the zone's while online, and `src/catalogue.ts` lists every thing and place from `houses.json` for both page and zone to check against. It writes the boxes its walls make and its doors to `src/houses.json`, and what is
  stood on in it to `src/stands/`. `src/valley.ts` sets them beside the road with their widest door to it (`HAMLET`),
  levels the ground under each, stands them in the way and wears the ground about them; `src/hamlet.ts` fetches each, and
  what is stood on in it and its walls storey by storey, once the player comes near, after which it can be walked into at
  its doors and up its stairs; what is within it is drawn only near, and stands in the way.
- **Mountains stand about the valley.** `src/relief.ts` has them: `PEAKS` is the list of those that stand by themselves, `PASS` and `VALE` the
  road's way over to a second valley at -z, `HEIGHTS` where trees stop, rock shows and snow lies. The rest are ridges out of noise. The first
  valley's floor and near hills know nothing of them. Ground is drawn out to 2 km, coarser the further off; people sharing the
  valley can go 764 m from its middle (`OUT` in `src/online/ground.ts`). After a change here run `moon run chuckrpg-game:bake-valley`.
- **The village's windows have glass, lit from 18:00 to 22:30.** `bake/houses.mjs` writes each house's windows to `src/windows.json`, `bake/shutters.mjs` which triangles of its model are the shutters in them to `src/shutters.json`, and `bake/panes.mjs` paints `panes.png`;
  after a house's model changes run `moon run chuckrpg-game:bake-shutters`.
  `src/glass.ts` holds the hours (`LIT`), takes the shutters out and puts all of a house's panes in as one draw. One value tells every pane how much it glows, by the game's hour.
- **What is built by hand is a row.** `docs/mapdb/zones/barrow-valley.mdx` has the greens, the lanes and the houses about them, `src/villages.ts` reads it out of `src/rows.ts`, and its notes say what a new house or village keeps to.
  The first fifteen houses are still `VILLAGE` in `src/valley.ts`, which stands them by the road. After an edit run what the row names.
- **The second valley has a farm, a tarn, wolves and two villages.** They are Lakeside and, under the pass, Passfoot, in the row above. The farm is the last rows of `VILLAGE`, the tarn is `TARN` in `src/valley.ts` with its
  water in `src/tarn.ts`, shallow enough to wade everywhere, and `DENS` in `src/den.ts` has both packs. Saves know houses and wolves by their
  place in those lists, so new ones go last.
- **The map is drawn from what the game knows.** M opens it. One shader (`src/map.ts`) draws it over the whole picture: outside from
  two sheets, one of what is near and a coarser one of the mountains about, with heights, distance from the road and woods, that
  `src/sheet.worker.ts` reads off `src/valley.ts`, below from the cells the
  player has seen (`src/walked.ts`, kept in the save). `src/places.ts` lists the valley's places for the map and the compass both, so
  a new place is one row there; the wolves' den and ore show once found. Signs are drawn as text in `src/signs.ts`.
  `src/marking.ts` puts signs that would lie over each other aside, with a line to what they stand for. The first valley is known from
  the start and the rest is blank until the player has been about it (`src/trod.ts`). A click puts a pin in, which the compass points to.
- **The beast in the great hall keeps its own rig.** `bake/triceratops.mjs` only thins Zacxophone's triceratops (CC0) and
  gives it one picture; `src/beast.ts` drives its own clips and adds a nod of the head and a swing of the tail. One block
  beside the start always has a hall (`halled` in `src/modules.ts`), then about one in nine. It and people are both a
  `Target` (`src/target.ts`), which is all a sword, spell, kick or thrown limb asks for; each says where it comes apart
  with its own `Seams`. Its numbers are npcdb's `bone-triceratops`.
  The hall's ceiling is higher (`GRAND`), a bowl of fire hangs in its middle, and old carcasses lie by its walls; nothing
  stands on its floor, as the beast does not walk round things.
- **Hands are posed, not animated.** `src/arms.ts` solves the arm from a wrist
  place, a knuckle direction, a palm direction and a curl. The wrist has limits,
  and the forearm's two twist bones share its roll. `?strain` prints what a pose
  asks of each wrist, to keep poses inside the limits. `hold()` fits the hand to a handle once, at
  load: each finger joint turns until its skin touches, and the thumb lies over the first two. The upper arm takes
  some of the roll too, so that little is left for the wrist. `src/moves.ts` holds
  the poses; the left hand reads the same numbers mirrored.
- **Blows are whole clips.** `bake/fights.mjs` turns sword blows and punches from
  Quaternius's Universal Animation Library (CC0) onto the one skeleton, as
  `public/models/fights.glb`. `src/swing.ts` says when each lands, and everyone
  but the player fights with them. Each ends as the next begins, so they follow on from one another. What is
  struck is what the blade or the fist goes through (`swept()` in `src/limbs.ts`), not who is near at the time.
- **A roll spares whoever is in it.** Ahead the player rolls, back or aside they leap (`src/roll.ts`), no faster than a
  run, since that is all the zone allows. For the first part of it nothing hurts them (`Life.slips`). The clips are
  rentearth's, which `bake/rolls.mjs` cuts to the skeleton as `public/models/rolls.glb`; the eyes go down as the hips do.
- **Nobody is held for good.** The zone sweeps a fall as it does a walk, and a ledge with no room over it is a wall. Who
  can go no way at all, on foot or from the top of a leap, leaps 2.5 m up instead (`HEAVE`, `shut()` in `src/walker.ts`
  and `sim/src/zone.rs`), past no wall and no ceiling. Alone they get their head down for it (`DUCKS`), as a beam may be
  all that is over a sill they could cross.
- **Others jump and roll as the player's own legs do.** `Foe.perform()` puts a whole clip over the rest of a body;
  `Fellow` asks for the jump, fall and landing of `src/legs.ts` as far through as the zone has them, and for a roll. The
  third blow of the sword is jumped into (`Blow.up`, `hop()` in `src/swing.ts`), and the player's own eyes go up with it.
- **Allies carry things.** While nobody is after anybody (`Fray.calm`) they pick up arrows, coins and what heals,
  each into a bag of their own that is saved with the pack (`src/ally.ts`), tend their own wounds, and ask the player
  for what they lack. `src/systems/allies.ts` is the talk, below and in
  the valley alike. What each wears lies in a grid for each place of `GEAR`, which trading shows over the bag: the player has the left side of the window, whoever they trade with the right.
- **Minds are bits.** Everything one who fights knows is a bit in `Sense`, and each thing they can be doing a bit
  in `State`; `RULES` in `src/mind.ts` goes from one to the other, and the first rule that holds is taken.
  `src/fray.ts` finds the senses, says whose turn it is to strike, and keeps mates apart. `src/ways.ts` is A*
  over a grid about the player that knows walls, shut doors, props, and a beast alive or dead.
- **Cuts are fitted to the arm.** `bake/strikes.mjs` sweeps the blade through
  what the player looks at, edge first, and moves the hand to where the wrist can
  hold it so. Captured swings turn the whole body, which a fixed view cannot.
  Click again during a swing to go on to the next.
- **A cut lands on what it is seen to cross.** `contact()` in `src/foe.ts` follows
  the eye's line through the drawn blade, out to two metres, because the hands
  have their own lens. Each strike lands once.
- **A slash cuts limbs.** Once `contact()` says a strike lands, `src/limbs.ts` finds
  what it goes through: capsules on the bones, crossed by the one point of the blade that
  passes nearest the middle of the view. Each limb has its own health and is cut once
  a strike, the one looked at hardest. An arm with none left hangs.
- **Limbs come off.** A full cut that ruins a limb takes it off; a lesser one leaves it
  hanging for the next. `src/sever.ts` cuts the mesh at 29 places once, at load, up to three to
  a limb, and a blow takes the one nearest where it went in; a stump can be cut again.
  What a foe has lost is one number that picks the triangles drawn, and all foes share
  the rest. `src/gore.ts` has the pieces and the stumps that bleed. Without a head or a
  leg, or with one or its trunk ruined, a foe falls (`src/ragdoll.ts`) and can still be cut.
  Pieces and bodies fall by the same solver, `src/verlet.ts`.
- **Blood stays where it lands.** `src/blood.ts` has both kinds. A `Coat` is the
  blood on one skin, painted once a cut into a picture laid out as the skin is, so
  it moves with the body and a hundred cuts cost a frame what one does; each foe,
  the sword, and the player have their own. A `Spray`'s drops fly until `struck()`
  says what face they met, and leave one of the 512 `Stains` there, all one draw. A new
  level only has to give its own `struck()`. How blood looks, and how it
  dries, is in `src/psx.ts`, once for all of them, and compiled only into surfaces that can
  bear it. Bones that lie about get a `Coat` a pile when blood first lands on them (`src/soak.ts`).
- **Blood is counted.** Every stain, coat and drop has a volume. A quick swing
  throws wet blood off the blade until it is clean (`fling()`). Holding Q calls it off the floor,
  the sword, the player and whoever is cut (`src/draw.ts`): stains shrink by what the
  streams take, the streams fill the ball, and letting go throws it at what is looked
  at. What bursts there loses `SPENT` of itself and the rest lands again, so a flood runs down shot by
  shot, and the more there is about the faster it fills. This is Blood Spike: the more blood, the longer its point,
  the faster it flies and the harder it hits (`harm()`); a full one takes off any limb,
  and what it did not need for that goes on through. No fluid is simulated: a stream is a tube on
  sprung nodes, the ball a rippled sphere.
- **Everyone has a side.** `Side[e]` is `foe` or `ally` beside `Enemy` and `Body`; `bodies(game)` is everyone
  and `foes(game)` those the player fights. `src/strike.ts` lands one body's blow on another through the same
  limbs, blood and severing as the player's. A bare hand cripples; only a sword takes a limb off.
- **The HUD is a second canvas** of as many pixels as the picture. `src/systems/hud.ts` gathers what it says
  into a `View` and `src/ui.ts` draws that, only when it has changed. The frame rate is at the top right, and F3 shows the rest of the counts.
  An open window (the pack, the book) is on a canvas of its own over it, drawn again only when something in it changes, and the pointer with what it carries on a small third one that is only moved.
- **What the player has left is in globes**, `src/globes.ts`: all of them are one instanced draw at the end of `Stage.draw`, under that canvas.
  `own()` and `party()` say where each is, and `Face` writes the names beside them from the same.
- **Hurts are numbers and what is left is a bar**, `src/tallies.ts`: up to 24 numbers and 16 bars are one instanced draw between the picture and the globes, and none when there are none.
  Whatever takes health calls `suffers()` in `src/hurts.ts`, in points of which a plain sword blow takes 4; hurts to one body within 0.3 s are one number.
  It is grey if that limb does not bring them down. `src/systems/tallies.ts` shows a bar once a foe is hurt or looked at, never over `game.brow`, where what is told at the top ends; the beast of a hall has its own there, and friends have only globes.
- **Text is in pixel faces at their own sizes**, `src/letters.ts`: Alagard from size 13 up where it has or can be given every letter,
  Fusion Pixel for the small, Seven Fifteen for large Hindi and Noto for small. `bake/fonts.py` cuts them; a file is fetched when a letter of it is asked for.
- **Windows have a frame and a cross**, `src/frame.ts`, drawn dot by dot in code. The pack's cells are 16 of the picture's pixels, so an
  item of two cells or more each way is drawn dot for dot; what is pointed at is told of in a pane beside the grid, against what is worn in its place.
- **The pack holds the item protos.** `moon run proto-zod:rows` writes `GridContents`, `WornKept` and the rest from
  `kbve.item.v1`, and the itemdb and npcdb rows listed in `bake/rows.json`, into `src/rows.ts`. `src/pack.ts`
  keeps what is carried and worn in those types. A new item is a row in the list, its `grid` size in itemdb, a
  place in `haul()` and its `img`, which `chuckrpg-game:bake-items` lays on the sheet: 64 pixels square, and one cell by more
  has a `.pack.png` of 32 pixels to a cell too.
- **Looking down shows the player.** `src/legs.ts` draws the `legs` mesh on a
  second copy of the skeleton, only while the view is low enough to see it.
  The view stops where that mesh would be seen to end at the waist. The same skeleton throws
  the player's shadow, so `src/bearing.ts` gives it the arms they see and the sword.
- **The dungeon has no end.** `src/layout.ts` makes it in 32 m blocks, each from the
  seed and its place alone, builds those near and lets go of those far. Wave
  collapse picks each block's rooms and halls; its pieces cover every combination,
  so it never fails or retries. Two blocks agree on the doorway between them
  without either being made. Rooms are set out first and have doors; the collapse
  leads halls to them. Crates, barrels, chests and doors break, and stay broken.
  `footing` is what the walker, the foe and the blood ask of it.
  `src/modules.ts` is the grid it is laid on, `src/furnish.ts` what stands in it, `src/props.ts` what there is to stand,
  `src/joinery.ts` how that is shaped, `src/warren.ts` what has been done to it and `src/chambers.ts` what is drawn.
  Three blocks in four have a road through them (`src/road.ts`), two cells wide and as high as a great hall, with arches over it and
  niches beside it; the first one leads from where the player starts to the stairs down.
  A road to stairs down is never the only way there: a lesser one leads round it.
  Where a road turns with room to spare, it does so in a court with a well under a hanging fire.
  One block in five has stairs down, in a place of their own (`src/stairs.ts`). The seed and the block alone say where, so both floors agree
  before either is made, and the collapse builds round them.
  What differs from floor to floor is a row of `src/floors.ts`. The second, a crypt, has coffins in slots along its walls and lines of name tags (`src/crypt.ts`): whoever walks through one has it rattle (`src/systems/tags.ts`), and foes who hear that go to look at its far end. Round stairs to a cave the walls give way. A cave has caverns (`src/hollow.ts`), one always beside its first block: shelves at two heights with ramps up to them, fins of rock, and one fire over the highest. `Block.ledges` has how high each cell is, and what stands on a shelf has that as its `y`. To whoever is below, a shelf is a wall; `Ways` goes by the ramps. Black water (`src/water.ts`) stands where a cave's floor is worn down: it slows whoever wades, and their steps and what drips from the rock leave rings on it. The fourth, a tallow works (`src/tallow.ts`), has racks, vats and lit candles as tall as a man, or as a tree in its halls. Every candle's flame there leans toward the great hall by the first block (`Warren.draught`).
- **Hands draw last**, through their own 52° lens over a cleared depth buffer,
  so they neither stretch nor enter a wall.
- **Shadows are worked out, not drawn** (`src/shadow.ts`). Each body has a square of
  floor whose shader follows the line to every lamp past the body's limbs, the same
  capsules a blade meets, so there is no second pass over the scene and a flickering
  torch costs nothing more. They fall on the floor only, not on walls or other bodies.
- **Corners are darkened by N8AO** (`src/shade.ts`), at half size and for the room
  only; the hands are drawn after it.
- **Stone and wood have depth** (`RELIEF` in `src/psx.ts`). `sunk()` in `src/room.ts` says how far below
  its face each texel lies, and the shader follows the eye's line down the slopes between them, writing the depth of
  what it meets, so corner darkening and whatever stands against a wall see it too. It only ever goes inward: feet and blood
  still lie on the face. It flattens out
  from 5 to 14 m, inside the fog, and four lines a pixel keep far texels from sparkling. Outlines stay straight,
  since cutting them would open a hole at every corner of a wall.
- **The level is drawn rougher than it is.** `src/masonry.ts` draws the cells with broken corners, coves under a sagging
  ceiling, dirt along the walls and low rubble, in one mesh a block. Walking, sight and blood still go by the plain cells, so up to
  2.9 m nothing strays more than some 15 cm from them. Anything shaped is a function of its place, so that neighbours meet.
  Beside a cracked wall all is square and flush.
- **The look is in the shader** (`src/psx.ts`): 480 lines scaled up with hard
  pixels, light per vertex but on walls, dithered colour, few triangles. The style is the
  console's, its faults are not: no texture warp and no vertex wobble, edges are
  antialiased, and textures on things that move are blended so they do not
  crawl. There is no post pass.

The stone is from ambientCG (CC0): [Rock064](https://ambientcg.com/view?id=Rock064) on the walls,
[PavingStones138](https://ambientcg.com/view?id=PavingStones138) on the floor and [Rock030](https://ambientcg.com/view?id=Rock030)
overhead. So are the boards of [Planks037A](https://ambientcg.com/view?id=Planks037A), the timber of door frames,
[Wood060](https://ambientcg.com/view?id=Wood060), and the iron, [Metal055A](https://ambientcg.com/view?id=Metal055A). `moon run chuckrpg-game:bake-stones` shrinks them to the game's texels and few shades, and lays the wall's and the floor's anew in patches
joined where it shows least, so that a tile of 4.8 m holds no obvious repeat. A wall's cells show the tile's halves in turn.
More moss, bright where it stands out and dark below, and wear are grown in the shader by where they are in the level, so they never repeat.
The shader also brings everything toward one palette, and lights what is near the player a little where no torch reaches.

Each texel of stone is drawn as sixteen small hard ones with the overhead rock's own grain on them, or
that of timber or iron on what is made of those. They are the same size
on the wall at every distance: anything that changed with nearness would be seen to change.

Ferns along the walls are made once in `src/masonry.ts` and copied into one mesh a block (`src/ferns.ts`), where each corner knows
its fern's root and when that was lit: the shader burns it away by itself. `src/systems/embers.ts` has what fire does. A torch, a burning
body or a fern that burns lights those by it, and one hurts whoever walks through it, the player and allies too.
Those who walk by themselves go round one or wait for it to burn out (`src/wary.ts`), but one in four does not see it until it hurts. Floors and walls are left
black by a second, smaller `Stains`, and bodies by the second colour of their `Coat`. Feet go through ferns, and through
the bones, which `src/heap.ts` takes from the skeleton's own body. Some heaps get up when the player comes near,
unless a sword or a kick scatters them first (`src/systems/heaps.ts`).

`public/models/character.glb` is in LFS. `moon run chuckrpg-game:bake-character` makes it
again from chuckrpg's `character.glb`, which is not in git. It also reads the
full-size skin maps under `apps/rentearth/source/metahuman/lucky`, in LFS, and
shades their creases into the colour.

`public/models/hair.glb` is the hair and beards: cards of MetaHuman Creator's own grooms, which `bake/hair_export.py` takes out of Unreal 5.9
and `bake/hair.mjs` fits to our head by the page all MetaHumans share. Each style says how thick it stands over the head, which is painted on
the skin beneath it, and which of its triangles each hat covers, so bake it after `character.glb` and `armour.glb`. Its pictures are grey:
the game colours them by the `Look`. A shut helm leaves no hair.

A file of `public/` is asked for by `file('models/wolf.glb')` (`src/files.ts`), never by its path: the build names each by its
content (`files.vite.ts`), so a browser keeps it from one release to the next, and a model ends in `.bin`, which Cloudflare keeps too.

Everyone whose work is in the game is in `public/CREDITS.txt`, and in short under Settings, Credits (`src/credits.ts`). Add to both with any new asset; `src/credits.test.ts` fails while they differ in how many works they name.

## Where things go

`src/main.ts` loads the game and runs a list of systems once a frame, in order. A new feature is a new
file in `src/systems` and a line in that list.

- `src/systems/*.ts`: one job each. What only a system needs, it keeps to itself.
- `src/game.ts`: what systems share, and the components. Foes are [bitecs](https://github.com/NateTheGreatt/bitECS)
  entities: go over `foes(game)` and read `Enemy[e]` and `Body[e]`, never one foe by name.
- `src/loot.ts`: what a broken chest, crate or barrel holds, always the same for the same one, and how
  it falls, lies and comes to whoever walks near. The counts are in `game.purse`.
- `src/folk.ts`: who lives in the valley. Their names, days and lines are rows of `docs/npcdb`, named in `bake/rows.json`; the list here
  adds which house of `HAMLET` each sleeps and works in, what they wear and whether they keep a horse. `src/systems/folk.ts` has them go
  about it, gives them a body while the player is near, and lets them be spoken to. Any entity with a `Rider` (`src/game.ts`) is put on its
  horse, ridden along `way` and set down by `src/systems/horses.ts`. They are each page's own: the zone knows nothing of them.
- `src/looks.ts`: faces. Everyone is the one head: a `Look` bends its rest shape, repaints its page and names the hair and beard that grow on it,
  and `tall` and `broad` size the whole figure.
  `FOLK` has one each; bandits share `STRANGERS` of them, allies and other players `FRIENDS`, chosen by id in `muster`. Made while the
  game loads; triangles keep their order, so clothes and cuts still fit.
- `src/rows.ts`: the items the game uses, out of `docs/itemdb` through the protos. Generated: name a row
  in `bake/rows.json` and run `moon run proto-zod:rows`. Its `rust` part goes to `sim/src/rows.rs`.
- `src/health.ts`: the player's health, potions, and coming back after a death. Whatever hurts them calls
  `game.life.hurt(harm)`.
- `src/ways.ts`, `src/mind.ts`, `src/fray.ts`: the way to anywhere near, what someone does next, and who
  fights whom and from where. `src/systems/attack.ts` gives them the game's bodies.
- `shrine()` in `src/furnish.ts` makes a room here and there a shrine, with an altar that heals the player and their allies once.
  For `FEE` coins (`src/altar.ts`, `src/systems/shrine.ts`) it also takes them out before the barrow they came in by, which `src/systems/surface.ts` does.
  Online they wait until the zone has the payment on its disk (`Due`), and it lets nobody out who is dead or in a fight (`zone/src/altar.rs`).
- The game opens on a title (`src/title.ts`): sign in or go on as a guest, then choose one of three characters, each a save slot shown as a card with
  what is worn. An empty one begins a new game, and is taken from then on. Letting go of the
  mouse pauses. Both are screens of lines to pick from by keys or pointer (`src/screens.ts`). `?boss` has no title and is not saved.
  A script that plays the game has to choose a character first: Enter twice where signing in is not offered, else also `Play offline`.
- Behind the title's menu is the valley itself, once it is there: `vista()` in `src/systems/surface.ts` draws it with nobody in it, from shots
  in `src/tour.ts` that each drift for a while and go dark into the next, turned a little toward the mouse. `public/title.webp` stands for
  it until then, and is the first shot without the menu.
- One can sign in with a KBVE account from the title by Google, Twitch or Discord (`BY` in `src/account.ts`, over `AuthBridge` of `@kbve/astro`), and need not. In a frame, as a Discord Activity is, it is not offered, since a provider's page may not be shown in one.
  In development vite passes `/supabase` on, as Supabase answers no page of 127.0.0.1.
- Enter in play opens a line to chat with everyone in the games' `#general` on chat.kbve.com (`src/chat.ts`, one at a time in
  `src/talk.ts`). Only who is signed in can; the gateway lets `?game=psx` in (`GAME_PROFILES` in `services/chat`). It is reached as soon
  as the title knows who is signed in, and the title's corner says whether it is. Another game's player is named with their game, and a line
  said as it is said makes a sound (`src/blip.ts`), which the settings can turn off.
- An account's characters are on the zone too (`zone/src/saves.rs`), in the SQLite file `SAVES_DB` names: `GET /play/saves`, and `PUT` or `DELETE
  /play/saves/{slot}?revision=&page=` with the revision last seen and the page's number, which is refused once another page has been there. The last five before each are kept aside, an hour apart,
  and the whole file is copied once a day to `SAVES_COPIES`, on another disk, for 14 days.
  `src/roster.ts` keeps the browser's copy and the server's the same: at the title, and after each save. `autosave` there saves twice a
  minute, 3 s after something was done, at a pause and as the page is left, whenever the game is `settled`; an account's within 10 s of a deed and as the page is left whatever they are at, since
  the zone has the deed, and then from where they last stood. A guest's stay in the browser;
  the first account to sign in there, if it has none, is given copies of them (`&adopts=1`).
- What an account's character has is the zone's to say, by its sheet ([characters.md](../../../docs/plans/psx-online/characters.md)). `src/online/teller.ts`
  sends what `src/tally.ts` counts, all that is owed first on each new line. What is not yet on the zone's disk is in the browser under
  `psx.owes.<account>.<slot>`, by page, and the next page sends it on. At the title `righted` in `src/roster.ts` mends each save by its sheet; what there
  is no room for is its `over`, and lies at the player's feet. The pause says `Saved to your account` only once the save is there and every
  deed is on the zone's disk. A page whose account plays on elsewhere, or is signed out, stands still for good (`kept.halted`): also one that
  comes back after another played, which it knows by the pages the zone names (`overtaken`).
  The page that is given the seat first looks whether the one before it saved while its own game was made (`takes`), and is then loaded anew to go on from that;
  if it has something too that the server never got, the player is asked which of the two is to stand (`splits`), and nothing is written before. By which is newer it goes by the revision last seen and not by the clock.
  At the title, `settle` still has the later one stand by the clock, unasked;
  from the seat on the zone takes no save of a page before it. What was asked of the houses as the line was lost is
  settled by how they are on the next one (`src/asked.ts`).
- `src/save.ts` has the slots, in the browser's own storage. A game goes on from where the player was; a death leads
  back to the altar they last prayed at (`altar`), a cold one too. In the valley it leads to the altar there (`src/wakes.ts`). Each system adds what it alone knows through `game.keeps`, and starts from `game.resumes`. Blood, soot and burnt ferns are not kept.
  A save made before the dungeon was laid out anew (`laid`) goes on at its start with all the player carries and their allies (`fit`).
- Vases stand in corners and break at one blow; tables, with stools, and bookshelves stand along the walls of rooms.
- `src/books.ts` fills shelves with books that stand, lean and lie in piles; `bake/books.mjs` cuts their picture.
- `src/bottle.ts` has the bottles on tables, shelves and crates. Each is a prop that breaks, as a jug is.
- `src/inn.ts` has the inn's candles. The innkeeper goes round and lights them at dusk and puts them out before she goes home; those up the stairs and behind the counter follow once her round is done. While she is hurt or afraid they stay as they are.
- What is worn has its places in `SLOTS` of `src/menu.ts`: the left hand has a shield or a kite, the neck one thing, and either hand a ring (`RINGS` in `src/pack.ts`). Rings and necklaces are not seen on a body.
- `src/kite.ts` has the kites she sells, which fly from the left hand wherever there is open sky: the wind of `src/systems/wind.ts` carries one up on its string from the left hand; the wheel lets string out and in, and the right button tugs.
  `bake/kites.py` cuts each sail in Blender and lets a cloth in the wind belly it out, into `src/kites.json` (`moon run chuckrpg-game:bake-kites`). Others online see it, as `worn` names it.
- `src/candle.ts` has the candles on tables, altars and every other shelf. The nearest lights a little, when nothing that is carried or thrown needs the lamp.
  Each is a prop of its own: a blow on it, or on what it stands on, breaks it into its stick and two lengths of wax.
- `src/gear.ts` has the shape of every item in itemdb as it lies on the floor, coloured from one small sheet.
- `src/lathe.ts` turns anything round: vases, barrels, and the cup and shaft of a torch.
- Every hall but the one beside the start is guarded: two heaps by its walls get up when its beast does. `?boss` on the
  address starts at the door of the nearest.
- The bow takes the sword's place in hand (R, or from the pack). `src/bow.ts` has its shape, which bends as the string comes back, and how long
  a shot takes; `src/systems/bow.ts` puts both hands to it; `src/arrows.ts` has every arrow loosed, in one draw. An arrow stays in whatever it hits, goes
  along with a limb it is in, falls when that is gone, and is picked up by walking to it. `pierce()` in `src/strike.ts` says what it does to a body.
  `BREAKS` says how often one snaps on what it hits. They are taken back by hand (`spent()` in `src/systems/sword.ts`), which a blow puts an end to; two broken ones bind into a good one.
  One in three of those who live in the dungeon has a bow too (`archer()` in `src/haunts.ts`, `Shoot` in `src/mind.ts`): they shoot from afar, and use their fists up close.
  Once dead they can be stripped with E (`src/systems/spoils.ts`): the arrows in their quiver first, then the bow, or both at once if the player has none.
- Old polaroids (`src/polaroid.ts`) are photographs from Unsplash, gone black and white in a frame drawn here. Inside Discord
  the app must map `/unsplash-images` to `images.unsplash.com`, or they stay dark.
- `src/painting.ts` hangs old portraits on the walls of rooms, from Unsplash too: varnished and cracked in a tile of the walls' own page, so they and their
  wooden frames need no other draw. A blow brings one down, out of its frame.
- Shields (`src/shield.ts`) are all made by one function from a row of numbers each, of the page's wood and iron. Behind is a
  handle, a strap and iron for a torch; `src/systems/shield.ts` has the right hand sheathe the sword and put one there.
- Every blow at the player goes through `ward()` in `src/systems/guard.ts`. What a guard takes, how it mends and what a block
  raised just in time does are in `src/guard.ts`, with a row of numbers for the sword and each shield.
- What is worn and held wears out: `src/wear.ts` has how long each lasts, where its `wear` row in itemdb does not say, and what
  each use takes. `wears()` in `src/systems/wear.ts` does it. A sword goes blunt; anything else breaks.
- `src/fixture.ts` has what is built in and can be worked, such as gates; `src/ironwork.ts` has their shapes, and
  `src/systems/fixtures.ts` shows, works and moves them. A block lists its own in `fixtures`, and `Warren.worked` keeps which
  have been. `struck(from, to, true)` sees between bars, where blows and arrows stop.
  A lever or a winch lists the ids of the gates it `works`, and its chain runs along the wall to them, or by `chain`.
- `src/plan.ts` draws up which of a block's modules lead where, its rooms, road and doorways; `src/layout.ts` digs that and puts everything in it.
- `src/hoard.ts` bars some of the dead ends that have a chest, and places the lever or winch that raises the bars.
- `src/marks.ts`: marks that are always true. White hands are only beside a bolted gate, on the side it opens from; three cuts are only over stairs down.
- `src/quarters.ts`: rooms by what they were used for, with their furniture: `bunks`, `washhouse` and, about a winch, `gallery`. Rugs, drains
  and hooks are a block's `flats`, in nobody's way and part of its walls' mesh. `src/cloth.ts` paints the cloths, all on one tile.
- `src/lift.ts` and `src/systems/lift.ts`: the lift between floors. The cage never moves: its shaft goes past it, and the player is moved to the
  other floor where the two look alike. `Warren.shaft` says where it is, the same on every floor; while that is null there is none.
  Online there is one cage for all, which `sim/src/cage.rs` has go; `src/online/cage.ts` has the page's own do the same, and each rider is moved by their own page.
- `src/systems/raids.ts` has the raids of a player alone, by the rules of `sim/src/raid.rs`: raiders with no one near are only a place on the road, and are given a body once in sight. The zone has those of a shared valley, from its welcome on; until then, and while each try to reach it fails, the page's own go on.
- `src/words.ts`: all that the player reads, from `schemas/i18n/locales/<language>/game.chuckrpg.json`. English is the source, and is what is said where another language has nothing; a language is offered in the settings once it has that file. Text is asked for when it is shown, never kept. What the rows of `docs/itemdb`, `docs/npcdb` and `docs/professiondb` say is in English there, and in `src/said/<language>.json` by the English text (`gloss()`, `nameFor()`); a new row wants a line in each and is read in English until then; `words.test.ts` fails once a tenth is missing.
- `src/clerk.ts`, `src/systems/clerk.ts`: who takes the fare at the window of a lift's room, once for each floor. The cage comes to no floor that is not paid for; the stairs are free.
- `src/station.ts`: the room before a lift, as those who keep the lifts build it: the same on every floor, and for whatever else is theirs.
- `src/parts.ts` has the pieces props are made of. A blow that does not break a crate, barrel or chest knocks those near it
  askew, and a blade leaves a cut. A swing lands on what is looked at, or else on what it brushed.
  `src/eyed.ts` finds what is looked at, and the dead who lie about never stand in for it. `src/outline.ts` draws a
  line round it, or round a heap of bones or a limb that could be picked up, and tints it: a mask of it alone, then every pixel just outside that.
- A new game begins on floor 0, a valley (`src/valley.ts`: its ground, worked out in `src/land.worker.ts`; `src/day.ts`: its light; `src/wayside.ts`: the
  tollhouse over its road and the lamps in pairs along it). A doorway (`src/arch.ts`)
  behind where the first road begins leads to a barrow there, and two more behind other roads of that floor (`exits`) to two others, each
  drawn through the other (`src/systems/surface.ts`). The company comes along. The pack, potions
  and the torch work out there, with things that lie about of its own (`game.lies`); the sword, the shield and the bow do
  too, and an altar there saves the game. Who is where is `In`, a component: `bodies()` has those where the player is, `those()` those of one place.
- The pointer is a gauntlet, with a badge beside it for what the right button would do there (`shows` in `src/menu.ts`). Its frames are in
  `bake/pointers.aseprite`; `chuckrpg-game:bake-pointers` lays them on `public/textures/pointers.png`.
- A torch can be taken off its wall, carried lit in the left hand or kept in the pack, and put up on any bare wall (`src/systems/torch.ts`).
  Taken with one in hand it goes in the pack, and comes to hand when that one is thrown or put up.
  E throws it when there is no wall at hand. `src/brands.ts` has those that lie, fly or are in a foe's fist, and `src/burn.ts` whoever
  is on fire. Foes fetch one from the floor, and throw it or swing it (`Fetch` and `Hurl` in `src/mind.ts`).
  A hand shutting a door closes round its bar and stays on it (`barred` in `src/systems/doors.ts`).
  With a torch, a shield or a bow in the left hand the right one does it, its sword at the hip meanwhile.
- Beside a bow the torch is in the right hand (`Hands.bears`). Starting a shot drops it, still burning, if there are arrows.
  Allies open the shut doors on their way, and foes do not (`door` in `src/ways.ts`).
  Allies take one off a floor or a wall near the player in their left hand while it is quiet, and heat their swords over it before
  they go at someone far enough off (`Temper`). Their hot blades do what the player's do.
  Blocking with one in hand heats the blade: the next blow that lands burns, and the one after it by half.
  Held there too long the hilt scalds the hand and the sword falls (`src/hilt.ts`); E takes it up again once it has cooled.
  `seats()` in `src/room.ts` finds the flat of a stone for its plate. The one in hand has the last wall lamp and throws no shadows.
- `src/bones.ts` knocks bones out of skeletons and the beast: the rib or finger nearest the blow leaves the body's own mesh,
  falls and lies there. Splinters come off with it.
- `src/wreck.ts` is what broken things come apart into: boards, iron and shards that fall, lie flat and sink away,
  80 at most and in one draw. `batter()` is the one way to strike a prop.
- Two blocks in three hide a vault (`vault()` in `src/furnish.ts`): a better chest behind a wall that only a
  crack gives away, and four blows break.
- `src/stage.ts`: the renderer, the two scenes and the order they are drawn in.
- Anything to be bled on goes in `game.coats`, and anything unseen at first in `game.later`, so that
  it is compiled at the start and not in the middle of a fight.
