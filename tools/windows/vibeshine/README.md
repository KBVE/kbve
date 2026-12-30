# vibeshine

Vibeshine 2.18.9 (a Sunshine fork) is the game-stream host behind kbve.com's
browser player. It runs on the stream host (`desktop-c`, `10.200.0.4` in the
example plan of the [hosts](../README.md#hosts)) as `SunshineService` from
`C:\Program Files\Sunshine`. Its web UI is `https://localhost:47990`, with a
self-signed certificate. It encodes on the host's GPU (H.264, HEVC and AV1).

| Script            | Does                                                                                                                                                                                            |
| ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `tokens.ps1`      | Asks for the Vibeshine admin login, mints the two scoped tokens, checks them, and reseals the `vibeshine-config` SealedSecret manifest ([Tokens](#tokens)). `moon run windows:vibeshine-tokens` |
| `firewall.ps1`    | _admin._ Restores the firewall split below. Rerun after a Vibeshine update. `-Allowed` names the networks TCP answers.                                                                          |
| `wow.ps1`         | _admin._ Adds the WoW Forever app beside the others. See [WoW](#wow).                                                                                                                           |
| `reset-login.ps1` | _admin._ Forgets a lost admin login so the web UI offers to create one. Backs up the state file first.                                                                                          |
| `lock-status.ps1` | _admin._ Read-only. For "it logged me out": the sleep, lock and sign-in settings, and a timeline of sign-outs, sleeps and stream ends over the last three days (`-Days`).                       |

## WoW

`WoW Forever` is one of Vibeshine's apps, beside Desktop and the rest, for
Battle.net's WoW Forever (product `wowf`, in
`C:\Program Files (x86)\World of Warcraft\_forever_`). `wow.ps1` copies
`wow-forever.ps1` to `C:\ProgramData\kbve\vibeshine`, adds or replaces that
one entry in `apps.json` (the old file stays beside it as a `.bak`), and
restarts `SunshineService`.

Starting the app runs `wow-forever.ps1` for as long as the session lasts. It
starts Battle.net if it is down, waits 45 seconds, selects the game with
`--exec="launch wowf"`, fits Battle.net's window to the display, and clicks
Play. Only Play logs WoW in: `--exec` never launches, and starting `Wow.exe`
with Battle.net's own arguments stops at the login screen. Play sits 167 px
in and 110 px up from the window's bottom-left on Battle.net 1.60; if an
update moves it, fix `$play`. The click needs the desktop unlocked, and
Battle.net must be logged in.

Before each launch the script sets WoW's `Config.wtf` for streaming.
Vibeshine streams a whole display, not a window, so `gxWindow` and
`gxMaximize` make WoW windowed fullscreen, filling the stream's virtual
display. The GPU both renders and encodes, so `maxFPS` holds WoW to the
stream's 60 fps, and `vsync` is off to save a frame of lag. `maxFPSBk` is
also 60, so WoW keeps its rate when it is not the focused window. The
quality preset is left to the player.

Once WoW is up it minimizes
Battle.net and brings WoW to the front, restores WoW whenever it finds it
minimized, and clicks Play again if WoW is gone for 90 seconds after a crash
(a nonzero exit code). Quitting the game exits cleanly, which ends the app;
kbve.com's player notices within five seconds and ends its stream rather
than show the bare desktop. Quitting the app from the player runs
`wow-forever.ps1 -Stop`, which closes WoW; vibeshine waits one second
(`exit-timeout`) for the script, since it answers nothing while it waits. A
viewer who only disconnects leaves WoW running for the next. Its log is `wow-forever.log`
beside it.

## Firewall

TCP (47984, 47989, 47990, 48010) answers only the networks in `-Allowed`, or
in `VIBESHINE_ALLOWED` (comma separated) when `-Allowed` is not passed: the
LAN and the WireGuard range, so kbve's pod reaches it over wg0. There is no
default, and the script stops until it is given some (the example plan's would
be `192.0.2.0/24` and `10.200.0.0/16`). UDP for `sunshine.exe` is open to any
network, because WebRTC media goes straight between the browser and this PC
rather than through the cluster. There is no TURN relay, so a viewer behind
symmetric NAT or CGNAT cannot connect.

## Tokens

kbve's backend uses two scoped API tokens from the `vibeshine-config`
SealedSecret, never the admin login:

- `webrtc-token` covers every `/api/webrtc/*` route, which is the player's
  session, offer/answer and ICE calls.
- `api-token` covers `GET /api/apps`, `GET /api/session/status` and
  `POST /api/apps/close` for the player, plus the dashboard's host panel:
  `GET /api/host/info`, `GET /api/host/stats`, `POST /api/restart` and
  `POST /api/display/terminate_virtual`.

To rotate them, run `tokens.ps1`, commit the resealed file, then revoke the
old pair under Clients → API Tokens
(`https://localhost:47990/clients?sec=tokens`; the bare `/api-tokens` path
returns 404).

Sealing is offline against the controller's public certificate, so the machine
needs no cluster access. `tokens.ps1` reads the certificate from `-Cert` (or
`VIBESHINE_SEALED_CERT`; default `kube/sealed-secrets/pub-cert.pem` under the
repo root) and reseals the manifest named by `-File` (or
`VIBESHINE_SEALED_FILE`; default `kube/kbve/manifests/vibeshine-sealedsecret.yaml`).
It stops before the login, minting nothing, when either file is missing. The
controller renews its key yearly and keeps the old ones, so re-fetch the cert
from a machine with cluster access about once a year.
