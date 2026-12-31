---
audited: 2026-11-26
status: partial
issues: [138]
---

# Hybrid islands — the rest of discord.sh

Tracked in #138.

Which discord.sh pages still paint late or shift, and the one-MR work list that
fixes them under the hybrid rule (HTML is the page, React is a thin layer,
reserve the space, least eager directive, no behaviour lost). Same shape as
`docs/plans/hybrid-islands/README.md`, which covers kbve.com.

Scope: `apps/discordsh/web` (moon id `discordsh`) and the Rust server
`apps/discordsh/web/server`. Done or in flight, so **not** in the list below:

- `/s/{key}` listing: MR !297. Already server-written HTML plus slots
  (`server/src/page.rs`, `listing.rs`); `s/index.astro:20-22` is `client:idle`
  and `client:visible`.
- `/v/{key}` vote: MR !289.
- Nav auth slot: MR !287. `lib/navAuth.ts` and `NavBar.astro:30,84,111` are the
  vanilla replacement for the old `client:only` navbar.
- Home grid skeleton: MR !288 (the home `AstroServerGrid`, `index.astro:171`).

This checkout does not contain !287–!289/!297 in full, so facts about those
files are as of `main` here. Re-read them before starting an item that touches
them (items 1 and 2).

## 1. Where things stand

Cost key, as in the kbve plan: **high** = above the fold and the whole body is
a `client:only` island, or a server skeleton is removed and replaced;
**medium** = part of the body pops in, or eager JS with no shift; **low** =
sized slot, below the fold, invisible, or already hybrid.

### 1.1 Every directive site in `src/`

`rg 'client:(only|load|idle|visible)' apps/discordsh/web/src` finds all of
these. Nothing in `src/` uses `client:load`, and no `.mdx` page has a directive
of its own.

| Page | Island (file:line) | Dir. | Renders | Could be HTML | Interactive | Cost |
|---|---|---|---|---|---|---|
| every page with `runtime` on (`/`, `/bots/`, `/servers/`, `/chat/`, `/guides/*`, Starlight docs) | `DroidProvider` `layouts/Layout.astro:82` | only | nothing: boots three workers, loads `/i18n/db.json` and `/data/servers.json` | n/a | none visible | medium (JS on the critical path, no shift) |
| same | `OverlayShell` `Layout.astro:88` (`overlay/OverlayShell.tsx`) | only | `ToastContainer`, `ModalOverlay`, `TooltipOverlay` | n/a | toasts | low (no paint; JS cost) |
| `/`, `/bots/`, `/servers/`, `/c/{id}/` | `ReactServerGrid` `servers/AstroServerGrid.astro:26` | only | search, sort, category/tag chips, cards, paging, NSFW gate | The first page of cards, as the Rust server does for `/c/` | filters, paging, vote, favorite | **high** (the whole directory; a loader of `min-height: 20rem` is swapped for the grid, `AstroServerGrid.astro:41-51`) |
| `/dashboard/` | `ReactDashboard` `pages/dashboard/index.astro:28` | only | `Loading your servers…` then a list or a sign-in panel (`ReactDashboard.tsx:247-306`) | Header is HTML already; the signed-out panel and the frame are | edit, verify, vanity, retry | **high** (every state is a different height under a fixed header) |
| `/staff/` | `ReactStaff` `pages/staff/index.astro:24` | only | `Loading…` then queue (`ReactStaff.tsx:210`) | Frame and empty/refused text | approve, reject, notes | medium (staff only, no crawler) |
| `/servers/submit/` | `ReactSubmitForm` `pages/servers/submit/index.astro:20` | only | `Checking sign-in…` (`ReactSubmitForm.tsx:249`), then form or sign-in step | The form is static markup plus a live card preview | invite check, hCaptcha, submit, verify | **high** (the whole page body after the header) |
| `/bots/submit/` | `ReactBotForm` `pages/bots/submit/index.astro:22` | only | same pattern (`ReactBotForm.tsx:107`) | Same | bot id lookup, submit | **high** (body is a bordered card that starts empty, `.bs-form`) |
| `/servers/` (Starlight docs page) | `AstroServerGrid` `content/docs/servers/index.mdx:15` | only | the grid, inside the `Askama` frame | as above | as above | **high** |
| `/c/{id}/` | `AstroServerGrid` `pages/c/[category].astro:44` | only | the grid; the Rust server writes `[data-category-ssr]` above it (`server/src/category.rs:1-6`, `seo.rs:198`) | Yes; already partly | as above | medium (crawlers get the list; users see list, then loader state, then grid, because the grid "removes" the SSR copy per the comment at `[category].astro:36`) |
| — | `ReactServerCard client:visible` `servers/AstroServerCard.astro:13` | visible | one card | n/a | — | low: **no importer** (`rg AstroServerCard` finds only itself) |

