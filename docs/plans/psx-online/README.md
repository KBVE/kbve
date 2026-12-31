# psx online

Everyone who is out in the valley can see each other there. Built as chuckrpg's
zone is, on `crates/simbody3d` (rapier), with rules and a wire of psx's own.

| Part | What it is |
| --- | --- |
| `apps/chuckrpg/game/sim` | The valley and how one walks in it, at 30 ticks a second |
| `apps/chuckrpg/game/zone` | The server: 64 seats, one valley, snapshots 15 times a second |
| `apps/chuckrpg/game/client` | Prediction and the wire, as wasm for the page |
| `apps/chuckrpg/game/src/online` | The page's side: the line, the player's feet, others' bodies |
| `schemas/proto/kbve/chuckrpg/v1/zone.proto` | The wire |

## Decisions

- **The zone decides where players are.** The page sends inputs, steps itself
  by the same code at once, and is put right by snapshots. A horse is the
  page's own, so the zone only holds a rider to a gallop: a page that lies can
  go that fast through walls, and can join wherever it likes. Nothing is won by it yet.
- **The ground is not a rapier collider.** It is read from the game's own 2 m
  heights, as `ground()` does, so slopes cost no speed. Built things are colliders.
- **The game's code is the source of the valley.** `bake/valley.mjs` writes it
  for the sim, with walks the game's own feet took, which a test holds the sim
  to within 0.5 m. Five of the 57 part ways and are named in `sim/tests/walks.rs`.
- **What the zone does not know, the page goes round before it asks**: horses,
  wolves and shut gates. Roots and stones are only drawn under the feet.
- **A dungeon foe is the zone's to keep and a page's to move.** The dungeon's
  walls are known to pages alone, so the page of the nearest player moves a foe
  and has it fight, and hands it over when another is nearer. How hurt it is, that
  it is dead and what was taken from it are the zone's: every page tells it of
  their own blows, and what lies on the dead goes to whoever is first.
- **The village's injuries are the zone's, their days are not.** The hour says where
  each villager is, so every page puts them there itself. The zone keeps only who
  is hurt, down or in bed until five in the morning.
- **A villager in danger goes as a foe does.** While one runs or fights, the page
  of the nearest player moves them and tells of them in its `ZoneLead`, as
  `folk <their place in FOLK>` of kind `villager`; the rest follow. The page that
  moves a foe tells of its blows on them, and the page that moves them of theirs.
- **Raids are the zone's.** Every other night there are players near the village,
  the zone sets raiders out at the far end of the road (`sim/src/raid.rs`) and
  walks them to the square. A page takes over one that is within 13 m of its
  player, has it fight, and lets it go beyond 16 m, as pages know no ways
  further off. Whoever is left goes home at four. `ZONE_HOUR` has a zone begin
  at another hour, to try one. A player alone has raids too, which their page runs
  by the same rules.
- **A vein of ore is worked out for all.** The page that works one out marks `vein
  <x>,<z>`, its place in whole metres, kind WORKED; the zone keeps it for 12
  minutes (`sim/src/veins.rs`) and tells of it with the seconds left as its value.
  Until it is worked out each page has a seam of its own there, and two at one vein
  each keep what they free.
- **The lift has one cage, which the zone has go.** It is the mark `cage`, kind
  WORKED, of value `1 + step + 8 * floor + 64 * to` (`Step` in `sim/src/cage.rs`),
  told as it changes and in the welcome. The marks of its levers are pulls, and are
  not kept. Everyone in it rides, each moved by their own page; it is there once
  none of them is left on the floor it came from. The fare is still each player's.
- **The beast of a great hall is a foe with one health.** It is `beast <hall>` of
  kind `bone-triceratops`: `pitch` is 1 while it is up, `pose.blows` counts what it
  has begun and `pose.step` is which of `DOES` in `src/beast.ts` that was. The page
  of the nearest player has it think, and does not hand it over in the middle of a
  blow; each page judges what it does to its own player and allies. It is whole
  again once it lies down to rest.
- **What a wolf loses, all see.** A page tells of a cut as a blow on
  `wolf <number>`; the zone keeps it as that wolf's fate, only a tail while it
  lives, until another takes its place.
- **One account has one seat.** A newer page takes it from the older.
- **Players do not collide with each other**, and cannot strike each other.

## Steps

1. Done: others walk, ride, swing and wear what they wear, by name. Chat is the one the games share.
2. The zone has wolves, horses, doors and the hour.
3. Done: the dungeon is one for all, with its doors, its goods and its foes. The beast of a great hall is shared as they are.
4. Saves on the server, and sign-in inside Discord.

## Not shown of others yet

Shields, torches, bows and spells; jumping has no pose; getting on a horse is at once.

## Before it is public

- The owner's review of the proto for the git mirror.
- A host for the zone, and `SUPABASE_URL` set on it: without that it takes anyone, by any name.
- A home for the page itself, which has none, built with `VITE_PSX_ZONE`.
- In Discord the socket has to go through its proxy, and signing in there is step 4.
