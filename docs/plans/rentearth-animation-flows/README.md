# rentearth: animation flows

A **flow** is a short script of what a figure does, in play's own terms, run in
the Animation Museum on one figure and checked as it plays. One clip looked at
alone can be fine and still break in a chain: a hit landing mid-reload, a fall
while getting up, a sprint into a vault. Flows are how we look at the chains,
how each new clip or weapon gets tested, and the list of edge cases to keep
covering. Tracks #156.

## How a flow runs

Each step sets the figure's state the way play sets it (`Figure` fields, the
`Weapon`'s drawn and up, the speed) and holds for a while. The museum advances
the figure's clocks itself, as it does for the hit and down trials, so the
game's own `animate` / `rise` choose and join the sequences. Nothing is played
by name: a flow tests the wiring, not the clip.

```
walk 2s -> aim 1s -> fire -> aim 0.5s -> reload -> walk 1s
```

What every run checks, each frame, from the figure's pelvis and the weights:

| Check | Fails when |
|---|---|
| No pop | the pelvis moves more than 0.25 m in one frame (60 fps) without root motion to account for it |
| Stays put | the pelvis ends more than 0.6 m from the figure's place, after a flow that does not travel |
| Lies down | a death ends with the pelvis above 0.5 m |
| Stands up | the pelvis is under 0.8 m two seconds after a get-up ends |
| Whole weights | the clips playing weigh under 0.95 or over 1.05 in total, below the waist |
| Numbers | any bone transform is NaN or infinite |
| Hand on the gun | the left hand is off the weapon while a rifle clip says it holds it (`support` ≥ 0.9) |
| Muzzle on aim | sighting, the muzzle is more than 3° off the line aimed along |
| Measured at all | the pelvis never moved, a flow with a weapon never had the left hand measured, or one that sights never had the muzzle measured |

A fault of the hand or the muzzle is told once, as it ends: when it began,
its worst, and how long it held.

`RENTEARTH_MUSEUM_FLOW=<name>` runs one headless with `RENTEARTH_SHOT` and
prints a line per failed check, so a flow can sit in a moon task and a bake
can be refused on it. A headless run:

- steps a sixtieth of a second a frame whatever the machine is doing, so a
  busy machine is slower and finds the same;
- starts each flow from the figure as first worn (`Worn::rewind`), dressed
  for it before it begins, so a flow finds the same whatever ran before it;
- ends with one line, `museum flows: 16 run, 0 flagged, 0 waiting on the
  bake`, and the game exits non-zero if any was flagged. `flows.sh` takes a
  run without that line for one that died;
- says `waits on the bake: no <sequence>` for a flow or a chain the
  character was baked without the sequences for (`Flow::needs`), and does
  not run it. On the committed bake that is said and does not fail, even
  where all wait (`0 run, 17 waiting on the bake: nothing judged`); a
  preview bake is the one being judged, and waiting fails it.
- `RENTEARTH_MUSEUM_SHOTS=<seconds,...>` saves a frame at each of those
  seconds into every flow, as `<RENTEARTH_SHOT>-<flow>-<seconds>.png`;
  `RENTEARTH_YAW` and `RENTEARTH_PITCH` set where it is seen from, and
  `RENTEARTH_CANVAS=960x540` leaves the figure room between the panels.

### The gate

```
moon run rentearth:game-flows-gate
```

runs the flows and the chains on the committed bake, then on the preview
bake where `game/assets/preview` has one, and exits 0 only if all four
finished and none failed. It is what a bake is held to before it is
committed. `moon run rentearth:game-flows -- <name|all|chains|shelf[:a,b]>`
runs one (`RENTEARTH_PREVIEW=1` for the preview bake). A run may take
`RENTEARTH_FLOWS_TIMEOUT` seconds (3600; the shelf 14400): on a quiet
machine the 16 flows take about three minutes and on a busy one a quarter of
an hour. `flows.sh` leaves the world out and never writes the save.

## Flows

### Weapon (the template for any new gun)

| Flow | Steps | Edge cases it covers |
|---|---|---|
| `rifle.walk_fire_reload` | walk → aim → fire → reload → walk | the basic loop; reload over a walk is upper body only |
| `rifle.fire_dry` | aim → fire ×5 → fire (empty) → reload | the click on an empty magazine; `rounds` resets at the end, not the start |
| `rifle.reload_cancelled` | reload → sprint at 1.0 s | reload interrupted: the hand goes back to the weapon, the magazine stays as it was |
| `rifle.strafe_aim` | aim while walking each of the 8 ways, a whole stride each | the back brings the muzzle onto the aim in every way, through the stride |
| `rifle.strafe_jog` | the same at a jog | |
| `rifle.strafe_crouch` | the same on the haunches | |
| `rifle.crouch_cycle` | crouch → crouch-walk → aim → fire → stand | crouch transitions with a weapon up |
| `rifle.melee` | aim → melee → aim | a butt strike over the gait; the hand leaves and returns |
| `rifle.toss` | aim → grenade toss → aim | left-hand toss; the weapon stays in the right |
| `rifle.stow_draw` | holster → walk → draw → aim | `Weapon.drawn` both ways while moving |