### 1.2 Pages with no island, or with vanilla scripts

These already follow the rule or cannot shift. Listed so nobody re-audits them.

| Page | How it works | Cost |
|---|---|---|
| `/` hero, steps, bot cards, category links | Static Astro (`index.astro`). | low |
| `/` top-servers board, featured rail, tags | Vanilla `<script>` (`index.astro:208-381`). Board has five `.board-skel` rows at final size (`:100-108`, `:493-500`), so it replaces in place. **Featured rail and tag nav are `hidden` and unhide when data arrives** (`:114,119`, set at `:331,358`), pushing the directory down. `[data-board-count]` also unhides under the hero CTA (`:97`, `:272-274`). | **medium** (three shifts, all above the directory) |
| `/profile/` | Vanilla script, five `[data-pf]` panels, one visible at a time (`profile/index.astro:11-340`). Loading panel is two shimmer bars (~3rem) and the result is a 20rem+ card plus wallet plus activity. React only for the claim form, dynamic import (`:60-86`). | **high** (shift on every signed-in load; the content is per-user so only the frame can be reserved) |
| `/auth/callback/`, `/auth/logout/` | Bare full-page HTML with a spinner and message in the markup, behaviour in a script (`auth/callback.astro:55-66`, `logout.astro`). No React. Own duplicated CSS. | low |
| `/auth/` | `Redirect` to `/` | low |
| `/settings/`, `/discord/` | `ComingSoon.astro` stubs, `runtime={false}`. | low |
| `/404` | Static, one tiny script fills the path (`404.astro:66-69`). | low |
| `/chat/` | Starlight splash with `AstroChatRoom` (vanilla TS from `@kbve/astro`), `100dvh` box (`chat.astro:36-42`). | low |
| `/guides/getting-started/`, `/servers/webhooks/` | Starlight MDX, no islands. Header/footer overrides `starlight/Footer.astro`, `ThemeSelect.astro`, `MobileMenuToggle.astro` are Astro only. | low |
| Header, footer | `Header.astro` → `NavBar.astro` + `NavDrawer.astro`; footer uses `SocialTooltip.astro`. No directives. | low |

### 1.3 The Rust server

`apps/discordsh/web/server/src`. It serves the Astro build and writes into a few
shells at request time. That is the only place request-time HTML exists.

- `http.rs:48-100` builds the router; `static_site.rs:110` serves the build
  directory with a 404 fallback.
- `listing.rs`: `/s/{key}` and `/v/{key}` shells (`:52`, `:86`, `:118`), filled by
  `page.rs::listing` (`:333`). Env `BALLOT_URL` gates it.
- `category.rs`: `/c/{id}/` fills `data-category-ssr` with a ranked list
  (`:74`, `fill` `:129`), cached five minutes per category (`:99`). **Not** the
  same markup the React grid renders (`seo.rs:198 category_list` is a plain
  list). That is why the grid cannot simply adopt it.
- `seo.rs`, `sitemap.rs`, `vanity.rs`: head data, sitemap, rented names. No page
  body.
- **No other route writes a body.** `/`, `/bots/`, `/servers/`, `/dashboard/`,
  `/staff/`, submit forms and `/profile/` are static files. `/` and `/bots/`
  and `/servers/` have a server-side list available (ballot's public
  directory, already fetched in `category.rs` and `sitemap.rs`) but do not use
  it.
