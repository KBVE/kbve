---
audited: 2026-12-14
status: done
issues: [343]
---

# Supabase SharedWorker — no handshake to lose

Tracked in [#343](https://gitlab.com/kbve/workspace/-/work_items/343).

A tab talks to the Supabase SharedWorker only after one `init` message on its
port. A browser may drop and restart the worker under a live tab; the fresh
worker has no client and answers every call with `Not initialized` until the
page is reloaded.

## What happened

2026-12-14 00:04–02:33: one Safari 26.3 tab on
`/dashboard/vm/win-2-gmktec/` (kbve-web 1.0.442) raised `Error: Not
initialized` every 10 s, 758 events across 2 sessions. The vibeshine sessions
poll (`ReactVibeshinePlayer.tsx`, 10 s) succeeded until 00:04, then every
`getSession()` was rejected by the worker (`supabase.shared.ts`, the
`getSession` case). `poll` runs `void refreshSessions()`, so each rejection
reached the reporter as unhandled.

The worker never resets `client`, so the only way to reach that branch is a
new worker instance receiving requests on a port that never sent `init`. The
likely trigger is Safari suspending the tab or restoring it from bfcache.
Step 1 confirms it.

## Why not retry on `Not initialized`

Retry-and-reinit in `SharedWorkerStrategy` works but keeps the state that got
lost: it needs a single-flight re-init, an error code instead of a message
match, and still leaves realtime channels dead on the fresh worker. Removing
the handshake removes the whole class.

## Why not drop the SharedWorker

supabase-js per tab with its LockManager refresh would sidestep it, at one
realtime socket per tab, and it breaks the one shared worker stack kbve,
herbmail, rareicon and the other droid sites run on.

## Two copies today

kbve builds its own worker (`apps/kbve/web/src/workers/supabase.shared.ts`,
791 lines); every other site uses droid's
(`packages/droid/src/lib/workers/supabase-shared-worker.ts`, 607 lines). They
have drifted:

| Only in kbve's copy | Effect elsewhere |
| ------------------- | ---------------- |
| `cache.get/set/del` (Dexie cache table) | not available to other sites |
| `onSessionEnded` + `endedSessions` + `storage.dropEnded()` | a session ended elsewhere stays live on herbmail, rareicon, … |

`supa-gateway.ts` already records one fix lost between them (pooled RPCs ran
as anon).

## Steps

Each lands alone, smallest first.

1. **Reproduce.** Safari: open a VM page, background it until the worker is
   dropped, return; confirm `Not initialized`. Write the same sequence as a
   droid test (terminate the worker, keep the strategy, call `getSession`).
2. **Config on every request.** Each message carries `{ url, anonKey,
   options }` (or a key into a config sent once per port and re-sent on an
   unknown key); the worker builds its client on first use. The session is
   read from IndexedDB, so a fresh worker resumes signed in. `init` stays as a
   no-op alias for one release.
3. **Instance id + replay.** Every reply carries the worker's instance id.
   The tab keeps its realtime subscriptions and ws intent; when the id
   changes it replays them. Covers restarts nothing reported as an error.
4. **Request timeout.** `send()` rejects after a bound instead of waiting
   forever on a dead worker; callers already handle rejection.
5. **One worker.** Move `lib/session-ended.ts` into droid and the
   ended-session handling (`endedSessions`, `liveSession`, `dropEnded`) into
   droid's worker with kbve's signout test; point `supa-gateway.ts` at droid's
   worker and delete kbve's copy. Found 2026-12-14:
   - both use IndexedDB `sb-auth-v2`, so the switch keeps everyone signed in;
   - `cache.*` has no sender anywhere: drop it, do not move it;
   - kbve's copy broadcasts on `supabase-worker-pool`, which nothing hears
     (droid's pool listens on `supabase_events`); harmless only because each
     pooled request carries its token;
   - keep the channel name `kbve-session-ended` across the cut, so tabs on
     the old release still hear a sign-out;
   - herbmail and rareicon gain ended-session drops; their logout pages can
     announce once droid exports `announceSessionEnded`.
6. **Vibeshine poll.** `refreshSessions()` treats a failed session read like
   a missing one, so a poll can never surface as unhandled.

## Done

- Step 1: `packages/droid/src/lib/gateway/strategies/shared-worker-restart.spec.ts`
  reproduces it (`Not initialized` from `onMessage`, as in production).
- Step 2: 2e141c6e. Step 6: 14e461a1. Steps 3–4: ae24f633 (realtime
  subscriptions not replayed: parked, #173). Step 5: 53f51d89 (kbve's copy,
  `cache.*`, `worker-comm` and the unused `components/realtime` deleted).
- kbve-web 1.0.444 carries all of it. Other droid sites get it on their
  next release.

## Checks per step

- droid vitest (`moon run droid:test`) and the kbve-web tests touching the
  worker (`supabase.shared.signout.test.ts`, `vibeshineShare.test.ts`).
- Step 1's Safari sequence on a local build after steps 2–3.
- After release: fingerprint `5ada0213b2e3d7ca020bef8adfebfe21` stays at 0;
  close #343 after a week clean.