A new weapon copies this table with its own clips and must pass every row
before it is baked into the committed file.

### Locomotion

| Flow | Steps | Edge cases |
|---|---|---|
| `walk.start_stop` | idle → walk 3 s → idle | foot plant at the stop; no glide |
| `run.pivot` | run → reverse direction | a 180 at speed (the pivots once they are wired) |
| `turn.on_spot` | idle, yaw +90, +180, −45 | the turn shuffle and, later, turn-in-place 90/180 |
| `sprint.slide` | sprint → slide → crouch | slide start and end |
| `jump.landings` | jump from 0.5, 2, 4 m, standing and running | light, stumble, heavy, roll |
| `dodge.four` | dodge forward, back, left, right | roll and dashes, facing kept |
| `bench.sit` | walk → sit → idle 5 s → stand → walk | into and out of the seat |
| `swim.in_out` | walk into water → swim → tread → climb out | the wet blend both ways |

### Hits, falls, get-ups

| Flow | Steps | Edge cases |
|---|---|---|
| `hit.sides` | hit from front, back, left, right, light and hard | the clip by side and weight; the old file falls back to its one hit |
| `hit.moving` | walk → hit from the left → walk | upper body only, legs keep the gait |
| `hit.during_reload` | reload → hit at 0.8 s | which wins the arms; reload resumes or restarts |
| `down.front_back` | hard hit from the front, lie 3 s, get up; then from behind | death by push, carried fall, get-up by how the body lies |
| `down.while_getting_up` | down → get up → down again at 0.5 s | stale state; falls afresh from where it is (fixed once, keep it covered) |
| `down.moving` | run → hard hit | a death started at speed |
| `down.near_wall` | hard hit with a wall 1 m behind | the carried fall must not put the body through the wall (not handled yet) |
| `down.on_slope` | hard hit on a 20° slope | foot IK against a lying body |

### Crowd (baked NPCs)

| Flow | Steps | Edge cases |
|---|---|---|
| `crowd.stroll` | relaxed walk → stop → idle break → walk | the baked set, once it grows past six |
| `crowd.talk_pair` | two figures meet, face, take turns talking, part | pairing and facing; needs the UAL talking clips |
| `crowd.bench` | relaxed walk → sit from each of 8 directions | the bench entries |
| `crowd.avoid` | one walking at one stood | the stood one sidesteps off its line instead of being passed through; two walking at each other still pass through |

The baked crowd plays these from its bone texture (`people/acts.rs`), which
has no blend between two sequences: each is taken up at the frame that looks
most like the last one played. Until play drives them on a figure, the
chains `crowd.stop_turn_go`, `crowd.relaxed_turns`, `crowd.bench`,
`crowd.talk_pair`, `crowd.doings` and `crowd.avoid` cover the sequences it
joins. One stood in a walker's way steps aside with the GASP 0.6 m
sidesteps (`avoid_06_ll`/`rr`, `crowd::gives_way`). Benches
use the UAL chair set: the GASP `bench_into_*` carry their walk in on the
root, which the bake takes out.

### Melee and paired (#156 phase 4)

`paired.<move>` (20 flows, one per move of `combat::melee::MOVES`): a second
figure is put on its mark from the first, the move is made at 1 s, and both
are checked to the end, the other's faults told as `the other: ...`.

| Flow | Steps | Edge cases |
|---|---|---|
| `melee.combo` | 4-hit unarmed combo on a dummy | timing windows, hit react per blow (not built) |
| `paired.takedown_<stand,walk,run>_<f,b,l,r>` | the move, lie, get up | the two out of line by more than 20 cm while both are in their sequences; a pop in either; the one done to not lying down when let up, or not stood 1.5 s after its get-up |
| `paired.shove_<f,b,l,r>` | the same | the sample's victim goes on into the floor where its ragdoll took over: it is landed from where the pelvis is 0.3 m up |
| `paired.tackle_<f,b,l,r>` | the same | both go down, both get up |