- Per-user data (dashboard, staff, profile, submit sign-in state) cannot be
  server-written: the server holds no session. For those pages the rule is
  "static frame, reserved slots", not "server HTML".

### 1.4 Shared causes (one fix pays on several pages)

1. **Auth state starts as `loading`.** `ReactDashboard.tsx:234`,
   `ReactStaff.tsx:194`, `ReactSubmitForm.tsx:42`, `ReactBotForm.tsx:88` each call
   `authBridge.getSession()` in an effect and render a different-height
   placeholder first. `navAuth.ts` (!287) already reads the session without
   React and publishes a tone on the nav slot. These four pages could read the
   same signal. Inferred: I did not read `navAuth.ts` past its header comment
   and `armNavAuth` (`:87`).
2. **`AstroServerGrid` is the one shared big island** (four routes). The
   in-flight !288 touches it for the home page only. Whether its skeleton is
   in the shared component or the page decides item 1's size. Re-read first.
3. **`DroidProvider` + `OverlayShell` boot on the directory pages for no
   visible reason.** `toast.ts:19` says discord.sh's toasts are independent of
   `@kbve/droid`, and `toaster.ts` renders its own region. What still needs the
   provider is unproven (inferred; `rg 'useDroid|droid'` in `src/` finds only
   `lib/workers.ts`, `chat-host.ts`, `navAuth.ts`, `toast.ts` comments, and
   `serverService.ts` for `servers.json`).
4. Dashboard/staff CSS is already shared (`dashboard/dashboard.css`), so a
   static frame is cheap to build once.

## 2. Options

**A. Do nothing past the in-flight MRs.** Free. Leaves `/servers/submit/`,
`/bots/submit/`, `/dashboard/` and the directory pages with whole-body
`client:only` and a visible shift. Rejected: those are the pages the owner
points at.

**B. Wrap every island in a sized slot, change nothing else.** Smallest diff:
`min-height` per state and `aspect-ratio` on cards. Fixes most shift. Does not
fix late paint (the page is still empty until React mounts) and keeps a
`client:only` for markup that is plain HTML. Right for per-user pages
(dashboard, staff, profile) where the content cannot exist before the session
does.

**C. Full hybrid per the rule.** Write the form markup, headings and the
signed-out panel in `.astro`; React or a script enhances them. For the
directory, write the first page of cards from the Rust server (as `category.rs`
does) and hydrate over the same markup. Fixes shift and paint, and gives
crawlers the list on `/`, `/bots/` and `/servers/`. Cost: markup duplicated in
Rust and React (`page.rs` already does this for the listing and has tests that
pin the stand-ins), and a server dependency on ballot for pages that today are
static files.

**Recommendation: B for per-user pages, C for the forms and the directory,
in that order of value.** Concretely: the forms (items 2, 3) are static markup
in disguise and gain the most for the least risk. The directory (item 1) is the
biggest visible win but needs a decision on server-written cards (open question
1); until then ship the sized skeleton from !288 on all four routes. Dashboard,
staff and profile get frames and reserved heights only (item 5, 6), since no
server HTML is possible there.

## 3. Work list

Order is by payoff over risk. One MR per item, one agent each.

### Proof harness (applies to every item, built in item 0)

Every item is proven by the same probe: **layout-shift entries without recent
input, five loads, desktop and 390x844.** In Playwright:

```ts
// apps/discordsh/web/e2e/cls.spec.ts (item 0)
import { test, expect } from '@playwright/test';

const VIEWPORTS = [
	{ name: 'desktop', width: 1280, height: 800 },
	{ name: 'mobile', width: 390, height: 844 },
];

async function cls(page, path: string): Promise<number> {
	await page.addInitScript(() => {
		(window as any).__cls = 0;
		new PerformanceObserver((list) => {
			for (const e of list.getEntries() as any[]) {
				if (!e.hadRecentInput) (window as any).__cls += e.value;
			}
		}).observe({ type: 'layout-shift', buffered: true });
	});
	await page.goto(path, { waitUntil: 'networkidle' });
	// Late content (a fetch that lands after idle) still counts.
	await page.waitForTimeout(1000);
	return page.evaluate(() => (window as any).__cls);
}

for (const vp of VIEWPORTS)
	for (const path of ROUTES)
		test(`${path} ${vp.name}: CLS`, async ({ browser }) => {
			const results: number[] = [];
			for (let i = 0; i < 5; i++) {
				const ctx = await browser.newContext({ viewport: vp });
				results.push(await cls(await ctx.newPage(), path));
				await ctx.close();
			}
			expect(Math.max(...results)).toBeLessThan(0.01);
		});
```

