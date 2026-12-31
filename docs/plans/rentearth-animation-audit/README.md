---
audited: 2026-12-04
status: draft
---

# rentearth: animation pack audit

The bulk import put some 1,400 clips into two dozen packs, more than anyone
will look through. `apps/rentearth/bake/pack_audit.py` reads each baked
`<pack>.glb` and the `<pack>.json` beside it and names the clips that look
broken, with the number it measured and the limit it holds it to. It changes
nothing: fixing is a rebake or a list edit, done by hand.

```bash
moon run rentearth:pack-audit -- --out report.md --json report.json
moon run rentearth:pack-audit-test
```

The run below is of the preview packs as rebaked on 2026-12-04, after the
bake faults the first run found were fixed; run it again after any bake.
`--lists` points at the `name=source` lists when they are not the committed
ones; `--strict` exits 1 on any finding.

## What it checks

| Defect | Flagged when |
|---|---|
| `missing`, `unmeasured` | a clip is in the list or the `.json` and not the `.glb`, or the other way |
| `short`, `long` | 0.05 s or less (the museum's "hardly any length"), under 4 frames played, or over 60 s |
| `outruns` | the bake's start and length run 0.05 s past the file's last key: measured at one frame rate, written at another |
| `duplicate`, `same_source` | two clips of one length keep hands, feet and head within 2 mm of each other, or two names name one source |
| `not_numbers`, `quaternion`, `scale` | any channel of any bone is NaN, off unit length, or scaled off 1 |
| `unkeyed`, `unposed` | a body bone has no rotation track, or a limb sits at its rest pose all through |
| `rest_pose` | the first or last frame is the rest A-pose or a T-pose |
| `pop` | a joint leaps 0.3 m in one frame (0.15 m on the last), four times the frames beside it, or one frame is 0.15 m out of place |
| `loop` | a plain cycle ends over 0.05 m and 1.5 of its largest step off where it began |
| `low`, `high`, `wide` | a standing cycle's pelvis is under 0.82 or over 1.10 of its rest height, or its feet over 0.55 m apart |
| `sunk`, `floating` | standing, a foot is 0.06 m under the ground for 3 frames in 10, or none comes within 0.08 m of it |
| `hangs` | no joint ever comes within 0.4 m of the ground, in a clip not named for the air |
| `strays`, `off_place` | the pelvis ends over 0.6 m off the figure's place (the museum's BODY LEAVES ITS PLACE), having begun on it or already off; not of a `@placed` pack, whose clips keep their place from a shared origin |
| `wanders` | a cycle's pelvis goes over 0.25 m off where it began |
| `no_stride`, `no_speed`, `slides`, `wrong_way` | a gait's feet do not step, step while the bake gives no speed, go 30% off the bake's speed, or go 30 degrees off the way it is named |
| `ends_standing`, `not_stood`, `death_unmeasured` | the museum's own: a death ending over 0.5 m up, a get-up ending under 0.8 m, a death with no fall measured |
| `thrown`, `cut_off` | a death whose lowest joint is 0.35 m off the ground at some frame, or that is still going 2 m/s at its last |
| `knock_runs` | a knock whose feet walk as a gait's do |

Each limit was set against the 102 clips of the committed
`models/rentearth-technician/character.glb`. Run over that file the audit
flags one, `rifle_death`, for the two things the museum already says of it.

The feet are read by `bake/gait.py`, which the bake shares: a foot is planted
while it is the lower of the two and goes back at a steady velocity, and the
speed is what the planted feet cover. Against the 91 gaits whose source
carries their travel it is within 8% of that travel, 4.5% in nine of ten. It
does not go by the foot's height, so a gait posed on a slope reads the same.

## The bake faults the first run found

The first run flagged 208 of 1,375 clips. Most were not bad clips but eight
faults, six in `bake/fbx_to_glb.py` and two in the audit, each fixed at its cause; the old previews
under the audit as it now stands flag 289, the rebaked ones 45.

