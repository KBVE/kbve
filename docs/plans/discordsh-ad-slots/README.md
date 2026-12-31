---
audited: 2026-11-26
status: not-started
issues: [137]
---

# Advertisement slots on the discord.sh topsite

Tracked in #137.

Credits stop paying for long names (`20261106120000_discordsh_vanity_free_names`)
and start paying for advertisement slots. This is the plan for that. No ad code
exists today, and none is written here. Website first; the bot waits.

The recommendation in one line: **a small, fixed set of labelled slots, sold at
a fixed credit price by the week from a booking calendar, each one pointing at
the buyer's own listing, reviewed by staff before it runs.**

## 1. What exists to build on

| Need | Already there |
| --- | --- |
| Charge and refund | `wallet.service_debit` / `wallet.service_credit`, idempotency key per call. `service_vanity_claim` and `vanity_settle_free` are the pattern to copy, `source_kind` `purchase` and `refund`, `ref_type` naming what was bought. |
| Buying credits | `services/wallet/src/topup.rs` (Stripe) and `store.topup_package`: 100 credits for $1, 550 for $5, 1200 for $10. Balance is shown on `/profile/`. |
| A place on the page | Home: the `data-featured` rail (`apps/discordsh/web/src/pages/index.astro:122`), filled by a vanilla script, with the top-servers board beside the hero. Directory: `ReactServerGrid`. |
| Listing checks | `discordsh.listings` (status 1 is live), category 12 is NSFW, `httpsOnly` on icons. |
| Staff | `/staff/` (`ReactStaff`, `StaffVanity`), `discordsh.is_moderator`, `discordsh.moderation_log`, `discordsh.reports`, `services/ballot/src/staff.rs`. |
| Timers | `services/ballot/src/jobs.rs` runs passes on an interval; the vanity sweep is the model. |
| Counters | `discordsh.listing_stats_daily`, shown to owners through `service_listing_stats`. |
| Locks | `vanity_lock`: `pg_advisory_xact_lock(hashtextextended(...))`. |

Two things that do **not** carry over:

- The KHash market. `wallet.listing` and `wallet.bid` are KHash only
  (`listing_khash_only_chk`), so an auction in credits would be new escrow, not
  reuse. This weighs heavily in section 3.
- `featured_until`. It is staff-only ("Set by staff only") and stays that way.
  Selling it would turn an editorial mark into an ad with no label.

The `wallet` schema header says $1 = 100,000 credits. The packs above say $1 =
100 credits, and they are what Stripe charges. This plan uses the packs; the
stale comment should be corrected in its own change.

## 2. Where slots sit

| Surface | Slots | Where | Why |
| --- | --- | --- | --- |
| Home rail | 3 | A `# sponsored` rail directly under `# featured`, above the tags | The most-seen spot that is not the ranking itself |
| Directory | 1 per list | First row of the grid on `/servers/` and `/bots/`, set apart from the ranked cards | Reaches people who are browsing, sorts do not move it |
| Category | 1 per category | The same position on `/c/{id}/` | Cheap, relevant, and the natural first purchase |

Never on:

- **The top-servers board.** The site's promise is "ranked by the people in
  them". Paid rows in a ranking break that promise, and a ranked number on a paid
  row is a misrepresentation.
- **`/s/{key}` and `/v/{key}`.** An owner's page should not carry a competitor's
  ad, and a vote page has one job.
- **The dashboard, staff pages, guides and docs.**
- **Any NSFW view.** Ads are not sold into it, and an NSFW listing cannot buy one.

An ad never enters sorting, paging or vote counts. The grid's `month_votes`
order is computed as if ads did not exist.

## 3. How a slot is bought

| | Fixed price, calendar | Auction | Rotating queue |
| --- | --- | --- | --- |
| New machinery | One debit, one table | Credit escrow, outbid refunds, a closing job | Debit, plus rotation and share accounting |
| What the buyer knows | Exact price and dates, up front | Neither, until it closes | Price, but not when or how often they show |
| At today's traffic | Works with one buyer | One bidder pays the floor, so it is a fixed price with extra steps | Works, but sells a vague promise |
| Fails when | Demand outruns the price: sold out for weeks | Few bidders, or collusion | Share per buyer falls with no warning |

**Recommendation: fixed price, from a calendar.** The site has no measured
demand yet, and an auction needs competing bidders to find a price. If a surface
sells out for four weeks running, raise its price; the price is a row, not code.
A sealed-bid auction is worth revisiting only after that has happened
repeatedly.

