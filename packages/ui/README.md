# @kbve/ui

Plain CSS that kbve.com and KBVE Desktop share. No framework, no build step.

- `tokens.css`: scales (space, radius, type, motion, z) as `--ui-*` custom properties.
- `themes/*.css`: the colour and font tokens, set under `[data-ui-theme='kbve' | 'dark' | 'light']`.
- `base.css`: focus, selection, reduced motion, scrollbars, overflow.
- `primitives.css`: `ui-btn`, `ui-control`, `ui-tabs`, `ui-meter`, `ui-chip`.

An app imports `@kbve/ui` (all of it) or the pieces it wants, sets `data-ui-theme` on
`<html>`, and maps its own names onto `--ui-*`; it never redefines a primitive.
Every theme defines every token in `themes/contract.txt`; `moon run ui:test` checks it.
