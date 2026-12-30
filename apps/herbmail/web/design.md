# Design: Herbmail

The locked system. Every agent or tool that touches this site reads this first, and pages share it. Change it on purpose; the file is the rule.

## System
- Genre: editorial
- Shape of the first page: Feature Stack (landing) · app screen (inbox, profile, auth hand-off)
- Theme: Ink (paper colourway)
- Axes: light/grotesk-sans/chromatic-teal · posture: restrained, teal only on In state and focus
- Modes: light and dark, keyed to Starlight's `data-theme`; dark re-derived in `tokens.css`, never inverted

## Tokens
`src/styles/tokens.css` is the source of truth; `src/styles/global.css` maps Starlight's `--sl-*` onto it so docs, search and the inbox inherit. The roles:
```css
:root {
  --color-paper: oklch(99.5% 0.003 100);  --color-paper-2: oklch(97% 0.004 100);  --color-paper-3: oklch(94% 0.006 100);
  --color-ink: oklch(16% 0 0);  --color-ink-2: oklch(28% 0 0);  --color-muted: oklch(44% 0 0);  --color-rule: oklch(89% 0.004 100);
  --color-accent: oklch(50% 0.095 188);  --color-accent-ink: oklch(99.5% 0.003 100);  --color-focus: oklch(50% 0.095 188);
  --font-display: "Epilogue", ui-sans-serif, system-ui, sans-serif;  --font-body: var(--font-display);  --font-outlier: "IBM Plex Mono", ui-monospace, monospace;
  --radius-card: 12px;  --radius-pill: 999px;  --rule-hair: 1px;  --shadow-card: 0 20px 40px oklch(20% 0 0 / 0.16);
}
```
The spacing scale, the type scale, the easings and the durations are the scaffold's and live in `tokens.css`.

## Surfaces
- Lists and tables open on a 1px ink rule and part on `--color-rule` hairlines.
- Wells are `--color-paper-2`; a shadow only under something that floats (menu, dialog).
- Tags carry state and nothing else: In is pale teal, Out/Replied and Via agent (sent with an API key) are outlines, Failed is an error outline.

## Controls
- Primary: ink fill, paper text · 10px radius · 48px on marketing pages, 40px in the app
- Secondary: `--color-paper-2` fill with a `--color-rule` edge · same radius and height
- Links: ink at 600, underlined, teal underline on hover

## Motion
- Character: still. Only state moves (hover, press, a tab). No reveal; under reduced motion everything ends at once.

## Variants
- App screens (`.hm-app`) hide Starlight's title band visually and the footer's large wordmark; the shell fills the screen.
- App markup is Astro's. A React island fills it through `src/lib/scope.tsx`: `data-scope` marks the block, `data-when="key:value"` shows a part for a state, `data-bind` takes a value, `data-action` and `data-pick` answer clicks. React draws only lists and transcripts.

## Exports
`src/styles/tokens.css` in this project. Tailwind, DTCG or shadcn blocks are added here on request, per `export-formats.md`.
