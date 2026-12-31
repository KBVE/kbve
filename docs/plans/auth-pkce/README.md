---
audited: 2026-12-23
status: proposed
issues: [531]
---

# auth-pkce — sign-in returns a one-time code instead of a session

Tracked in [#531](https://gitlab.com/kbve/workspace/-/work_items/531). Paths are
repo-relative at `5a48bbce9`, with the callback as !1483 leaves it.

Nothing here is built. The owner agrees to it first; see
[Questions for the owner](#questions-for-the-owner).

## Decision

Every client that signs in through a provider moves to GoTrue's PKCE flow. The
address the browser returns to then holds a code that works once, and only with a
secret kept by the client that asked. The code has to be spent within five
minutes of the press of the sign-in button, so time at the provider counts.

Mail links do **not** depend on that secret. They are spent by a POST from the
page they open, so a link works on any device, as a reset link does today.

No GoTrue setting has to change. Each site switches by itself and goes back by
itself.

The background, and the reasons behind some of the recommendations, are in
[#531](https://gitlab.com/kbve/workspace/-/work_items/531).

## How it was measured

GoTrue v2.199.0 in local containers, with a Postgres, a mail catcher and a
stand-in for Discord, all removed afterwards. Test accounts only; nothing was
sent to production. The browser was Chromium with a real profile, whose saved
history was then counted, running the shared `AuthBridge` from !1483 on
supabase-js 2.118.0 with PKCE.

| Saved history after sign-ins | PKCE |
| --- | --- |
| Addresses with an access, refresh or provider token | 0 |
| Address bar after the callback | clean |

What a code is worth:

| Attempt | Result |
| --- | --- |
| No secret, or a wrong one | refused; the right one still works afterwards |
| Right secret | signed in, provider token included |
| Same code again, even with the right secret | refused |
| Code left for 6 minutes | refused (`flow_state_expired`) |
| 6 minutes spent at the provider | refused, **as it is today** |

Unlike a fragment, a code is sent to the server, so it will show in access logs.
By then it is spent, or useless without the secret.

## Mail links, and the other device

| Link | Opened on another device, `GET /verify` | Spent by `POST /verify` from the page |
| --- | --- | --- |
| Confirmation | **no session** under PKCE, though the address is confirmed | signed in |
| Reset | not run; expected the same | works |
| New link | not run; expected the same | signed in |

- `GET /verify` is what `apps/kbve/web/src/components/auth/confirmPage.ts` does
  now. Under PKCE it returns a code that only the asking browser can use.
- `POST /verify` takes a mail's `token_hash` from any device, whether or not the
  mail was asked for under PKCE. A second use is refused. The reset page works
  this way already (`packages/astro/src/auth/resetPassword.ts`).
- **So confirmation has to move to POST before any site that signs people up by
  mail switches.** The kbve.com page keeps its button, which protects against
  mail scanners, and then opens the site's own callback with the hash in the
  fragment. The site spends it there, and the session lands on the right origin.
  Only the three sites in `LANDING` (`packages/astro/src/auth/confirmLink.ts`)
  may receive one.
- When GoTrue cannot fetch our template it mails its own `GET /verify` link. On
  another device that confirms the address without signing in, so the callback
  must say "Your email is confirmed. Sign in." and not "Sign-in did not finish".
  A reset link of that kind leads to asking for a new one.

## What breaks if only the flow is switched

The first four were seen failing in the browser run. The last two, and the job
board's redirect check, come from reading the code.

| Break | Fix |
| --- | --- |
| **Job board: nobody can sign in with a provider.** One client starts on `supabase.kbve.com`, another finishes on the site's own `/supabase`, and each looks for the secret under its own name. `isAuthRedirect` in `apps/jobboard/web/src/lib/session.ts` also does not know a `code` | One `storageKey` for both, and `code` as a redirect. Stored sessions stay under today's name |
| **Two tabs signing in at once:** if the first to start finishes first, both fail | `experimental.appendPkceFlowIdToRedirects`. Both orders then pass, and no old secrets pile up |
| **IndexedDB blocked** (some private windows): the secret is lost on the way to the provider. Today that sign-in works for the page | Keep the secret in `sessionStorage` when IndexedDB is not there |
| A mail link asked for before the switch, on a page after it: no session | The POST above does not care which flow asked |
| Desktop app: `refused` in `apps/kbve/desktop/src-tauri/core/src/auth.rs` calls any answer without two tokens a refusal | Accept a `code` |
| `parse_callback_fragment` in `crates/bevy_supa/src/supabase/oauth.rs` only reads tokens | Exchange the code, with the secret held in memory |

The flow id option is marked experimental in supabase-js. A test on both tab
orders has to guard it through dependency updates.

## Every client

Redirects were tried against a copy of production's allow list, with the extra
flow id on them. All pass unchanged.

| Client | Callback | Work |
| --- | --- | --- |
| cryptothrone, chuckrpg, memesh | `/auth/callback` | the option only |
| herbmail | `/auth/callback` | the option, after the mail step |
| jobboard | `/login` | the option, one storage key, after the mail step |
| discordsh | `/auth/callback` | the option. The Discord token for the server picker arrives with the exchange |
| rareicon web | `/auth/callback/` | the option. `no_session` already words a refused code |
| arpg | `/` | the option |
| psx | the page it started on | the option; any page that starts a session finishes one |
| kbve.com | `/auth/callback?redirect_to&next` | its own `AuthBridge` and the shared one in `apps/kbve/web/src/lib/chat-host.ts` use one store, so both switch in one release |
| Desktop app | macOS sheet `kbve-desktop://`, else a loopback page | through `bevy_supa` and `erust` |
| rareicon game | loopback `/callback` | the same crate change |
| Unreal plugin | loopback or `kbve://` | already sends PKCE. No game here ships it |
| `packages/rn` | web and native | already PKCE |
| Discord Activity (arpg) | none | no change: Discord hands the page a code, and `services/api/profile/src/discord_session.rs` trades it on the server |
| Password sign-in | none | no change: no address holds a session |

### The six gates

argocd, forgejo, grafana, longhorn, studio and windmill need **no release**. The
login page posts `session.access_token` to the gate (!1423), and the exchange
returns the same session. What changes is only how kbve.com got it, and
`redirect_to` survives the round trip. This was read and the redirect was tried;
the post to a real gate was not repeated. The browser run of !1423 against all six
is the acceptance test of step 7.

## Steps

One MR each. A step starts when the one it depends on is live.

| # | MR | Releases | Needs |
| --- | --- | --- | --- |
| 1 | `packages/astro`: a `pkce` option on `AuthBridge`, off by default, with the flow id and the `sessionStorage` fallback. Tests: both tab orders, blocked storage, a fragment on a PKCE page is cleared and refused | none | !1483 |
| 2 | The herbmail and job board callbacks spend a `token_hash` by POST, and word a confirmed address without a session | herbmail, jobboard | — |
| 3 | kbve.com: its callback does the same, and the confirm page hands the hash to the site instead of `GET /verify` | kbve-web | 2 live |
| 4 | Pilot: cryptothrone | cryptothrone | 1 |
| 5 | memesh, chuckrpg, arpg, psx, rareicon web, discordsh: one MR each | one each | 4 live for a week |
| 6 | herbmail, then jobboard with the shared storage key | herbmail, jobboard | 3, 4 |
| 7 | kbve.com, both bridges, with the !1423 gate run | kbve-web | 3, 5, 6 |
| 8 | `bevy_supa` and `erust`: secret, challenge and exchange. Then the desktop app and the rareicon game | desktop, rareicon game | none of the above |
| 9 | PKCE becomes the only flow in `AuthBridge`; the option and `takeTokenFromUrl`'s token half go | with each site's next release | 7 |
| 10 | Older sessions are ended, if the owner agrees | a dbmate migration | 7, 8 |

kbve.com goes last among the sites because it carries the gates and staff access.

Step 10 covers the sessions that exist when it runs. An installed desktop app or
game keeps the old flow until it is updated, so sessions started from one after
step 10 are not covered. Step 10 therefore waits until the updates have reached
people, or the owner accepts that gap.

**Each site's check before release:** every provider button, two tabs in both
orders, a refused consent, a return to the page asked for, and the count of
tokens in the saved history (0). herbmail, the job board and kbve.com add
confirmation, reset and new link, each opened in a second browser.

## Going back

- **Any site, steps 4 to 7:** release it with the option off, or put the image
  before it back. Stored sessions are the same in both flows, so nobody is
  signed out.
- **During a switch, either way:** someone at the provider when the site changes
  comes back to a page that expects the other flow. They are not signed in and
  have to press the button again. The window is one sign-in long.
- **Step 3:** put kbve-web back alone. Mails already sent keep working, as the
  template does not change.
- **Step 2 is not put back while step 3 is live.**
- **Step 8:** an installed app keeps the flow it was built with. GoTrue serves
  both, so old and new versions work side by side.
- **Step 9:** the option is gone, so a site goes back only by putting an earlier
  image back, one from before its step 9 release.
- **Step 10 cannot be undone.** People sign in again.

## What this does not fix

- GoTrue still answers a client that asks for the old flow. No setting was found
  that turns it off, so step 9 is what keeps it out of our code.

## Not tested

Production, the real providers, the captcha, the access token hook, the desktop
app and the rareicon game, browsers other than Chromium, phones where a provider's
app returns to a different browser (PKCE would refuse that one), and history sync
between devices.

## Questions for the owner

1. **Go ahead with PKCE for every client, in this order?** Recommended: yes.
   Steps 1 to 4 are small and prove it on one quiet site.
2. **After a confirmation, sign the person in on their site, or ask them to sign
   in?** Recommended: sign them in, as today. It costs step 2; asking would let
   step 3 go first.
3. **End older sessions once, after step 8?** Recommended: yes, for some of them.
   Which ones, and why, is in #531.
4. **Set an inactivity limit on sessions?** Recommended: 30 days, as its own
   change after step 7. People away for longer sign in again.
5. **Confirm the access token lifetime.** How to read it, and what to do with the
   answer, is in #531.
