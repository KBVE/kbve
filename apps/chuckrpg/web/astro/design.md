# Design: ChuckRPG

The locked system for chuckrpg.com. Every agent or tool that touches this site reads this first. Change it on purpose, in the same commit as the pages that follow it.

## System

- Genre: game site in the dress of the game's own title screen: dark stone, firelight gold, parchment text.
- Pages: one splash (`index.mdx`, `ChuckHero`), then Starlight docs pages for guides, patch notes, downloads and the account.
- Mode: dark only. `src/styles/global.css` maps Starlight's `--sl-*` onto the `--ck-*` palette; there is no light variant.

## Tokens

`src/styles/global.css` is the source of truth; `brand.json` carries the name and base colours.

```css
--ck-stone: #1a1a1f;      /* page */        --ck-iron: #2a2a2e;     /* raised surface */
--ck-firelight: #d4a44c;  /* accent */      --ck-firelight-bright: #e8c06a;  --ck-firelight-dim: #b8893d;
--ck-parchment: #e8dcc8;  /* headings, strong text */  body text is --sl-color-gray-2 (#9e9480)
--ck-leather: #3d2e1e;  --ck-forest: #1b3a2a;  --ck-blood: #8b2020;
```

- Display: Cinzel (headings, buttons, labels, uppercase with wide tracking). Body: Lora. Both from Google Fonts in `astro.config.mjs`.
- The game's title screen uses the same gold (`#e6bd68` → `#c08f35` button) on `#0f0e0c`/`#1a1816`; keep the two reading as one product.

## Controls

- Primary (`.ck-btn--primary`): parchment fill, stone text, a firelight sweep on hover · 2px radius.
- Ghost (`.ck-btn--ghost`): firelight outline and text on transparent.
- Links: firelight, brighter on hover. Focus: a 2px firelight ring.
- Key names in guides are `<kbd>`; tables carry key → action, nothing decorative.

## Motion

- The hero has its looping video, a scroll cue and the button sweep. Docs pages are still. Under reduced motion everything ends at once.

## Facts the site may state

- ChuckRPG plays in the browser at `/play/`: a first-person RPG in three.js on WebGL2; what players walk by is Rust compiled to WebAssembly, the same code the zone server runs.
- Online play needs a KBVE sign-in; offline play needs nothing and runs entirely in the browser.
- It has dungeons, a valley and a village; the valley is what players share. State only what the current release has; anything landing later is marked as such.
- Not Unreal Engine, not OWS: those were an earlier version of the project and are not to be claimed.
