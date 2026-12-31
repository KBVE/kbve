# Source art

Exports kept whole so a bake can be run again without the tool that made them.
The licensed model and texture files are Git LFS pointers (see `.gitattributes`
here). Their blobs stay on git.kbve.com; pull them with
`./kbve.sh -lfs rentearth pull`.

- `metahuman/<name>/`: MetaHuman Creator's DCC Export for a character:
  `head.dna`, `body.dna`, `Maps/` and `Masks/`. `bake/export_fbx.sh` hands
  `Maps/` to `fbx_to_glb.py`, which takes the eyes and lashes from it.
  MetaHumans are licensed from Epic: the blobs stay on the private LFS store.
- `outfits/<name>/`: an outfit's raw parts as `bake/export_outfit.sh` takes
  them out of Unreal, fitted to nobody: each skinned mesh as FBX on the
  MetaHuman body skeleton, the body it was modelled on
  (`David_CombinedSkelMesh`, whose first 30,455 points are a MetaHuman body's
  own, in order), every texture, and `outfit.json` saying which slot uses
  which. `bake/outfit.sh <name> <character>` fits one to a character as
  pieces, one a slot, in `game/assets/models/<character>/gear/<name>/`, with
  its maps shared in `game/assets/gear/textures/` (see `game/src/gear.rs`).
- `animations/<set>/`: sequences made on a mannequin of the MetaHuman's
  bones, as FBX; only those the bake uses. `fbx_to_glb.py` takes one as
  `name=path` and puts it onto the character's skeleton.
  `gasp` and `gasp_rifle` are the Game Animation Sample's, unarmed and
  with a rifle. `manny` is the idle, gaits, jump, climbs and swim the model
  had first, as `export_fbx.sh` retargets them in Unreal: the first six are
  replaced by `gasp`'s and kept in the game's file as `manny_<name>`.
  From `gasp` the crowd has a set of its own, the `Relaxed` idle, walk and
  run, and a figure standing takes a break now and then: the `Idle_Break`
  sequences, and for the crowd the three `LookAtPOI` gestures.
  Also from `gasp`, and from `gasp_rifle` where it has the same: the step
  of a turn on the spot, the heavy, rolled and stumbled landings, the slide,
  going down onto the haunches and up, breaks taken there, and sitting on a
  bench with getting up off it.
  `lyra` is the Lyra Starter Game's, exported from its project as FBX: the
  rifle held up to the eye, its magazine changed and its trigger pulled on
  none, and the leaps back and aside.
  And `gasp`'s one-metre mantle, which is the climb onto anything waist to
  chest high; the step, the two-metre climb and the ledge are still
  `manny`'s.
  `paragon_wraith` is Wraith's from Paragon, as retargeted to the mannequin:
  a hit taken from the front, and going down forward.
