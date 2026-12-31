---
audited: 2026-12-16
status: in-progress
issues: [320, 318]
---

# web-auth — one sign-in layer for the web apps

[#320](https://gitlab.com/kbve/workspace/-/work_items/320). Paths are
repo-relative, at `b02268ff5`.

## Decision

`@kbve/astro/auth` is the shared DOM auth layer: `AuthBridge` for the window's
OAuth/password flows, `bootAuth` + the `@kbve/droid` `SupabaseGateway` for the
worker-held session, `signOutSite` for sign-out. No new `packages/auth`, and
`@kbve/rn/auth` stays native-only. An app picks its callback path and extra
scopes through the `AuthBridge` constructor and keeps only its own UI.

## Where each app stands

| App | Client | Callback | Extra scopes | Captcha | Notes |
| --- | --- | --- | --- | --- | --- |
| chuckrpg, cryptothrone, herbmail, memesh | shared `AuthBridge` | `/auth/callback` | — | herbmail (password) | `lib/supa.ts`, own login UI only |
| discordsh | shared | `/auth/callback` | discord `identify email guilds` (token kept) | submit forms | `lib/authBridge.ts` |
| rareicon | shared | `/auth/callback/` | — | — | trailing-slash site |
| jobboard | shared, two bridges (site + OAuth host) | `''` | — | `LoginForm` | moved off `@kbve/rn/auth` under #318 |
| arpg | shared since this plan | `/` (SPA, no callback route) | — | — | URL set late for the Discord Activity proxy |
| kbve | **fork**: `apps/kbve/web/src/components/auth/AuthBridge.ts` | `/auth/callback?redirect_to&next` | discord `identify email guilds` | register/login | `chat-host.ts` already uses the shared one |

The shared bridge keeps its session in the origin's `sb-auth-v2` IndexedDB
store, the one the droid workers read. arpg kept its own in localStorage before
this plan; its first use moves that entry into the store, so nobody signs in
again.

## Left

1. **kbve fork.** What the shared bridge lacks, each a small option:
   - `signInWithOAuth(provider, gateRedirect, next)` query params on the callback.
   - Sign-out announces `announceSessionEnded(storedSessionId(...))` from
     `@kbve/droid/session-ended` rather than clearing the shared cookie.
   - The Discord token lives under `kbve_discord_provider_token` (+ `_captured_at`),
     read by `packages/droid/src/lib/agents/{auth/init,config}.ts` and
     `apps/kbve/web/src/lib/agents-boot.ts`; the shared bridge keeps it under
     `kbve:oauth:token:discord`. Move the readers, or read both once.
   - `autoRefreshToken: false` from the start; the shared bridge turns it off
     only after `handleCallback`/password sign-in seals it.
2. **arpg on kbve.com/arcade.** The embed resolves its Supabase URL to
   `kbve.com/supabase`, so it neither reaches GoTrue nor sees the kbve.com
   session (`sb-supabase-auth-token`). It should take supabase.kbve.com and the
   site's session. Until then it shares the kbve.com `sb-auth-v2` database under
   a different key; a failed arpg sign-out clears that database.