| Fault | Cause | Fix | Flags |
|---|---|---|---|
| Gaits baked with speed 0 | Paragon's and the UAL's gaits are made on the spot: the root never moves, and the root's travel was the only measure of speed | where the root never moves, the speed is what the planted feet cover (`gait.py`), unless the hips turn, the feet stand or they step back again | `no_speed` 108 → 0; 145 clips gained a speed |
| `pistol_moves` snaps to its first pose | the pistol set's FBX carry one frame more than the rifle set's, the loop's wrap frame, root and all | a last frame that leaps back to the first is taken off before anything is measured | `pop` 47 → 0; the root's travel is read again, so 56 clips have their speed and 6 landings start where they come down |
| Lyra's landings cut to 0.1 s | they come down only on their last frame, and a landing is started from where it comes down | a landing that comes down in its last two frames is played whole | `short` 3 → 0 |
| No hand support on pistols | `support` and `swung` were measured only for names beginning `rifle_` | measured for any clip with `rifle`, `pistol` or `shotgun` in its name, against where its own set first has the hand | 374 clips measured that had none |
| Clips metres off the figure | the root was held at its key nearest the origin, which for a root that is never near it is metres away | a root never within 0.25 m of the origin, or still beside it without standing the body over it, is held at the origin | `off_place` 11 → 0 |
| Paired victims flagged | they keep their place from the attacker's origin on purpose | `paired.txt` says `@placed`; the bake writes each clip's `placed` and the audit leaves such a clip's place alone | `off_place` and `strays` 13 → 0 |
| Clips a fifth fast | Blender's import sets the scene's frame rate from each FBX: a 25 fps source was measured at 25 and written at 30 | each import's keys are moved to the file's rate | `outruns` 91 → 0 |
| Duplicates missed | two clips were alike only if every rotation rounded the same | alike within 2 mm at eight frames | 2 → 8 found |

The frame-rate fault reached further than 25 fps: `melee` has sources at 60
and 120, `paragon_acts` at 24 and 120, which played at a half and a quarter
of their speed with only the first part of them seen.

Re-seating also moved 22 clips the first run had passed, `catch_*` in
`neutral_more` and `relaxed_moves`, which hung 1.1 to 3.0 m over the figure.

## Sources to drop or redo

What is still flagged is in the sources, and is a list edit:

- `hits`, judged bad by eye and now flagged: `death_countess` (ends 1.5 m up),
  `death_2_belica`, `death_b_kwang`, `death_f_serath`, `death_f_sparrow`,
  `death_kallari` (thrown into the air), `death_b_dekker`, `death_b_sparrow`,
  `death_b_twinblast`, `death_f_dekker`, `death_f_sparrow`,
  `death_f_twinblast` (end still falling), `knock_b_murdock`,
  `knock_f_murdock` (a run on the spot), `knock_b_sparrow` (sat in the air).
- `pistol_moves`: `gasp_pistol_stand_idle_break_5` is `_4` again, as the rifle
  set's was; `rifle_moves` has dropped its own.
- `neutral_more` and `relaxed_moves` share `catch_vault_high`, `_med` and `_low`.
- `paragon_acts`: the 17 `bound_*` are one held pose of three frames, and
  `jump_land_drongo` two poses; `recall_kallari` walks 0.8 m off.
- `paragon_gaits`: `idle_relaxed_sparrow` wanders 0.36 m, `idle_revenant`
  stands 0.61 m wide.
- `hits/stun_loop_serath` closes 6 cm short; `paired/takedown_run_l_a` is a
  kick that covers 1.1 m in a frame and may be meant.

## What was looked at

Frames of 33 clips were rendered on the character in Blender and read by eye
in the first run; everything else it said was computed only.

- Of 15 clips the first pass flagged, 9 were plainly wrong as said, 1 is a
  kick that covers 1.1 m in a frame and may be meant (`paired/takedown_run_l_a`),
  1 is a 6 cm loop seam too small to see at that size (`hits/stun_loop_serath`),
  and 4 were not defects. Those 4 changed the rules: a hit or a strike that
  snaps 0.25 m mid-clip is the motion, and feet are judged only on a standing
  figure. None of the 4 is flagged now.
- Of 18 clips it had passed, 17 looked right. The 18th, `lyra/bench_talk_l`,
  sat 1.6 m from the figure's place, which is how `off_place` came to be.

For the fixes, strips of frames were rendered before and after:

- `pistol_moves/gasp_pistol_run_stop`: its last frame was a running pose, and
  is now the stand the three before it hold.
- `paragon_gaits/jog_aurora`, carried ahead at its new 4.5 m/s: the foot it
  lands on keeps its place on the ground through the stance, as near as six
  frames at that size show.
- `lyra_more/lyra_rifle_jump_fall_land`: two frames 2.3 m off the figure, now
  twelve at its place, coming down to a stand.
- `pistol/lyra_pistol_jump_fall_loop`, `lyra/bench_talk_l`,
  `curves/walk_arc_wide_l`, `neutral_more/catch_hurdle_low_run`: each stood or
  hung metres from the origin's post and is now at it. The bench clips sit
  within 6 cm of where the committed `sit` does.
- `pistol/lyra_pistol_reload`: the left hand leaves the pistol where `support`
  falls to 0 and is back on it where it returns to 1.
- `hits/death_b_twinblast`, `death_f_twinblast`: retimed, they still end with
  limbs in the air: the source stops there.

Not looked at: the hand on the weapon in the other 370 clips, and the speed
of any gait but `jog_aurora`; those are the numbers below only.

