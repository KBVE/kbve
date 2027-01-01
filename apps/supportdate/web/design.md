# Design: SupportDate

The locked system. Every agent or tool that touches this site reads this first, and pages share it. Change it on purpose; the file is the rule.

## System

- Genre: playful. Theme: Hum (cut paper), light only.
- Audience: singles and couples; support mains; people living with illness, grief or recovery. One site for all of them, never three sections of users.
- Signature: the deck of date questions in the hero, which really draws (`src/components/QuestionDeck.astro`, cards in `src/lib/questions.ts`).

## Tokens

`src/styles/tokens.css` is the source of truth. No literal colour or font past it.

- Ground: cream paper with `--grain` and `--fibre`. Type: Chillax 500 and 600 only.
- Each accent has one job: pear (`--color-accent`) the primary action, blue links and focus, sugar blue the mat under the deck, ink the one dark band.

## Surfaces and controls

- Torn edges come from `src/lib/tear.ts`, seeded so a build repeats. Never a clean cut on a game picture or a band.
- Buttons are card stock with a 5px lower edge; one pear primary a page.
- Rows part on hairlines. No card inside a card. Round corners everywhere.
- The games keep their own dark look inside their frame; the page around them does not follow it.

## Motion

Only a press, a hover lift and the dealt question. All stop under reduced motion.

## What the site may say

- The arcade is open, free and needs no account.
- Dating is **not** open. Never imply that profiles, matches or members exist, and give no opening date.
- The whole site is 18 and over: `src/components/AgeGate.astro` asks before any page shows, and the answer stays in the browser (cookie `sd_adult`, localStorage as the spare). It is a question, not a check of age.
- One ad, LewdChat (`src/components/ChatAd.astro`), marked as an ad and shown only behind that question. Never beside the lines about illness, grief or recovery.
- Sign-in is the shared KBVE account (`/login/`, `/account/`). The arcade never asks for it.
- The site can be installed and opens offline: the front page, the arcade and its games if seen before, else `/offline/`. No other page is kept until it is on the list in `src/lib/sw.ts`.
- Dating is 18 and over, by a date of birth the member types in. Say that; never say ages are checked, verified or confirmed. The public KBVE profile never shows that someone dates here; block and report ship before matching.
- No member counts, testimonials or success rates.
- No betting game: blackjack stays on kbve.com.
- Health is mentioned plainly and never as a joke, a diagnosis or a promise to help.
