# Design: KBVE Jobs

The locked system for jobs.kbve.com. Every agent or tool that touches this site reads this first. Change it on purpose; the file is the rule.

## System
- Genre: product board (marketing hero over browsable lists)
- Theme: aurora gold dark base, quest-violet actions, loot-amber rewards
- Modes: dark only (`color-scheme: dark`)
- Posture: violet marks what you can do, amber marks what you earn, gold is ambient trim only

## Tokens
`src/styles/global.css` (`@theme`, Tailwind 4) is the source of truth; `src/lib/theme.ts` maps the same values onto `@kbve/astro/ui`'s shared primitives.
```css
@theme {
  --font-display: 'Space Grotesk', ui-sans-serif, system-ui, sans-serif;
  --color-quest-50..900: #f2effe … #3c217e;  /* 500 #7c4dff is the action colour */
  --color-gold-300..600: #dcc08a … #7a5a2e;  /* backdrop glow and panel hairlines */
  --color-loot-400: #fbbf24;  --color-loot-500: #f59e0b;  /* budgets, XP */
}
```
- Base `#121312`, gold glow top-right and quest-800 glow bottom-left, fixed.
- Text is Tailwind zinc: 100 body, 400 secondary, 500 faint. Body face is the system sans; Space Grotesk is headings and the wordmark, self-hosted through Astro fonts.

## Surfaces
- `.panel`: `rounded-xl`, `bg-zinc-900/40`, `backdrop-blur-sm`, 1px edge of gold-400 at 14%.
- Cards (gig, talent) are panels; a shadow only under something that floats (nav once scrolled, menus).

## Controls
- Primary: quest-500 fill, white text, `rounded-lg`, `px-4 py-2 text-sm font-semibold`, hover quest-400, `shadow-quest-900/40`
- Outline: zinc-700 edge, hover quest-500 edge and quest-200 text
- Ghost: zinc-300 text, hover zinc-800/60 fill
- Pills (nav log in, chips): `rounded-full`, same tones
- Links in copy: quest-300, hover quest-200

## Motion
- Character: quiet. Nav tightens and gains its backdrop on scroll; the login mascot floats.
- Page changes use Astro view transitions: cross-fade by default, `transition:name` from a card to its detail page.
- Under `prefers-reduced-motion` nothing animates.

## Pages and islands
- Markup is Astro and paints without JavaScript. React mounts only where the page changes after load: the nav's account slot, list results and filters, forms, the dashboard, sign-in.
- An island's first render matches the HTML it replaces at the same size, so mounting never shifts the page.
- A link is an `<a>`; the search box is a GET form to `/gigs`.

## Exports
`src/styles/global.css` in this project.