Rules for the probe, each from a failure it avoids:

- A **fresh context per load**, not `page.reload()`: the second load has warm
  HTTP and worker caches and under-reports the shift a first-time visitor sees.
- **Max over five loads, not mean.** The shift on these pages depends on
  whether a fetch beats hydration; a mean hides the bad run.
- `buffered: true` and `addInitScript`, so entries from before `DOMContentLoaded`
  are counted.
- Drop `hadRecentInput` entries only. Do not filter by node or size.
- Threshold **0.01**, as the kbve plan; a regression to 0.05 should fail.
- The mock API must answer: signed-out pages need no mock; pages that fetch the
  directory stub ballot with `page.route`, so the data arrives in both fast and slow runs. Add a
  `page.route('**/api/v1/ballot/**', r => setTimeout(() => r.continue(), 400))`
  run per route as the slow case; shift that only appears when data is slow is
  still shift.
- Signed-in routes use `e2e/session.ts` to seed a session. Record signed-out
  and signed-in separately.
- Also assert **first-paint content**: with JavaScript disabled
  (`browser.newContext({ javaScriptEnabled: false })`) the heading of the
  route is in the DOM. For items that make HTML the page, this is the proof
  that React is not what paints it.

### Item 0: CLS harness for discordsh (S)

- Files: `apps/discordsh/web/e2e/cls.spec.ts` (new), `e2e/playwright.config.ts`
  (the `dev` project's `testIgnore` already admits it; no change expected).
  The suite is already registered as a nested moon project, so
  `.moon/workspace.yml` is untouched. Confirm with
  `git grep -n discordsh .moon/workspace.yml` (the first look found no
  discordsh e2e line in the `sources` list, which means it may be a child of
  `discordsh`: check `apps/discordsh/web/moon.yml`'s tasks before adding one).
- Change: the spec above with `ROUTES` = the pages already shipped as hybrid
  (`/s/<fixture>`, `/v/<fixture>`, `/`) so the baseline is recorded. Later items
  append their routes. Seed numbers for today's `main` into the MR description.
- Proves: `moon run discordsh:e2e` (or the project's playwright task; check
  `moon.yml`) green, and the baseline numbers are in the MR text.
- Needs: nothing. Do this first so every later MR has a before number.

### Item 1: Directory grid, all four routes (L)

Sites: `servers/AstroServerGrid.astro`, `servers/ReactServerGrid.tsx`,
`pages/index.astro:171`, `pages/bots/index.astro:19`,
`content/docs/servers/index.mdx:15`, `pages/c/[category].astro:35-45`,
`server/src/category.rs`, `server/src/seo.rs`.

- Re-read !288 first. If its skeleton lives in `AstroServerGrid`, this item
  extends it to `kind="bot"` and `category`; if it is home-only, lift it.
- The skeleton is the final grid: the filter bar at its real height, and N
  card boxes at the real card size and the real column count at both widths
  (CSS grid, `aspect-ratio` or fixed card height). Replace the honeycomb
  loader (`AstroServerGrid.astro:14-24`) and the `:has(astro-island > *)` swap
  (`:41-43`) with "the island renders into the skeleton's own box".
- `/c/{id}/`: stop having two copies. Either the Rust server writes the
  **same card markup** React renders (decision, open question 1) and the grid
  adopts it, or the SSR list stays crawler-only and is hidden from sight with
  the skeleton shown. Today a user sees the list, then the loader, then the
  grid. That ordering is the shift.
- Keep `client:only` only if the grid really cannot render on the server
  (it reads filters from the URL); then the slot is the sized skeleton.
- Proves: CLS spec for `/`, `/bots/`, `/servers/`, `/c/gaming/` (use any id in
  `lib/servers/categoryPages.ts`), both viewports, slow-ballot variant. Existing
  `e2e/browse.spec.ts` and `home.spec.ts` stay green; `cargo test -p
  discordsh-web` if `category.rs` changes (tests at `http.rs:541-585`).

### Item 2: Submit forms as HTML (M)

Sites: `pages/servers/submit/index.astro:20`, `pages/bots/submit/index.astro:22`,
`servers/ReactSubmitForm.tsx`, `dashboard/ReactBotForm.tsx`.

- The pages already hold the heading, kicker and lede. Move the form's fields,
  labels, category chips and submit button into the `.astro` file with the
  same class names React renders. Hydrate with `client:load` on a React
  island that **adopts** those inputs (react-hook-form `register` on the
  existing nodes), or use `client:visible` for the below-fold parts (preview
  card, verify step). The `<noscript>` line at `:21` and `:25` can then go:
  the form is real HTML.
- `signedIn === null` shows `Checking sign-in…` (`ReactSubmitForm.tsx:249`).
  Replace it with a sign-in step and a form both in HTML, toggled by the
  session signal from shared cause 1, with the form's height reserved. The
  editing mode (`listing` prop, used by the dashboard) must not change.
- `.bs-form` (`bots/submit/index.astro:55-61`) gets a `min-height` equal to
  the form's rendered height, so the card is not an empty box first.
- hCaptcha: it already has `preconnect` in `Layout.astro:60`. Load it on
  first focus of the form, not on mount, if that is not already so (read
  `useHCaptcha.ts` first).
- Proves: CLS spec on both routes signed-out and signed-in; JS-disabled run
  shows the `<h1>` and a form control; `e2e/bots-submit.spec.ts` stays green.
  Submit still posts; an invalid invite still shows its error.

### Item 3: Dashboard frame and states (M)

Sites: `pages/dashboard/index.astro:28`, `dashboard/ReactDashboard.tsx:233-308`,
`dashboard/dashboard.css`, `VanityPanel.tsx`.

- Per-user, so no server HTML. Put the signed-out panel (`:250-262`) in the
  page as HTML, toggled by the session signal; keep React for the signed-in
  list, which needs it (edit, verify, vanity).
- Reserve the loading state at the height of the typical result: one
  `.db-panel` min-height rather than a one-line `<p class="db-quiet">`
  (`:248`). The `[data-db-staff-slot]` span (`index.astro:19`) already has its
  box; give it fixed width so the Staff button appearing does not move the
  other two (`ReactDashboard.tsx:274-281` portals into it).
- Skeleton rows for `listings`, same row height as `Listing`.
- Directive: stays `client:only` (needs the session), with the sized slot.
- Proves: CLS spec signed-in (empty and with two listings fixtures) and
  signed-out. `e2e/dashboard.spec.ts` stays green. Staff link still appears
  only for staff.

### Item 4: Home page extras above the directory (S)

Sites: `pages/index.astro:97,114-120,208-381` (script), its styles.

- Give `.dsf-rail` (featured) and `.dsf-tags` a reserved box rather than
  `hidden`, **or** move them below the directory where a late insert pushes
  nothing the reader is looking at. Reserve `[data-board-count]` a line. Show
  them empty-collapsed only if there is truly no data (decide after item 1
  lands, since both fetch the same ballot endpoints).
- Merge the three fetches in the script (`board`, `featured`, `tags`) into
  one `Promise.all` and one paint, so they do not land at three times.
- Mind !288, which edits the same file for the grid skeleton: land after it.
- Proves: CLS spec on `/` with the slow-ballot variant and with ballot returning
  empty `listings` and `tags` (the case that unhides nothing).

### Item 5: Profile frame (M)

Sites: `pages/profile/index.astro` (markup `:11-92`, script `:94-340`).

- The loading panel is two shimmer bars; the result is a card, a wallet block
  and an activity grid. Give the loading panel the card's height
  (`.pf-card` min-height) and show wallet and activity as skeleton blocks in
  place while `loading`, rather than `hidden` then shown (`:222-226`,
  `:300-302`). The anon panel is a sign-in prompt of different height: make all
  `[data-pf]` panels share one `min-height`.
- Split the script into a module so it is testable; no behaviour change.
- Directive: none today; keep it vanilla.
- Proves: CLS spec signed-in with the `e2e/profile.spec.ts` mocks, both
  viewports; claim and anon states unchanged.

### Item 6: Staff queue frame (S)

Sites: `pages/staff/index.astro:24`, `dashboard/ReactStaff.tsx:194-215`.

- Same treatment as item 3, smaller: sized loading panel, `refused` and
  `anon` text as HTML. Staff-only and `noindex`, so lowest priority; do it
  with item 3's shared signal.
- Proves: `e2e/staff.spec.ts` green; CLS spec with a staff session.

### Item 7: Drop `DroidProvider` and `OverlayShell` where unused (M, needs a decision)

Sites: `layouts/Layout.astro:79-91`, `overlay/OverlayShell.tsx`,
`lib/workers.ts`, `public/data/servers.json`, `public/i18n/db.json`.

- Find what on `/`, `/bots/`, `/servers/` and Starlight pages reads from the
  provider. If nothing does (see shared cause 3), turn `runtime` off by
  default or `client:idle`, and keep the vanilla `toaster.ts` as the only
  toast path. This removes three worker boots and two fetches from the
  critical path on every directory page.
- Needs a human decision: `servers.json` is a static fallback dataset
  (`serverService.ts`); confirm it is dead before removing it.
- Proves: network panel in a Playwright run shows no worker script or
  `/data/servers.json` on `/`; `e2e/dsh-toast.spec.ts`, `toast.spec.ts`,
  `toast-welcome.spec.ts` stay green (they pin the toast path).

### Item 8: Auth pages share one stylesheet (S)

Sites: `pages/auth/callback.astro`, `pages/auth/logout.astro`.

- Both are ~60 lines of identical CSS and markup. Move to one
  `components/auth/Status.astro`. No shift today (the spinner and text are in
  the markup); this is hygiene, and keeps a later change from fixing one and
  not the other.
- Proves: `moon run discordsh:check`; `e2e/smoke.spec.ts` still reaches
  `/auth/callback`.

### Item 9: Housekeeping (S)

- Delete `servers/AstroServerCard.astro` (no importer) or document it. Check
  `ExpandButton.tsx` for an importer too (`rg ExpandButton` found only its own
  file in this checkout).
- Starlight overrides `ThemeSelect.astro` and `MobileMenuToggle.astro` are
  used only if `astro.config.mjs` names them; confirm and drop the dead ones.
- Proves: `moon run discordsh:check` and build.

## 4. Open questions

1. Should the Rust server write the first page of cards for `/`, `/bots/` and
   `/servers/`, as it does for `/c/{id}/`? It means a ballot dependency for
   pages that are static files today, and card markup in two languages.
   Item 1 assumes "no, sized skeleton" until answered.
2. Is `/data/servers.json` and the droid worker set still needed on any
   discord.sh page, or is it left over from before ballot? (item 7.)
3. May `/dashboard/`, `/staff/` and the submit forms read the session from the
   nav's signal (`navAuth.ts`), or must each page keep its own
   `authBridge.getSession()` call?
4. Is a CLS budget of 0.01 right for signed-in pages whose content is per-user?
   0.05 may be the honest number for `/profile/` and `/dashboard/`.
5. Does the `discordsh` e2e project already have a moon task? The first look
   (`rg 'e2e|discordsh' .moon/workspace.yml`) found no `discordsh` e2e entry;
   check `apps/discordsh/web/moon.yml` for how CI runs it before item 0.
6. Are `/settings/` and `/discord/` meant to stay stubs? They are cheap and
   linked from the nav; no work planned.
