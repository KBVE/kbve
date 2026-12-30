# Design: kbve.com

The locked system. Every agent or tool that touches this site reads this first. Change it on purpose, in the same commit as the pages that follow it. `brand.json` holds the name and base colours.

So far this file covers the bento board in general and the `/mc/` database (`src/components/mcdb/`, `src/styles/mcdb.css`) in detail. Other sections keep their current look until they get a pass and a heading here.

## System
- Genre: modern-minimal, data-dense
- Surface: the flush bento board. Dark only in practice; everything derives from Starlight's `--sl-*` so the light theme still reads.
- Accent: `--sl-color-accent` / `--sl-color-accent-high` (cyan from `brand.json`). A section may swap it for its own tone (the item panel tints by category).

## Board
`src/styles/bento.css` owns the primitives; pages compose them and add only what they need.
- `.bento-section` > `.bento-frame` > `.bento-board`: a full-width band, a centred 80rem frame with hairline rails, and a grid whose 1px gaps are the seams.
- Cells are `.bento-card` on the board. On the board they lose radius, border and shadow: the seams are the only lines. Never round a board or float a card on it.
- `.bento-cell` pads and stacks a cell; `.bento-stat` is a value + uppercase caption (+ optional `__detail` line under a hairline); `.bento-cell-eyebrow` is the small uppercase label over a cell.
- Columns: `--cols-4` drops to 2 under 60rem and to 1 under 34rem. Spans that must follow: `mcdb-cell--half` (2), `--wide3` (3), `--full` (all), `--tall` (2 rows, desktop only).
- The page wrapper carries `.kbve-dashboard-page` so `global.css` widens the Starlight column to fit the frame.
- Dashboards add `src/components/dashboard/bentoDash.css` (`.bd`) on top. `/mc/` adds `src/styles/mcdb.css` (`.mcdb`).

## /mc/
Every page in `/mc/` is one `.mcdb` wrapper holding bento bands. The mdx under `docs/mc/` is generated and only passes frontmatter to a panel: change the panel or `mcdb.css`, never the mdx.

### Detail pages
- Header cell first, 2 columns by 2 rows on desktop: the texture or render in a 84px well (pixelated, never smoothed), an eyebrow linking back to the section index, the name as the page's only `h1#_top`, tone chips, the `minecraft:` ref in code, then the description.
- Stat cells beside it, each one number or short value and a caption. Values use tabular figures.
- Cross-links are cells of chips: items carry their 20px texture and `data-mc-tooltip`, so `MCTooltipMount` shows the hover card; enchants carry their tone.
- The market link is its own full-width interactive cell at the foot, with the data version on the right.

### Tone
One variable, `--mcdb-tone`, set by `data-tone` on any element inside `.mcdb` (or on the wrapper itself):

| tone | colour | used for |
| --- | --- | --- |
| `common` | `--sl-color-gray-2` | weight 10 |
| `uncommon` | `rgb(120 200 120)` | weight 5 |
| `rare` | `rgb(120 180 240)` | weight 2 |
| `very-rare` | `rgb(210 120 240)` | weight 1 |
| `treasure` | `rgb(240 190 70)` | treasure enchants |
| `curse` | `rgb(240 95 95)` | curses; wins over treasure |

On the wrapper it draws a 3px bar across the top of the header cell and tints the glow behind the icon, so rarity, treasure and curse read before the name does. `.mcdb-chip--tone` is the chip in that tone. Enchant rarity comes from weight (`enchantTier` in `mc-enchants.ts`): the records' `rarity` field is flat.

### Index and browser pages
- First band: a header cell (eyebrow back to `/mc/`, `h1`, lede) spanning three columns, and a stat cell whose value is the live count of shown entries.
- Filters are one full-width cell: search first, then selects, then Reset. Inputs are pill-shaped, hairline-edged, transparent.
- Entries are a nested board of tiles (`.mcdb-tiles`, auto-fill from 14rem): icon well, name, tone chips. The whole tile is the link. An empty result is its own full-width cell.

## Controls
- Pills: 999px radius, `--bento-hairline-strong` edge, no fill; hover lifts the edge, focus is a 2px accent outline offset 2px.
- Links inside cells are white or gray and change colour on hover; no underline except in prose.

## Motion
- Still. Hover changes colour or background; the market arrow nudges 3px. Under reduced motion nothing transitions.
