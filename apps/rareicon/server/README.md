# rareicon-server

The authoritative half of RareIcon. Headless: no window, no renderer, no asset
loading. It owns where everybody is and tells the clients about it.

Built on [lightyear](https://github.com/cBournhonesque/lightyear). The wire it
speaks is `crates/mmorpg_net`'s `dim2` — the same crate `apps/rareicon/game`
links with the same feature, so the two cannot drift apart without one of them
failing to compile.

## Running it

```bash
moon run rareicon-server:dev          # development key, both transports
RAREICON_DEV=1 cargo run -p rareicon-server
```

Then, in another terminal:

```bash
cargo run -p rareicon --features net
```

Against the deployed server, the client is pointed at the door instead of
minting its own token:

```bash
RAREICON_TOKEN_URL=https://wss.rareicon.com/token cargo run -p rareicon --features net
```

The address it then dials comes from inside the token, not from the environment.

## Environment

| Variable | Default | What it does |
| -------- | ------- | ------------ |
| `RAREICON_PRIVATE_KEY` | — | netcode signing key, 32 hex-encoded bytes. Required. |
| `RAREICON_DEV` | unset | Allows the published all-zero key when `RAREICON_PRIVATE_KEY` is unset. Development only. |
| `RAREICON_UDP_PORT` | `5010` | Where the UDP transport listens. |
| `RAREICON_WS_PORT` | `5011` | Where the WebSocket transport listens. |
| `RAREICON_HTTP_PORT` | `7992` | Where the HTTP door listens. |
| `RAREICON_PUBLIC_ADDRS` | — | Comma-separated addresses to write into a minted token: what a client dials, which is not what the pod binds. |
| `SUPABASE_URL` | — | The project a sign-in is verified against. Unset means guests only. `supabase` feature. |
| `SUPABASE_JWKS_URI` | derived from `SUPABASE_URL` | The ES256 key set, when it is not where GoTrue puts it. |
| `SUPABASE_JWT_SECRET` | — | The legacy HS256 signing secret. `JWT_SECRET` is read as well, so the fleet's existing name works. |
| `SUPABASE_JWT_ISSUER` | unchecked | Refuses a token issued by anyone else, when set. |
| `STEAM_WEB_API_KEY` | — | The Steamworks publisher key a ticket is verified with. Unset means steam tickets are ignored. Never logged. |
| `STEAM_APP_IDS` | — | Comma-separated app ids a ticket may come from. Empty means steam tickets are ignored. |

Under Agones (`AGONES_SDK_GRPC_PORT` set), the development key is refused even
with `RAREICON_DEV`. A pod means players who are not the person who set that
flag.

Without `RAREICON_PRIVATE_KEY`, and without `RAREICON_DEV`, the process refuses
to start. That is deliberate. The key signs the `ConnectToken` a client
presents, and the player's identity travels inside one precisely so a client
cannot rename itself — which holds only while the signature is unforgeable. The
development key is thirty-two zero bytes written in `src/listen.rs`, so a server
running on it accepts a token anybody can mint. A server that logged a warning
and carried on is a server nobody notices; a process that will not start is a
deployment that fails before players arrive.

## The HTTP door

A third port, beside the two game sockets.

| Path | Who calls it | What it does |
| ---- | ------------ | ------------ |
| `GET /healthz` | kubelet, and anyone checking a fleet | says the process is up |
| `POST /token` | a client, before opening a socket | mints a signed `ConnectToken` |

Admission is HTTP because a browser cannot put an `Authorization` header on a
WebSocket — a player cannot present a credential on the socket they are trying
to open, so they ask here first.

It also takes the signing key off the client. The game client used to mint its
own token with a key compiled into it, which only ever worked against a server
running on the published all-zero key. Now the key stays server-side and the
client holds one token, for one player, that expires in a minute.

`POST /token` reads optional fields, and the order between them is the whole of
admission:

| Field | Who this is |
| ----- | ----------- |
| `token` | A Supabase access token. Verified against the project's keys; its `sub` is the player's key and its handle is their name. |
| `steam_ticket`, `steam_app` | A hex `GetAuthTicketForWebApi("rareicon")` ticket and the app id the client started Steam with. Verified with `AuthenticateUserTicket` on the publisher key; the steamid is the player's key and their persona is their name. |
| `secret` | A 32–128 character string the client keeps. Hashed with the server key into a guest who comes back as the same guest. |
| none | A new guest, named after the connection and gone when it ends. |

A `token` that does not verify — expired, forged, or a build with no project
configured — falls through to the next field rather than refusing, and so does
a `steam_ticket`: bad, expired, for an app not in `STEAM_APP_IDS`, publisher
banned, or Steam silent for 3s. A session that lapsed while the page was open
costs a player their name, not their evening.

The key travels inside the token's signed `user_data`, so the game server reads
who a player is rather than being told: see `src/identity.rs` for the layout and
the byte that says whether a Supabase account, a steamid or a guest hash filled
the key.

## Sign-in

The `supabase` feature links `jedi::jwks::JwtVerifier`, which accepts both
halves of this project's HS256 → ES256 migration: the legacy shared secret and
the ES256 keys published at GoTrue's JWKS endpoint, refreshed every five minutes
and again on a token naming a key it has not seen. The gate, chat and metrics
verify against the same type, so a token this door rejects is one they reject
too.

Off by default, because the verifier pulls a JWKS fetch and a project to fetch
it from. Without it every caller is a guest, which is what the door did before
there was anybody to sign in.

`SUPABASE_URL` alone is enough. The key set is published unauthenticated, so a
door with only that verifies every ES256 token the project issues; the HS256
secret is for tokens signed before it moved to asymmetric keys, and for the way
back if it ever moves again. Which is why the Fleet sets the URL as a plain
value and leaves the secret optional.

The name comes off the `kbve_username` claim, which a Postgres access-token hook
stamps into the JWT — the same claim the arpg server and kbve-gate read, so a
player has one name everywhere. Anything else that hook adds arrives the same
way, with no second call from here.

## Agones

The `agones` feature links the SDK: `Ready()` once the game sockets are
listening (not at startup — a pod that announces itself before binding gets
routed players it cannot accept), a health ping every 2s, and a watch that exits
the process when the cluster moves the `GameServer` to `Shutdown`.

Superseded by a Fleet update, it tells every player the world is closing for an
update, refuses new tokens a minute later, and leaves with players still on it;
the client knocks again until the new server is up. See
`kube/agones/rareicon/manifests/README.md`.

Off by default, because the SDK talks to a sidecar that only exists in a pod. It
does not panic when there is no sidecar, so the image can still be run by hand
to reproduce a bug.

## Transports

| Feature | Default | For |
| ------- | ------- | --- |
| `udp` | on | native clients |
| `websocket` | on | browsers, which cannot open a UDP socket at all |

Both are on by default, because one process serves both kinds of client from
the same world. A build with neither is a `compile_error!`. The WebSocket
listener speaks plain `ws` and expects TLS to be terminated at the ingress,
which is the shape every other service in this repo has.

## In the cluster

`kube/agones/rareicon/` — a Fleet of one, both lanes: the TCP lanes behind the
Cilium gateway at `wss.rareicon.com`, the datagram lane behind an L4
LoadBalancer. `apps/rareicon/ci.yml` builds the image from
`Dockerfile` (with `--features agones`) and repoints the Fleet at it.

It does not deploy as it stands: the `rareicon-netcode` secret has to be sealed
into the cluster first, and sealing needs the controller's certificate. See
`kube/agones/rareicon/manifests/README.md` for the one command.

## Layout

| File | What it does |
| ---- | ------------ |
| `listen.rs` | opens the sockets and loads the signing key |
| `session.rs` | turns a connection into a character, and takes it away again |
| `movement.rs` | the tick that moves one |

Only the third grows.

## What is authoritative

Positions. A client sends `MoveIntent` — which keys are down — and never a
position. The server integrates that intent against the same numbers the client
predicts with, and the client rolls back when the two disagree. A client that
lies about its keys can walk at walking speed in a direction of its choosing,
which is what a player can do anyway.

Not yet authoritative, and deliberately: collision, terrain, energy, and
casting. Each is a rule the client also has to run to predict correctly, so each
arrives as a matched pair of changes here and in the game — one at a time, which
is what keeps the two in step.
