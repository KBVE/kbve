---
audited: 2026-12-15
status: proposed
issues: [174, 175, 266]
---

# RentEarth — the bounty board and the Quests tab

Mock-ups for #174, to be
approved before the screens are written. Design:
`apps/rentearth/web/astro/src/content/gdd/bounties.mdx`. Both screens are built
from the kit in `apps/rentearth/game/src/ui/kit/` and nothing else: `panel`,
`tabs`, `button`, `line`, `words`, `socket`, `List`/`list_bar`, the palette, and
`Windows` for where the board stands.

Sizes are laid-out pixels of the kit's 1280x720 window. At the kit's smallest
scale (0.75) a 960x540 window lays out as 1280x720, so whatever fits 1280x720
fits there.

## The bounty board

One window, `Windows::place("bounty-board", …)`, 760x520, home centred
(260, 100). Dragged by its title, as the bag is. Opened at the board in Cirrus,
the Shadowcraft facility (#266); never by a key.

```
+--------------------------------------------------------------------------+
| BOUNTY BOARD                                                         [x] |
| ==                                                                       |
| [   Posted   ][   Taken   ]                                              |
|                                                                          |
| +------------------------------+ | h0lybyte                              |
| |# Zero Hour          dead   | | | Last seen   (open: see 1 below)       |
| |  (a bounty)          either | | | Wanted      dead                      |
| |  (a bounty)          alive  |#| | Pays dead   25 silver, 250 xp          |
| |  (a bounty)          dead   |#| | Pays alive  —                          |
| |  (a bounty)          either | | |                                       |
| |  ...                        | | | A bounty is posted on h0lybyte. Lucky |
| +------------------------------+ | has picked something up on the        |
|                                  | perimeter.                            |
|  1 of 2 tracked                  |                                       |
|                                  |  [ ] matrix          [  Take  ]       |
+--------------------------------------------------------------------------+
```

Zero Hour is the one bounty row today; the other rows are placeholders for a
full list.

- **Left, 300 wide**: a `List` of 36 px rows, one per bounty, its title in
  `INK` and its term (dead / alive / either) in `FAINT` at the right. The
  picked row is marked with an `ACCENT` bar at its left (`put`), as the
  language picker marks the language. The wheel scrolls it; `list_bar` shows
  where.
- **Right**: the picked bounty. Its target's name as a `heading`; `line`s for
  last seen, wanted, pays dead and pays alive (`—` in `FAINT` where the term
  rules one out); the description as `words`, wrapped and cut to the room.
- **Foot**: a `socket` for the datamind matrix handed in, shown on the Taken
  tab only, and one `button`: **Take** on Posted, **Hand in** on Taken
  (`WARN` words while nothing in the bag can be handed in). Below the list, how
  many are tracked of how many Shadowcraft's level allows.
- **Posted / Taken** are `tabs`. Taken lists only the bounties in the
  `Journal` as accepted.

## The Quests tab

The menu's third tab, in place of the single `NO_QUESTS` line when there are
quests. One `List` across the tab, 64 px rows:

```
| [ Inventory ][ Equipment ][  Quests  ][ Settings ]          |
|                                                             |
|  Zero Hour                                 dead   [ Track ] |
|  Kill h0lybyte  0/1                                         |
|  ---------------------------------------------------------  |
|  The Quiet Perimeter                                        |
|  (its step's objectives and counts)                         |
```

- Title in `INK`; the step's objectives and how far each has got in `FAINT`,
  from `Journal::done`; the term at the right for a bounty.
- A **Track** `button` per row, lit `ACCENT` with `Tracked` on the ones
  tracked; at the Shadowcraft cap, Track on another row stays dim and says why
  in the tab's foot.
- Quests that are not bounties are listed the same, without a term or Track.

## The HUD marker

Not mocked here: an arrow held to the screen's edge pointing at the tracked
target, its distance under it, tagged `Hud` so the story hides it. Raw
`Val::Px`, as the drone's lost sign does.

## In the kit

| Piece | State |
| ----- | ----- |
| Drag and hit-test for any window (`pointer`, `Windows::take`, `follow`) | done (!847) |
| A button lit on hover (`button`: edge to `ACCENT`, glow) | done |
| Wrapped text cut to its room (`words`) | done |
| A scrolling list with its bar (`List`, `list_bar`) | done |
| Tracked bounties and the cap | #266 (Shadowcraft level) |

## Open

1. **Last seen**: the questdb row has no place for it. A field on the bounty
   row, or read from the target's npcdb row? (#175)
2. **The board in Cirrus**: an object, or the broker's stall? (#266)
3. **The cap**: the screen reads how many may be tracked from Shadowcraft;
   until it can, one.
4. **Names cut**: titles longer than the list's row are cut with
   `language::first`, as the hold's rows are.