How a pair is lined up: the bake (`fbx_to_glb.py`, names `takedown_*`,
`shove_*`, `tackle_*` ending `_a`/`_v`) keeps the root's travel and turn it
used to take out, sized to the character, and keys the root so the pelvis
stays over the origin; each frame's carrier (pelvis on the ground, the
root's turn, the pelvis's height) goes in the pack's json. In play the pair's
origin is placed from the one doing it; each figure is moved and turned by
its own carrier from there, so the two keep the sample's spacing. One that
goes down (every victim, and the tackler) plays its sequence as its death,
comes down over 0.45 s onto the first frame of the get-up that lies most as
it ends and is least turned from it (`getup_from_b`, `getup_from_f`, and the
getups pack's `getup_stand_l`/`_r`), and gets up from there.

## Chains and the shelf

Flows drive play's state. Two more runs cover the sequences play does not
drive yet, the packs' (`bake/anim_packs/`, baked by `bake/anim_pack.sh` into
`models/<cast>/packs/`, loaded beside the character's own file):

- **Chains** (`flows::chains`, `RENTEARTH_MUSEUM_FLOW=chains`): named lists of
  sequences played back to back, each crossed into the next over 0.25 s,
  checked all along. A join where the body jumps is a pop. Footwork
  (start, walk, stop; turns; the sprint), sitting on a bench and a chair,
  talking, serving at a counter, the ground (sit, lie, crawl), vaulting, a
  running jump, a slide, a wave, a fist combo, getting up into a walk.
- **The shelf** (`RENTEARTH_MUSEUM_FLOW=shelf`): every sequence in the file
  and its packs played once, alone, with the same checks and, by name, a
  death that does not lie down or a getting up (not a crouched one) that
  does not stand.

`moon run rentearth:game-flows -- chains|shelf` runs either; `shelf:a,b` tours only
those. The tour says a line per sequence and fails one still playing after 60 s.

## Order of work

1. ~~A flow runner in the museum, with the checks, and the headless switch.~~ `game/src/tools/flows.rs`; `moon run rentearth:game-flows` (`RENTEARTH_PREVIEW=1` for the preview bake), `moon run rentearth:game-flows-gate` for both. Built: no pop, lies down, stands up, numbers, stays put, hand on the gun, muzzle on aim, measured at all. Not built: whole weights.
2. ~~The hit, fall and get-up flows.~~
3. ~~The rifle flows.~~ The museum's figure wears `soldier_v1` for them and carries its rifle; "Armed" puts it on for plain playback too.
4. Each later phase of #156 adds its flows as it adds its clips.

## Found by the flows

- Fixed: as a get-up ended, the body was turned back for one frame and the death's pose flashed for one frame (two pops of 0.4 m).
- Fixed: going down again half up dropped the get-up's pose at once (a 0.26 m pop); it now fades under the new fall.
- Fixed (museum): leaving plain playback left a clip play only drives now and then at full weight, so a death blended half with it and never lay down.
- Fixed (museum): `animate` ran on the world's clock, which the museum stops, so every eased blend on the museum's figure was frozen; it now has a clock of its own (`OwnClock`).
- Fixed (museum): the shelf's first sequence, already chosen when the tour began, was never put up and looped for ever; the chains could do the same with one clip twice running.
- Preview bake of the paired pack with its carriers, 2026-11-28: the 14 flows and the 20 paired flows pass. The get-up a victim lands into is turned to lie as it does; the turn is under 30 degrees for most moves but 60 to 85 for the tackles, `takedown_stand_b`, `takedown_walk_l` and `takedown_walk_r`, where the body visibly twists as it comes down.
- Preview bake, 2026-11-27: the 14 flows, the 17 chains and the 446 sequences of the shelf pass. (The rifle flows after the first ran without a rifle then: see below.)
- Fixed: sighting while walking left left the muzzle up to 24 degrees off the aim. The aim over the gait is the back's and the arms' alone, so the back must bring the weapon round by all the gait turns the hips: 81 degrees walking left, 61 at a jog, 50 on the haunches, and the back was held to 57. It may now turn a quarter turn (`BROUGHT_ROUND`). The bake's `turned` is of the whole sequence, back and all, and is not what is off.
- Fixed: a model made anew kept `Worn.started` and its new player played nothing, so the figure stood in its bind pose for good; its gear still hung on the joints that had gone, and drawing the rifle panicked on its socket. It happens on a first run, with no crowd bake kept, where the character's scene is made a second time a few seconds in. Not looked into: why. The crowd's puppet asks for the same file by its scene's label as well as whole, which may load it twice.
- Fixed (museum): between two flows with a weapon the figure was undressed and dressed again, and the second flow began with the first's rifle, drew that, and ran on empty-handed. On a quiet machine every rifle flow after the first passed without a rifle; on a busy one some did not, and the strafe failed or passed by which.
- Fixed (museum): a flow waited for a second of frames under 50 ms before it began, which a busy machine may never give: a run of the 14 flows took eleven minutes, eight of them waiting. And a frame's pop was measured against the next frame's length, so a hitch read as a pop.
- 2026-12-03, committed bake: 12 flows pass and 4 wait on the bake (no `getup_from_b`, `getup_from_f`; its death is not carried either, and stood up from it the body jumps 2.11 m); every chain waits on the packs. Preview bake: the 16 flows and the 17 chains pass.
