# Design: RareIcon

The locked system. Every agent or tool that touches this site reads this first, and pages share it. Change it on purpose; the file is the rule.

## System
- Genre: editorial
- Shape of the first page: Feature Stack (landing) · app screen (login, profile, auth hand-off) · docs pages keep Starlight's layout on the tokens
- Theme: brand. The game's own: the Rareford faction's gold and hem blue, and the two faces the game renders in (Playfair Display, Lora)
- Axes: dark/high-contrast-serif/warm · posture: restrained. Gold only on the primary action, the focus ring, the active nav item and link hover underlines. Hem blue (`--color-field`) is one field band per page at most
- Modes: dark by default (the launcher is dark), parchment light, keyed to Starlight's `data-theme`; light re-derived in `tokens.css`, never inverted

## Tokens
`src/styles/tokens.css` is the source of truth; `src/styles/global.css` maps Starlight's `--sl-*` onto it, and aliases the old `--ri-*` names, so docs, search, icons and auth inherit. The roles (dark):
```css
:root {
  --color-paper: oklch(16% 0.018 266);  --color-paper-2: oklch(19.5% 0.02 266);  --color-paper-3: oklch(23% 0.022 266);
  --color-ink: oklch(93% 0.016 84);  --color-ink-2: oklch(84% 0.018 84);  --color-muted: oklch(72% 0.018 266);  --color-rule: oklch(31% 0.024 266);
  --color-accent: oklch(78% 0.12 84);  --color-accent-ink: oklch(17% 0.02 266);  --color-focus: oklch(81% 0.16 86);
  --color-field: oklch(42.6% 0.053 266);  --color-field-ink: oklch(95% 0.014 84);
  --font-display: var(--ri-font-display), Georgia, serif;  --font-body: var(--ri-font-body), Georgia, serif;
  --radius-card: 2px;  --radius-control: 2px;  --display-weight: 400;
}
```
`--ri-font-display` and `--ri-font-body` come from Astro's font provider (`astro.config.mjs`). Weights in use: 400 and 600, plus Lora italic 400 in running body only. The spacing scale, the type scale, the easings and the durations are the scaffold's and live in `tokens.css`. Never a literal colour or `font-family` outside `tokens.css`.

## Surfaces
- Lists, rows and tables open on a 1px `--color-ink-2` rule and part on `--color-rule` hairlines. No cards on the landing; a card only for something independently interactive (an icon tile, a provider button).
- Wells are `--color-paper-2`; a shadow only under something that floats (the nav menu, a dialog), and in dark mode elevation is lightness, not shadow.
- Game captures sit in `<figure>`s with a 1px `--color-rule` inset edge and a `figcaption` stating time and place from the frame itself. Never a drawn browser or device frame. They are 1x crops of 1600x900 frames from the browser build; never upscaled.

## Controls
- Primary: gold fill (`--color-accent`), `--color-accent-ink` text, 2px radius, 48px tall on marketing pages, 40px in app screens. One per screen.
- Secondary: transparent with a 1px `--color-ink-2` edge, ink text, same radius and height.
- Links: ink, underlined at 1px, offset 0.16em; hover moves the underline to gold. Labels, nav links and captions: Lora, a step smaller, sentence case, never tracked or uppercase.
- Every control has hover, focus-visible (2px `--color-focus` outline, instant), active, disabled (opacity 0.55, `cursor: not-allowed`, the native attribute).

## Type
- Display: Playfair Display 400, tracking -0.02em, line-height 1.05; h1 at `--text-display`, h2 at `--text-section`, h3 at `--text-title`. One weight and one colour per head, never an accented word.
- Body: Lora 400 at 16px or more, line-height 1.6, measure 65ch.

## Motion
- Character: still. Only state moves (hover, press, a menu). No reveal on the landing. Loaders (the auth spinner, skeletons) carry `.keep-motion`. Under reduced motion everything ends at once.

## Markup
- Static first. Astro prints every page, including empty, loading and error states. A React island never draws a page: it sets the scope's state, fills bound nodes and answers marked actions, through the herbmail pattern: `data-scope` marks the block, `data-when="key:value"` shows a part for a state, `data-bind` takes a value, `data-action` answers a click. An inline prepaint script applies remembered state before the island loads.
- Class prefix `ri-`. BEM-ish (`ri-block__part--state`), matching the rest of the tree.

## Variants
- App screens (`/auth/*`, `/auth/profile/`) sit inside Starlight's shell on `--color-paper`; forms on six or seven columns, inputs 48px.
- Docs keep Starlight's sidebar and table of contents; the tokens alone restyle them.

## Facts the site may state
Only what the game ships. The source is `src/data/facts.json`, which the game writes from its own code and tables and whose test (`apps/rareicon/game/src/facts.rs`) fails when the file is not equal to the build; pages read it through `src/lib/facts.ts` rather than typing a number or a list. It holds the five modes (names and notes as keys into `schemas/i18n/locales/en/game.rareicon.json` `front.*`, and which builds offer each), the tagline key, the Lobby's seats, War Sim's squads, bodies and generals per side, the professions and callings, the Steam apps (full and demo, their platforms) and the realm's banner colours. Browser play is at `/play/`. A fact not in that file is not the site's to state until the game writes it there. The old pitch (sci-fi, bullet-hell, Chip, DaemonCorps, hacking, Unreal, OWS) is retired; never restate it.

## Exports
`src/styles/tokens.css` in this project. Tailwind, DTCG or shadcn blocks are added here on request, per `export-formats.md`.

## Record
- 2026-11-19, full site redesign: "a pixel-art high-fantasy kingdom game: play in the browser or try the Steam demo"
- Fingerprint: feature-stack / counter hero / rows / statement band / type index / close band. Nav edge-aligned, footer a colophon block
- Signature: the browser build in Rareford at 10:55 on the first day of spring, at its own pixels
- Imagery: four live browser-build screenshots and the Steam key art; no stock photos
- Waived audit rules are noted at the top of `src/styles/global.css` and `auth.css`, each with its reason
