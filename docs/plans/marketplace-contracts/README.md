---
audited: 2026-12-21
status: in-progress
issues: [347, 350, 351, 352, 353, 354, 355]
---

# marketplace contracts — gigs become paid work held in escrow

jobs.kbve.com matches people but stops there: gigs, applications and
engagements have tables and no API, the site runs on mock data, and money
moves off-platform. The kbve.com market already holds khash in escrow for bids
(`wallet.market_escrow_account_id()`, `wallet.bid.escrow_ledger_id`) and
releases or refunds it on settle. A **contract** stretches that over time: an
accepted application becomes a contract between poster and taker, the price is
escrowed when it starts, milestones release it, and a dispute is decided by an
arbiter both sides chose.

## Decisions

| Decision | Choice | Why |
| -------- | ------ | --- |
| Where contracts live | `wallet` schema | escrow, ledger and audit stay in one place; goods and services share one market |
| Currency, primary | credits | bought with USD through Stripe top-ups at the peg of $1 = 1,000,000 credits, so a price reads as dollars; `wallet.balance` already carries credits on every account, escrow included |
| Currency, secondary | khash, when both parties choose it | khash already moves through market escrow |
| Cash-out | none at first: credits a taker earns are spent on KBVE | purchased credits moving between users and then leaving as cash is money transmission; a payout waits for a processor (Stripe Connect) and advice |
| Arbiter | a third `auth.users` UUID on the contract, accepted by all three parties | both sides pick someone they trust; the wallet enforces the arbiter's limits |
| Who may arbitrate | users in `wallet.arbiter`, granted and revoked by staff | an arbiter moves held money; a friend-as-arbiter is the obvious fraud; contracts are kbve-wide, so eligibility lives with them, not in jobboard |
| Fallback | KBVE staff, through a dispute queue in the wallet service | escrow is never stuck on an absent arbiter |
| Escrow account | a new system account, Contract Escrow (`…0003`), beside Market Escrow (`…0002`) | contract money never mixes with bids; its balance must equal the unsettled milestones of active and disputed contracts |
| Arbiter fee | at most 10% of `total`; the poster escrows `total + arbiter_fee`; paid only when the arbiter decides, refunded otherwise | the arbiter is paid for work done, and nobody pays for a dispute that never happens |
| Dispute deadline | 7 days from opening, then staff | long enough to read the work, short enough that escrow does not sit |
| Fee | `wallet.marketplace_fee` at each release | one rate for goods and services |
| Gig/listing split | gigs stay in `jobboard.gigs`; kbve.com/market lists both | applications, vetting and portfolios do not fit `wallet.listing` |

## Contract model

`wallet.contract`:

- `id` (ulid uuid), `gig_id` (nullable: an item sale can become a contract later), `application_id`
- `poster_id`, `taker_id`, `arbiter_id` — `uuid references auth.users`, all three distinct
- `currency wallet.currency_kind` (default `credits`), `total bigint`, `arbiter_fee bigint` (≤ a cap of `total`)
- `poster_accepted_at`, `taker_accepted_at`, `arbiter_accepted_at`
- `terms_version`: bumped by any change to terms or arbiter; an acceptance names the version it accepts
- `status`: `proposed` → `active` → `disputed` → `completed`, or `cancelled`
- `deadline`, `created_at`, `updated_at`

`wallet.contract_milestone`: `contract_id`, `seq`, `title`, `amount`, `status`
(`open` → `submitted` → `released` | `refunded` | `split`), `released_ledger_id`.
Milestone amounts sum to `total` (checked when the contract activates).

`wallet.contract_event`: append-only, one row per state change, with actor and
reason. Every escrow move also writes the ledger as bids do today.

`jobboard.engagements` gains `contract_id` and stays the jobboard's view of the
match.

### Rules the database functions enforce

- A contract activates only when all three acceptances are set; activation
  debits `total` from the poster into the market escrow account.
