---
audited: 2026-12-13
status: partial
---

# RentEarth — Robot locomotion

The starship's robots (`apps/rentearth/game/src/actors/robot`) share one
body of behaviour whatever moves them: a `Post` (stretch of the ship's ways,
pace, rests, finish), the LCD face and moods, giving way, glancing at the
player, and trips ashore: one robot (`Post::escorts`) goes out with the
player, another now and then looks the landed ship over from the deck.
A kind decides what of the city an escort can follow the player over:
wheels wait at the foot of stairs (`escort::riser`), legs would not. What differs is a `Kind`, which says two things:
which of the ship's links it can take (`Kind::crosses`, routed by
`Kind::route`) and how its body answers its going.

| Kind       | Ways it takes             | Body                                        | State    |
| ---------- | ------------------------- | ------------------------------------------- | -------- |
| `TwoWheel` | floors and ramps          | differential wheels, balanced pitch spring  | built    |
| `Tracked`  | floors and ramps          | two tracks, no balance                      | planned  |
| `Legged`   | floors, ramps and stairs  | stepped gait, body bob                      | planned  |
| `Hover`    | anything                  | float height, drift, no ground contact      | planned  |

Kinds live in a Rust table (`POSTS`), not a docs/*db row: robots are ship
fittings with no npcdb identity, and nothing outside the game reads them.
If robots become things the player owns or buys, they move to a row.

## Tracked

Same differential as `TwoWheel` (`drive::wheels`), a track's speed in place
of a wheel's spin: scroll the tread texture by the side's distance and turn
the sprockets by it. No balance spring: the body is rigid on the tracks,
pitched only to the floor's slope. A model with left and right track bones
is all it needs; routes, trips and giving way are as they are.

## Legged

Takes the stairs, so `Kind::route` lets it reach the upper deck from the
hold and go ashore from there. The body needs a gait: feet planted on
`Solids::top` at a stride's length, swung through an arc, the body bobbing
half a stride out of phase. On the stairs a foot's target snaps to the step
it lands on. Pace drops on stairs. Needs a legged model and its bones.

## Hover

Crosses anything, so its route is the straight line and the ship's links
only matter for not going through walls. The body keeps a float height over
the floor on a spring (the same `Balance` shape), drifts a little at rest,
and banks into turns instead of pitching. No wheels; a thruster glow under
it in place of the wheel joints.
