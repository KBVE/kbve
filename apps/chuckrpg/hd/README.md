# ChuckRPG HD

The same game as `../game`, drawn by Godot 4.8 for download. One zone, one set
of characters, rules and rows; only what is seen, heard and pressed is its own.

    bridge/  a GDExtension crate: `ZoneLink`, a player's place in a zone, and
             `Land`, the valley. Prediction and the wire are `psx-client`'s, and
             the simulation is `psx-sim`'s
    godot/   the Godot project

## Rules

- A rule or a number goes into `../game/sim`, the zone or a `docs/*db` row,
  never into GDScript or this crate.
- It plays online only.
- It is refused by a zone whose ground is not its own (`psx_sim::ground::hash`),
  so a release of the zone that changes the ground needs one of this.

## Running it

Godot has no pin in `.prototools`; take 4.8 from godotengine.org.

    cargo build -p chuckrpg-hd
    sh apps/chuckrpg/hd/models.sh                     # needs the models from LFS
    moon run chuckrpg-game:zone-dev                   # in a terminal of its own
    godot --path apps/chuckrpg/hd/godot --editor      # once, to find the extension
    godot --path apps/chuckrpg/hd/godot -- --name=ann

Click to look about, WASD and space to move, Escape to let the mouse go.
`--zone=` names another zone. Nobody can sign in yet, so a zone that has
accounts, as the live one has, turns this away.

    GODOT=<the binary> moon run chuckrpg-hd:smoke     # two players, no window

Every Godot project here is on one engine version, 4.8, and takes the `godot`
crate from the root `Cargo.toml`. Its newest release, 0.5.6, has the 4.7 API,
which 4.8 runs; the one after brings 4.8's.

## Not there yet

- Foes and creatures are shown, but a foe is moved by a page near it
  (`ZoneLead`), which this is not. Fighting waits for that to be in `psx-sim`.
- Signing in: the zone lets nobody in by a token who does not say which page
  they are, so that has to be settled with it first. Then playing a kept character, and
  what lies on the ground or in houses.
- Clothes and hair (`armour.glb`, `hair.glb`), and what is in people's hands.
- A cast, a kick, a hand put out and a flinch, which the page poses bone by bone,
  and a body that falls as it was struck. The dead are laid on their backs.
- Houses: everything built is a block. Without the models everyone is a capsule.
- An export; the extension is loaded from `dist/target/`.
