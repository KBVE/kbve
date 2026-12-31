---
audited: 2026-12-22
status: partial
issues: [116]
---

# Steam sign-in through GoTrue

Tracked in [#116](https://gitlab.com/kbve/workspace/-/work_items/116).

A Steam player gets a Supabase session, so the forum, profile, metrics and the
door all know them the way they know a Discord or GitHub player. Today the door
alone knows a Steam player (`apps/rareicon/server/src/steam.rs`), by steamid,
and nothing else on the platform does.

## Why a bridge

GoTrue has no Steam provider, and Steam's web sign-in is OpenID 2.0, which no
GoTrue provider speaks. What GoTrue does have, at the v2.199.0 we run
(`kube/auth/manifests/supabase-gotrue-auth.yaml`), is custom OIDC providers:

- Rows in `auth.custom_oauth_providers`, made through the admin API at
  `/admin/custom-providers` with the service role. `GOTRUE_CUSTOM_OAUTH_ENABLED`
  defaults on and `MAX_PROVIDERS` 0 is no limit.
- Each one usable for the redirect flow (`/authorize?provider=custom:steam`)
  and for the `id_token` grant (`/token?grant_type=id_token`,
  `provider: custom:steam`) -- `internal/api/token_oidc.go`.
- `email_optional` per provider. Steam gives no email.

So the bridge is a small OIDC issuer that vouches for a steamid it has verified
itself, and GoTrue trusts it like any other issuer.

## The bridge: `services/steam-oidc`

One Rust service, its own deployable (a service, by audience), behind
`steam.kbve.com` or a path on `auth.kbve.com`.

- `/.well-known/openid-configuration`, `/jwks.json`: RS256 or ES256 keys, the
  private half from an ExternalSecret.
- **Web flow.** `/authorize` redirects to Steam's OpenID 2.0 login with
  `openid.return_to` back at the bridge; the callback is checked with
  `check_authentication` against `steamcommunity.com/openid/login`, then the
  bridge issues a code. `/token` trades the code for an `id_token`
  (`sub = steamid`, `name`, `picture` from `GetPlayerSummaries`). `/userinfo`
  for the same claims.
- **Game flow.** `/ticket` takes a hex Web API ticket the client makes for the
  bridge alone (`GetAuthTicketForWebApi("kbve-steam-oidc")`, not the door's
  `"rareicon"`, or a ticket sent to the door could be replayed here for a
  session) and verifies it with `AuthenticateUserTicket`, through
  `crates/steam_webapi`, which the door links too. It answers with an
  `id_token`, which the client hands to GoTrue's `id_token` grant for a session
  with a refresh token.
- **Nonce.** The client keeps a random nonce and sends `/ticket` its SHA-256 in
  hex. The bridge copies that into the `id_token`, and GoTrue is given the raw
  one and hashes it itself. No nonce on either side also passes, so `/ticket`
  refuses a call without one.
- `STEAM_WEB_API_KEY` from the existing `rareicon-steam` secret, copied into
  the bridge's namespace by ExternalSecret.

## GoTrue

- Register the provider once with the admin API: identifier `custom:steam`,
  type oidc, issuer = the bridge, client id and secret for the web flow,
  `email_optional: true`, `skip_nonce_check: false` (the game flow passes a
  nonce through `/ticket`).
- Kept as a script under `tools/` that reads the service role key from the
  cluster, so the row can be made again on a fresh database. It is data, not
  config, so nothing in the manifest changes for it.
- `GOTRUE_SECURITY_MANUAL_LINKING_ENABLED=true`, so a player already signed in
  with Discord or GitHub can link Steam rather than get a second account.

## The game and the door

- The client trades its ticket at the bridge, then the `id_token` at GoTrue,
  and knocks with the Supabase token like any signed-in player. The door's own
  `steam_ticket` path stays as the fallback while the bridge is new, then goes.
- **Identity across the change.** A Steam player today is keyed by steamid
  (`identity::steam_key`); a Supabase player by user id. The door has to map a
  Supabase user whose identity is `custom:steam` back to the steamid key, or
  every Steam player loses their body on the day it ships. That mapping is
  the one piece to test before anything else.

## Order

1. Lift ticket verification out of `steam.rs` into a shared crate. Done:
   `crates/steam_webapi`.
2. `services/steam-oidc` with the game flow only (`/ticket`, discovery, JWKS),
   deployed, provider registered. Verified with a ticket from the demo build.
3. Client switch plus the door's steamid mapping, behind the existing
   fallback. Paired server and web release.
4. The web flow and a "Sign in with Steam" button on rareicon.com and kbve.com.
5. Manual linking on, and the door's own `steam_ticket` path removed.

## What GoTrue does (read at v2.199.0)

Paths are under `internal/` in `supabase/auth` at that tag. Read from source,
not yet tried against a running GoTrue.

- **`email_optional` holds in the `id_token` grant.** The grant takes it from
  the provider row (`api/token_oidc.go:157`) and passes it to the same
  `createAccountFromExternalIdentity` the redirect flow uses (`:339`). With it
  on and no email, the confirmation step is skipped (`api/external.go:432`) and
  a session is issued. With it off, the player is refused with
  `provider_email_needs_verification`.
- **`sub` lands in three places.** `auth.identities.provider_id`
  (`models/identity.go:49`), `identities.identity_data.sub`, and the user's own
  `user_metadata.sub` (`api/signup.go`, `api/external.go:414`). It is not in
  `app_metadata`, which gets only `provider` and `providers`
  (`models/user.go:262`).
- **`user_metadata` is the player's to edit**, through `PUT /user` with `data`.
  A steamid read from there lets one account take another's body. `app_metadata`
  and `identities` are not: `PUT /user` refuses `app_metadata` from anyone but an
  admin (`api/user.go`), and `(provider_id, provider)` is unique.
- **The issuer has to be public.** Registration wants HTTPS and a hostname that
  does not resolve to a private address (`utilities/url_validator.go:17`), and
  fetches discovery on the spot, so the bridge is up before the provider row.
  The `id_token` grant ignores `discovery_url` and reads
  `{issuer}/.well-known/openid-configuration`.
- **Manual linking off does not close every door.** The flag guards
  `/user/identities` (`api/api.go:297`), but the `id_token` grant's
  `link_identity` is not behind it (`api/token_oidc.go:221`). A signed-in player
  can link Steam as soon as the provider is enabled.

## Where the door reads the steamid

Options, for the owner to pick:

1. **A `steam_id` claim from the access-token hook (recommended).**
   `public.custom_access_token_hook` already runs for every token and adds
   `kbve_username`, which the door reads. It would add `steam_id` from
   `auth.identities.provider_id` where the provider is `custom:steam`, and strip
   any inbound one, as it does `owned_guilds`. The door gains no secret and no
   network call. Cost: one dbmate migration, on a function every sign-in runs.
2. **The door asks for the user's identities with the service role.** No
   migration, but the game server then holds a key that can do anything to any
   account, and each knock waits on GoTrue.
3. **The bridge writes the steamid into `app_metadata`.** Also needs the service
   role, now in the bridge, and the user exists only after the first token is
   issued, so the first knock has no steamid.

A second choice goes with it: whose body a player gets when they signed up with
Discord and linked Steam later, since both keys may own one. Recommended: the
claim is set only when `custom:steam` is the user's oldest identity, so linking
never moves anybody off the body they are playing.

Tests that go with the door's half: a token whose `user_metadata` names a steamid
and carries no `steam_id` admits as `Identity::account`; one with the claim
admits under `steam_key(steamid)`.

## Only the user can do

- The DNS name for the bridge.
- Which of the options above the door reads the steamid by.
