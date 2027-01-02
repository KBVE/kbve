# rareicon on Steam: builds and depots

The desktop client ships twice, the same three builds each time:

- **RareIcon 2238370**, the app the beta keys (package 802527) grant.
  `STEAM_APP_ID=2238370` uploads to its depots: 2238371 Windows, 2238373 Linux,
  2238372 macOS.
- **The demo, 3791950**, free to anyone, and the default. Its depots are below,
  the same ones the Unity and Unreal clients went up under.

| Platform     | Depot   | Built by                        | Depot holds                                |
| ------------ | ------- | ------------------------------- | ------------------------------------------ |
| Windows x64  | 3791951 | GitHub, `windows`               | `rareicon.exe`, `steam_api64.dll`          |
| Linux x86_64 | 3791952 | GitHub, `linux`                 | `rareicon`, `libsteam_api.so`              |
| macOS arm64  | 3791953 | GitHub, `macos`                 | `rareicon.app` (with `libsteam_api.dylib`) |

Nothing else ships. The art (`pack`) and the locales are compiled into the
binary. The Linux binary finds its library through an `$ORIGIN` rpath and asks
for no newer glibc than 2.31, the Steam Linux Runtime's. The Windows one links
the C runtime statically and opens no console.

## Shipping a build

GitHub does it, in `.github/workflows/rareicon-steam.yml`:

1. A release to `main` that bumps `apps/rareicon/game/version.toml` builds all
   three depots: Linux and Windows in our build image, macOS on GitHub's Mac.
2. It waits for an approval in the `steam-prod` environment.
3. `server-agrees.sh` asks the live server which protocol it speaks and stops the
   upload if this build speaks another, because every player would be turned away.
   Put the server live first, then run the failed job again.
4. Both apps, 2238370 and the demo, get the build, and it goes live on `default`
   through the Partner Web API (steamcmd may not set `default` itself).

Builds are kept for three days, so approve within that time or run it again. A
Steam build is all its depots at once, so `upload.sh` refuses fewer than three
unless `STEAM_PARTIAL=1`.

Run the workflow by hand on `main` to choose what happens to the builds: `nothing`
only builds, `preview` logs in and has Steam check them without uploading, and
`live` is a release, with its approval. A pull request that changes the workflow
or these scripts builds all three and uploads nothing.

The login is in the `steam-login` environment, which only `main` may use:

| Secret                       | Value                                              |
| ---------------------------- | -------------------------------------------------- |
| `STEAM_LOGIN_ENV_USERNAME`   | the builder account                                |
| `STEAM_LOGIN_ENV_CONFIG_VDF` | its saved login, set by `moon run steam:login`     |
| `STEAM_LOGIN_ENV_WEB_API_KEY` | the publisher key, which sets a build live         |

By hand, from the Mac:

```sh
bash apps/rareicon/game/steam/fetch.sh <run id>   # a run's builds into dist/steam/
STEAM_APP_ID=2238370 STEAM_BUILDER_USER=<account> moon run rareicon:game-steam-upload
```

Windows also builds on the Mac (`game-dist-windows`, with cargo-xwin at the
versions in `tools/xwin.sh`). Linux
does not: `wayland-sys` needs a Linux sysroot to build against.

`apps/rareicon/game/assets.pak` has to exist first: `art.sh` fetches the published
one, and `moon run rareicon:game-assets` packs it where the art is.

## Logging in

```sh
moon run steam:login         # logs steamcmd in here, then gives CI that login
moon run steam:login-check   # tests the login saved here, changes nothing
```

It asks for the password and Steam Guard code only when this machine has no
saved login, and puts that one account's login in `STEAM_LOGIN_ENV_CONFIG_VDF`. The login
expires. The daily `steam-login-watch` workflow logs in with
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