## What it does not check

- Which way anything but a plain gait travels: the bake keeps a clip's speed
  and drops its direction, so the way is read off the planted feet, and only
  where they plant in a cycle.
- Fingers, face and corrective bones, beyond their numbers being numbers.
- Anything that needs the mesh or the game: limbs through the body, the hand
  on the weapon, the muzzle on aim, how one clip joins the next. The museum's
  flows are for those.
- Feet under or over the ground when kneeling, sitting or lying, or on a slope.
- Stance in one-shots: a hero's hit or emote is not judged wide or low.
- Near duplicates: the same motion retimed or mirrored.
- Speed across a loop's seam; only where the pose is.
- A file that holds more than the bake's length says: trimmed starts and held
  ends are meant, so a source slowed fourfold was not told from them.

## What the fixes left

- A root that comes within 0.25 m of the origin is still held at its nearest
  key, not at the origin: arcs, pivots and vaults sit up to 0.19 m off.
- `swung` reads the muzzle along the weapon bone's -X, which is the Game
  Animation Sample's; Lyra's bone points the other way, so its `swung` is
  near 180. `turned`, the difference the game reads, is not touched by it.
- Clips that are not gaits but walk on the spot now carry a speed too, as
  those with a moving root always did: `melee/fists_3`, `knife_b`, `knife_c`,
  `blade_a`, `crowd/carry_walk`, `ual_more/crawl_up`, Paragon's `jog_start_*`
  and `jog_stop_*`, `hits/death_2_kallari`. The game reads speed only of the
  gaits it plays. Those that turn, stand or step back lose it at the next bake.

## The run of 2026-12-04

1374 clips in 22 packs; 45 flagged. Made by `apps/rentearth/bake/pack_audit.py`: computed from the baked files, not looked at.

| Defect | Clips |
|---|---|
| short | 18 |
| duplicate | 8 |
| thrown | 6 |
| cut_off | 6 |
| knock_runs | 2 |
| ends_standing | 1 |
| hangs | 1 |
| loop | 1 |
| pop | 1 |
| strays | 1 |
| wanders | 1 |
| wide | 1 |

### Worst 30 clips

| Clip | Defects |
|---|---|
| paragon_acts/bound_aurora | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_belica | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_countess | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_dekker | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_drongo | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_gideon | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_kallari | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_kwang | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_murdock | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_phase | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_revenant | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_serath | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_sparrow | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_twinblast | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_wraith | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_yin | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/bound_zinx | hardly any length: 0.1 s, 2 of 2 frames played |
| paragon_acts/jump_land_drongo | hardly any length: 0.1 s, 3 of 3 frames played |
| hits/death_f_sparrow | a death that leaves the ground, no joint under 1.009 m; a death still going 9.5 m/s at its last frame |
| hits/death_countess | a death that ends with the pelvis 1.489 m up; a death that leaves the ground, no joint under 0.568 m |
| paired/takedown_run_l_a | a joint leaps 1.114 m in one frame at 1.0 s, 5.1x the frames beside it |
| hits/death_f_serath | a death that leaves the ground, no joint under 1.049 m |
| hits/death_b_sparrow | a death still going 7.25 m/s at its last frame |
| hits/death_kallari | a death that leaves the ground, no joint under 0.634 m |
| hits/death_b_twinblast | a death still going 6.53 m/s at its last frame |
| hits/knock_b_murdock | a knock whose feet run on the spot at 4.532 m/s |
| hits/knock_f_murdock | a knock whose feet run on the spot at 3.51 m/s |
| hits/death_b_dekker | a death still going 5.54 m/s at its last frame |
| hits/death_b_kwang | a death that leaves the ground, no joint under 0.482 m |
| hits/knock_b_sparrow | hangs in the air, no joint ever under 0.525 m |

### Packs

| Pack | Clips | Flagged |
|---|---|---|
| paragon_acts | 136 | 19 |
| hits | 99 | 15 |
| paired | 40 | 1 |
| neutral_more | 74 | 3 |
| relaxed_moves | 78 | 3 |
| pistol_moves | 81 | 2 |
| paragon_gaits | 159 | 2 |
| crouch_sprint | 15 | 0 |
| crowd | 29 | 0 |
| curves | 30 | 0 |
| emotes | 53 | 0 |
| footwork | 50 | 0 |
| getups | 16 | 0 |
| jumps_slides | 26 | 0 |
| lyra | 27 | 0 |
| lyra_feminine | 111 | 0 |
| lyra_more | 120 | 0 |
| melee | 23 | 0 |
| pistol | 78 | 0 |
| rifle_moves | 80 | 0 |
| traversal | 11 | 0 |
| ual_more | 38 | 0 |

#### paragon_acts