Each slot has a price per week. Starting points, to be confirmed (section 12):

| Surface | Credits per week | About |
| --- | --- | --- |
| Home rail | 2,000 | $20 |
| Directory | 1,000 | $10 |
| Category | 300 | $3 |

The flow, from a new **Advertise** panel on `/dashboard/` beside "Your names":

1. Pick a listing, a surface and free weeks from the calendar.
2. Write the headline and blurb; see the labelled preview.
3. Pay. The debit happens at booking, under a lock on slot and week, so two
   buyers cannot take the last place. A key per click means a retry books once.
4. Staff review it. Approved, it runs from its first week. Rejected, the full
   amount comes back as credits, with the reason.

Paying at booking, not at approval, is what makes the calendar honest: a place
is either sold or free. Not enough credits points at the top-up, and nothing is
held.

Limits per account: one running ad per surface, and at most four weeks booked
ahead across all surfaces, so one buyer cannot hold the calendar.

## 4. Duration

Seven-day periods, Monday 00:00 UTC to the next Monday, one to four in a row,
booked up to eight weeks ahead. Fixed boundaries make a calendar simple to read
and let every period of a slot be compared with the last. A slot with no ad
falls back to a house ad (section 7), not to nothing.

Cancelling refunds in full before review and until 48 hours before the start,
and nothing after that. An ad staff take down for a breach is not refunded. One
taken down through no fault of the buyer, such as a staff mistake or the site
being down for a long stretch, refunds its unused days, in the same arithmetic
as `vanity_unused_rent`.

## 5. What an ad holds

- A **listing** of the buyer's, live (status 1), not NSFW. The link goes to its
  `/s/{slug}` page. Never an outside URL: a server directory has no reason to send
  visitors off-site, and it removes phishing and malware from the review.
- The listing's own **icon and name**, read live.
- A **headline** of up to 60 characters and a **blurb** of up to 120, plain text,
  copied into the booking and frozen at approval.

No uploaded images, video, HTML or scripts, in v1. An image is the largest
single addition to review work and to page weight, and nothing here needs it.
If it comes later, it comes with a fixed size, a size limit, and hosting on our
own domain.

## 6. Moderation and staff tools

- A new **Ads** tab on `/staff/`: the review queue, oldest first and sorted by
  start date, with the labelled preview, the listing, and the buyer's history.
- Actions: approve, reject with a reason, take down with a reason, refund. Each
  writes `moderation_log` under a new action `ad`, widening
  `moderation_log_action_valid` the way the vanity migration did.
- An ad not reviewed by its start does not run, and a staff alert is due well
  before that. If still unreviewed 24 hours past its start, it refunds in full by
  itself: a buyer must never pay for staff being busy.
- A **report** link on each ad, feeding `discordsh.reports` with the ad's id, so
  its one-open-report and ten-open limits apply. Reports on a running ad go to
  the top of the queue.
- `service_ad_live` joins the listing at read time: a listing hidden, banned or
  gone drops its ad at once, with no job needed. The sweep then handles what
  follows, without a refund if the listing was banned.
- A written ad policy, linked from the panel: no impersonation, no giveaways of
  Nitro or money, no adult content, no selling of accounts or servers.

## 7. Labelling

A paid slot must never be mistaken for a result.

- The rail is headed `# sponsored`, and **every card carries the word
  "Sponsored"** in text, so a card seen alone is still labelled. Colour alone is
  not a label.
- Its own treatment: a border and background no ranked card uses. It shares no
  class with `dsf-card` or `dc-flag-star`, and never shows a rank or "Featured".
- `aria-label="Sponsored: <name>"` on the link, for screen readers.
- A "What is this?" link to a short page: ads are paid for with credits, are
  reviewed by staff, and do not affect rankings.
- House ads, shown in unsold slots ("Your server here"), are labelled too, and
  link to the Advertise panel.

## 8. SEO

- Slots are filled by script after load, as the featured rail is, so ad text is
  not in server-written HTML and is not read as page content.
- Every ad link has `rel="sponsored"`, even though it is internal, so that a paid
  placement passes no ranking signal.
- `seo.rs` writes an `ItemList` of listings; ads must never go in it. The same
  goes for `sitemap.rs`. A test pins both.
