# rareicon on Steam: builds and depots

The desktop client ships twice, the same three builds each time:

- **RareIcon 2238370**, the app the beta keys (package 802527) grant.
  `STEAM_APP_ID=2238370` uploads to its depots: 2238371 Windows, 2238373 Linux,
  2238372 macOS.
- **The demo, 3791950**, free to anyone, and the default. Its depots are below,
  the same ones the Unity and Unreal clients went up under.

| Platform     | Depot   | Built by                        | Depot holds                                |
| ------------ | ------- | ------------------------------- | ------------------------------------------ |
| Windows x64  | 3791951 | CI `rareicon-game-dist-windows` | `rareicon.exe`, `steam_api64.dll`          |
| Linux x86_64 | 3791952 | CI `rareicon-game-dist-linux`   | `rareicon`, `libsteam_api.so`              |
| macOS arm64  | 3791953 | the Mac, `game-dist-macos`      | `rareicon.app` (with `libsteam_api.dylib`) |

Nothing else ships. The art (`pack`) and the locales are compiled into the
binary. The Linux binary finds its library through an `$ORIGIN` rpath and asks
for no newer glibc than 2.31, the Steam Linux Runtime's. The Windows one links
the C runtime statically and opens no console.

## Shipping a build

GitLab does it. A push to `main` that bumps `apps/rareicon/game/version.toml`
builds all three depots, Linux and Windows on the cluster and macOS on the Air,
and `rareicon-steam-upload` sends them as one Steam build to 2238370 and to the
demo. Any other change to the game offers the same jobs behind a click.

With `STEAM_WEB_API_KEY` set, each build goes live on `default` through the
Partner Web API's `SetAppBuildLive` (steamcmd may not set `default` itself);
without it, the build is live nowhere until set by hand in *SteamPipe →
Builds*. `STEAM_BRANCH` names another branch for one run. A Steam build is all its depots at once, so the
upload waits for all three, and `upload.sh` refuses fewer unless
`STEAM_PARTIAL=1`.

The upload needs two protected CI variables, and does not appear without them:

| Variable             | Value                                                       |
| -------------------- | ----------------------------------------------------------- |
| `STEAM_BUILDER_USER` | `kbvesteam`                                                 |
| `STEAM_CONFIG_VDF`   | base64 of a logged-in steamcmd's `config/config.vdf`, masked and hidden |
| `STEAM_WEB_API_KEY`  | the publisher key, masked and hidden; optional, sets builds live |

By hand, from the Mac:

```sh
moon run rareicon:game-steam-fetch                # CI's linux + windows into dist/steam/
moon run rareicon:game-dist-macos
STEAM_APP_ID=2238370 STEAM_BUILDER_USER=kbvesteam moon run rareicon:game-steam-upload
```

Windows also builds on the Mac (`game-dist-windows`, with cargo-xwin at the
versions in `tools/xwin.sh`). Linux
does not: `wayland-sys` needs a Linux sysroot to build against.

`apps/rareicon/game/assets.pak` has to exist first: `moon run
rareicon:game-assets` where the art is.

## Logging in

```sh
moon run steam:login         # logs steamcmd in here, then gives CI that login
moon run steam:login-check   # tests the login saved here, changes nothing
```

It asks for the password and Steam Guard code only when this machine has no
saved login, and puts that one account's login in `STEAM_CONFIG_VDF`. The login
expires. CI's daily `steam-login-watch` job (`tools/steam/ci.yml`) logs in with
it and turns red once Steam warns of the date, about nine days ahead; run
`steam:login` then.

## macOS signing

Unset, `dist.sh` signs `rareicon.app` ad hoc. That is enough for Steam: it
does not quarantine what it installs, so Gatekeeper never checks for
notarization, and Apple Silicon only needs some signature. A Developer ID is
for outside Steam:

```sh
export APPLE_SIGNING_IDENTITY='Developer ID Application: <name> (<team>)'
export APPLE_NOTARY_PROFILE=rareicon   # xcrun notarytool store-credentials rareicon ...
```

Signing with an identity uses the hardened runtime and `entitlements.plist`,
which lets the Steam overlay in.

## Items

Not live. What exists is the path from a row to a Steam item, with Steam at
neither end of it yet.

A Steam item is a `docs/itemdb` row tagged `rareicon` whose `type_flags` carry
`COSMETIC` (`0x80000`, so `524288` added to the row's flags). Its itemdef id is
the row's `key`. A cosmetic row may not fight, feed or carry: `rareicon_world`
tests each one for that, because a Steam item can be traded for outside the
game.

```sh
moon run kbve-registry:generate     # after adding the row
moon run rareicon:game-itemdefs     # rewrites steam/itemdefs.json
```

`itemdefs.json` is the schema Steamworks takes under *Community → Inventory
Service*; `game-test` fails when it is behind the tables. The server reads a
player's cosmetics and grants one through `IInventoryService`
(`server/src/steam/inventory.rs`), with the publisher key it already verifies
tickets with. Nothing calls either.

Still to do, in the order it is needed:

- A first cosmetic row, and a public `https://` address for its picture: Steam
  fetches `icon_url` itself, and a row without one has no icon there.
- Upload `itemdefs.json` to 2238370. An inventory belongs to one app, so the
  demo (3791950) holds nothing unless the file goes up there too, with its
  `appid`.
- The publisher key needs the Economy permission for `AddItem`.
- A rule for when the server grants, and the session asking `holds` at the
  door so a body can wear what its player owns.
- The client: 0.13 of `steamworks` wraps none of `ISteamInventory`, so asking
  there is raw bindings. The server already knows the answer, and the client
  may never need to ask Steam itself.

## In Steamworks

Before the first Bevy build goes live on a branch, check on app 3791950:

- **Launch options**, in *Installation → General*. The previous clients'
  executables are not these: Windows `rareicon.exe`, Linux `rareicon`, macOS
  `rareicon.app`.
- **Depot 3791953** is *macOS, arm64* (there is no Intel build).
- **Publish** after changing either; neither is real until then.