| Clip | Defect | Measured | Limit | What |
|---|---|---|---|---|
| bound_aurora | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_belica | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_countess | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_dekker | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_drongo | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_gideon | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_kallari | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_kwang | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_murdock | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_phase | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_revenant | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_serath | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_sparrow | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_twinblast | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_wraith | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_yin | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| bound_zinx | short | 0.1 | 0.05 | hardly any length: 0.1 s, 2 of 2 frames played |
| jump_land_drongo | short | 0.1 | 0.05 | hardly any length: 0.1 s, 3 of 3 frames played |
| recall_kallari | strays | 0.807 | 0.6 | begins 0.049 m and ends 0.807 m off the figure's place |

#### hits


| Clip | Defect | Measured | Limit | What |
|---|---|---|---|---|
| death_f_sparrow | thrown | 1.009 | 0.35 | a death that leaves the ground, no joint under 1.009 m |
| death_f_sparrow | cut_off | 9.5 | 2.0 | a death still going 9.5 m/s at its last frame |
| death_countess | ends_standing | 1.489 | 0.5 | a death that ends with the pelvis 1.489 m up |
| death_countess | thrown | 0.568 | 0.35 | a death that leaves the ground, no joint under 0.568 m |
| death_f_serath | thrown | 1.049 | 0.35 | a death that leaves the ground, no joint under 1.049 m |
| death_b_sparrow | cut_off | 7.25 | 2.0 | a death still going 7.25 m/s at its last frame |
| death_kallari | thrown | 0.634 | 0.35 | a death that leaves the ground, no joint under 0.634 m |
| death_b_twinblast | cut_off | 6.53 | 2.0 | a death still going 6.53 m/s at its last frame |
| knock_b_murdock | knock_runs | 4.532 | 0.0 | a knock whose feet run on the spot at 4.532 m/s |
| knock_f_murdock | knock_runs | 3.51 | 0.0 | a knock whose feet run on the spot at 3.51 m/s |
| death_b_dekker | cut_off | 5.54 | 2.0 | a death still going 5.54 m/s at its last frame |
| death_b_kwang | thrown | 0.482 | 0.35 | a death that leaves the ground, no joint under 0.482 m |
| knock_b_sparrow | hangs | 0.525 | 0.4 | hangs in the air, no joint ever under 0.525 m |
| stun_loop_serath | loop | 0.062 | 0.05 | does not loop: its end is 0.062 m off its start, its largest step 0.023 m |
| death_2_belica | thrown | 0.411 | 0.35 | a death that leaves the ground, no joint under 0.411 m |
| death_f_dekker | cut_off | 3.68 | 2.0 | a death still going 3.68 m/s at its last frame |
| death_f_twinblast | cut_off | 3.15 | 2.0 | a death still going 3.15 m/s at its last frame |

#### paired


| Clip | Defect | Measured | Limit | What |
|---|---|---|---|---|
| takedown_run_l_a | pop | 1.114 | 0.3 | a joint leaps 1.114 m in one frame at 1.0 s, 5.1x the frames beside it |

#### neutral_more


| Clip | Defect | Measured | Limit | What |
|---|---|---|---|---|
| catch_vault_high | duplicate |  |  | moves exactly as relaxed_moves/relaxed_catch_vault_high |
| catch_vault_low | duplicate |  |  | moves exactly as relaxed_moves/relaxed_catch_vault_low |
| catch_vault_med | duplicate |  |  | moves exactly as relaxed_moves/relaxed_catch_vault_med |

#### relaxed_moves


| Clip | Defect | Measured | Limit | What |
|---|---|---|---|---|
| relaxed_catch_vault_high | duplicate |  |  | moves exactly as neutral_more/catch_vault_high |
| relaxed_catch_vault_low | duplicate |  |  | moves exactly as neutral_more/catch_vault_low |
| relaxed_catch_vault_med | duplicate |  |  | moves exactly as neutral_more/catch_vault_med |

#### pistol_moves


| Clip | Defect | Measured | Limit | What |
|---|---|---|---|---|
| gasp_pistol_stand_idle_break_4 | duplicate |  |  | moves exactly as pistol_moves/gasp_pistol_stand_idle_break_5 |
| gasp_pistol_stand_idle_break_5 | duplicate |  |  | moves exactly as pistol_moves/gasp_pistol_stand_idle_break_4 |

#### paragon_gaits


| Clip | Defect | Measured | Limit | What |
|---|---|---|---|---|
| idle_relaxed_sparrow | wanders | 0.364 | 0.25 | in place, yet the pelvis goes 0.364 m off where it began |
| idle_revenant | wide | 0.609 | 0.55 | feet 0.609 m apart across the body |

#### crowd

- at rest in most of the pack's clips: neck_02

#### ual_more

- at rest in most of the pack's clips: neck_02