- Layout shift is the real risk, and the hybrid rule applies
  (`docs/plans/discordsh-hybrid-rest/README.md`): each slot reserves its final
  height in the HTML, and the house ad means a slot is never empty, so nothing
  collapses or pops in.
- No third-party ad script or tracker. Page speed and privacy are unchanged, and
  there is no consent banner to add.

## 9. Measurement

Impressions and clicks per booking per day, in a new table shaped like
`listing_stats_daily`, shown to the buyer. Counted with the same dedup as views.
These are reporting only: nothing is priced per click or per view, so there is
nothing for click fraud to gain.

## 10. Abuse

| Abuse | Answer |
| --- | --- |
| Bait and switch: approved, then the listing changes | Headline and blurb are frozen. A change of the listing's name, icon or invite puts the ad back in the queue; it keeps running only if the change is cosmetic, staff to judge. |
| Buying with a stolen card | Stripe disputes on a top-up need a rule for credits already spent on ads: see section 12. Staff can take down any ad. |
| Hoarding the calendar | Four weeks ahead per account, one running per surface, and a cost for each week held. |
| Several accounts to beat the limits | Limit per listing and per Discord guild as well as per account. |
| Book and cancel to block rivals | The 48-hour cutoff, and a count of cancels per account visible to staff. |
| Scam or phishing servers | Staff review before the first run, and a report link on every ad. |
| Report brigading of a rival's ad | Reports never take an ad down by count; staff decide. |
| Rank games | Ads have no effect on votes or sort order, so buying one gains no rank. |

## 11. Ordered work list

Each step is one reviewable change, and the site keeps working after each.

1. **Schema.** `discordsh.ad_slots` (surface, category, capacity, price, active)
   and `discordsh.ad_bookings` (listing, buyer, slot, first and last week,
   headline, blurb, status, credits paid, reviewer). A migration, its mirror and
   a test. No slots are active yet.
2. **Booking functions.** `service_ad_calendar`, `service_ad_book`,
   `service_ad_cancel`, under a lock per slot and week, with idempotent debit and
   refund. The test covers a double booking, a retry and every limit.
3. **Review functions.** `service_staff_ad_queue`, `_review`, `_takedown`; the
   `ad` action on `moderation_log`; reports carrying an ad's id.
4. **Ballot routes**, `services/ballot/src/ads.rs`, shaped like `vanity.rs`: rules
   in SQL, shapes and the caller here. `GET /api/v1/ballot/ads?surface=&category=`
   is public and cached for a minute.
5. **Sweep.** A pass in `jobs.rs`: starts and ends periods, refunds overdue
   reviews.
6. **Staff tab.** Needed before anything can be sold.
7. **Rendering, house ads only.** Reserve the space, render the labelled card,
   prove no layout shift, and pin the `ItemList` and sitemap tests. Nothing is for
   sale yet, so this can ship and be watched alone.
8. **Advertise panel** on `/dashboard/`: calendar, preview, pay. e2e in
   `apps/discordsh/web/e2e/`.
9. **Policy and "What is this?" pages.**
10. **Open it.** Activate the category slots first, at their lower price, then
    the directory, then the home rail.
11. **Reporting** for buyers (section 9).

Later, and not part of this plan: the bot side, images, and an auction if demand
ever calls for one.

## 12. Open questions

1. **Prices.** Section 3's figures are guesses with no traffic data behind them.
   What are real weekly views of `/`, `/servers/`, `/bots/` and each category?
   Prices should follow those.
2. **Slot counts.** Is three on the home rail right, or does it crowd out the
   featured rail?
3. **Chargebacks.** Credits are bought with real money. If a top-up is disputed
   after those credits ran an ad, is the account's balance driven to zero, or
   frozen? The wallet has no rule for that today.
4. **Tax and consumer terms.** Selling ad space is a different product from
   credits for a name. Do the terms of sale, refund wording or invoices need to
   change? This wants a human decision, and possibly legal advice.
5. **Who may buy.** Any account with a live listing, or only verified listings,
   or a minimum age of account or listing?
6. **Staff capacity.** Is there always someone to review within a week? If not,
   pre-approved repeat buyers may be needed.
7. **Scope of "topsite".** Should the same slots appear on kbve.com, or only
   discord.sh?
8. **Does staff `featured` stay** beside a paid rail, or does the paid rail
   replace it? This plan keeps it, as the unpaid editorial pick.
9. **What are short names for now?** They keep their credit rent. Is that
   reservation worth keeping long-term, once ads are the real use of credits?