- Any change to terms or the arbiter bumps `terms_version` and clears all three acceptances.
- Only the poster approves a milestone (release to taker, minus fee).
- Either party opens a dispute; only then may the arbiter act.
- A dispute does not go back to `active`: the poster may still release a
  submitted milestone, and the arbiter or staff decide the rest.
- The arbiter can release, refund, or split a milestone between poster and
  taker. Never to themselves, except `arbiter_fee` on resolution.
- No arbiter decision by `dispute_deadline` (or the arbiter declines) → the
  dispute moves to staff, who have the same three actions.
- Cancellation before activation is free; after it, unreleased milestones refund
  only by both parties' agreement or by dispute.

Functions follow the market's pattern: `wallet.service_*` take explicit account
ids and run as `service_role`; `public.proxy_contract_*` resolve the caller from
the JWT, so a UI bug cannot widen what a caller may do.

## Steps

The contract core comes first and does not wait on jobboard: `gig_id` and
`application_id` are optional, so two members can contract directly, and the
gig flow attaches later.

0. **Proto first.** `schemas/proto/kbve/wallet/v1/wallet_contract.proto`:
   `Contract`, `ContractMilestone`, `ContractEvent`, status enums, request and
   response messages. Regenerate kbve-proto and proto-zod; rebuild the
   descriptor; the new file goes through mirror review.
1. **Contract tables and functions** through dbmate: tables, `service_*` and
   `proxy_contract_*`, mirrored into `schemas/sql/schema/wallet/`. Isolated
   review before it lands; the migration is shown before it runs.
2. **Wallet service**: `/api/v1/contracts` in `services/wallet`, beside
   `/api/v1/market`: propose, accept, change arbiter, submit, release,
   dispute, decide, decline, cancel, list mine, detail.
3. **Arbiter eligibility**: who may be named, checked by the functions.
4. **Contract UI on kbve.com/market**: propose, the three-way accept,
   milestones, dispute and decision.
5. **Gigs API** (jobboard phase 3): post, edit, publish, close; browse with the
   filters the site already sends (`q`, `discipline`, `tool`, `skill`,
   `location_pref`, `budget_min`, `cursor`); gig detail; admin takedown.
6. **Talent API**: list and detail from `talent_profiles`, with `availability`.
7. **Applications** (jobboard phase 4): apply, withdraw, poster's applicant
   list, accept/reject. Accepting proposes a contract with the gig's terms.
8. **Site off mocks**: every page reads the API. Release jobboard.
9. **kbve.com market lists services**: gigs beside item listings.
10. **Gig prices in credits**: `jobboard.gigs` budgets are USD minor units;
    credits = cents × 10,000 at the peg. Gigs show dollars and contract in
    credits, or khash when both parties choose it.

Cash-out of earned credits is out of scope until decided separately.

## Sessions

Each session is one ticket under #347 and lands as its own draft MR.

| Ticket | Session | Waits on | State |
| ------ | ------- | -------- | ----- |
| #350 | Contract SQL: tables, Contract Escrow account, `wallet.arbiter`, `service_*` and `proxy_contract_*`, pgTAP or SQL tests | proto (done) | merged (!1174); applied only through `dbmate-up` |
| #351 | Wallet service `/api/v1/contracts`, staff arbiter grants and dispute queue | #350 merged | in progress |
| #352 | kbve.com/market contract pages | #351 (can start on the proto-zod types) | merged (!1221); live check waits on #351 |
| #353 | jobboard gigs and talent API | nothing | merged (!1175); DB-backed tests and site parity owed |
| #354 | jobboard applications; accepting one proposes a contract | #353, #351 | in review; released only after the contract migrations are applied and kbve-wallet serves `/api/v1/contracts` |
| #355 | jobboard off mock data, market lists gigs, dollar display of credit prices, release | #353, #354 | in review; the jobboard release is the owner's |

## Open

- Reviews: one per party per contract, or per engagement as today.
