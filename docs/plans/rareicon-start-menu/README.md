---
audited: 2026-11-26
status: partial
issues: [113]
---

# rareicon start menu and options

Tracked in #113.

A start menu before the world, and an options panel. Asked for by the user
2026-11-01.

## Where it stands

- How to play is decided once, while the app is built. `NetPlugin` adds
  `host::HostPlugin` when `host::wanted()` holds and `connect::ConnectPlugin`
  when `net::wanted()` does, and never both. Both call `connect::client`,
  which adds lightyear's client group, so they cannot be added side by side
  as they are.
- Natively the environment decides. `RAREICON_SERVER` or `RAREICON_TOKEN_URL`
  dials. Otherwise a `host` build hosts and a `steam` build dials the live
  door (`net::live`, `admission::LIVE_DOOR`).
- In a browser `play.astro` already is a start menu: renderer, Online or
  Offline, Gore, sign-in and language, all asked before the module is
  fetched. It writes `rareicon:server-url` and `rareicon:token-url` only for
  Online, and the module reads them once. Switching means reloading with
  another `?net=`, and the renderer cannot be switched in-module at all.
- The world builds the same ground whichever way is chosen. The network
  waits for it (`world::ground_ready`) in both paths.
- Settings a player can already feel:
  - `Gore` (`actor::blood`): the page's pick, kept as `rareicon:gore`;
    `RAREICON_GORE=off` natively.
  - Zoom (`actor::camera::PixelZoom`): the wheel picks a stop, and
    `RAREICON_ZOOM` sets the first one.
  - Vsync (`RAREICON_VSYNC=off`): native only, read once in `main.rs`.
  - Scale (`RAREICON_SCALE`): a window scale-factor override, native only.
  - Language (`RAREICON_LANG`, `rareicon:lang`): only English has a
    `game.rareicon.json`, so there is nothing to pick yet.
  - Nothing persists natively. The browser keeps `rareicon:gore`,
    `rareicon:lang` and the guest secret in the page's storage.

## Design

### The way in is a state

```rust
#[derive(States)]
enum Way { Choosing, Alone, Realm }
```

`crate::front` holds it. It is declared without `net` so the UI needs no
`#[cfg]`.

- `front::decided()` is worked out once per process. `Some(way)` means
  something already said how to play: the app starts in that state, and the
  menu is never raised. `None` means the app starts in `Choosing`.
- When nothing overrides, the way is `net::fallback()`. That is today's rule
  moved, not copied: `host::wanted()`, then `net::wanted()`, else the offline
  copy.
- **Both paths are built, and only the chosen one runs.** On every path
  except the browser's hostless one, `NetPlugin` adds the lightyear client
  once. `HostPlugin` and `ConnectPlugin` then add only their own systems:
  - host: `host`, `say_hello` and `on_accepted`, run in `Way::Alone`;
  - connect: `connect`, `say_hello`, `on_accepted` and `watch`, plus the
    admission set and herbmail's switch, run in `Way::Realm`.
- `Status` is set on entering a way: `Dialing` for `Alone`, `Asking` for
  `Realm`. The connection notice is not drawn while `Choosing`.
- The browser's hostless path (`host::apart()` false) runs the server inside
  the client's app. It stays decided while the app is built, which is fine
  because a browser always arrives decided.
- `Online` is inserted whenever `net` is on and a server is wanted. That is
  every way a menu can lead to, so `actor::player` never spawns a local body
  under the menu.

### What waits for the choice

Only the network. The ground, chunks, rehearsal and warm jobs start at once
and build behind the menu, which gives the menu time the player would
otherwise spend waiting under the cover. Nothing walks: no body exists until
the server sends ours, and `GameSet::Input` sees no keys while the menu or
the options are up.

### Overrides: nothing unattended meets a menu

The menu is raised only when all of these hold:

- the build is native and has `net`, so there is a choice to make;
- no `RAREICON_*` variable is set, other than identity
  (`RAREICON_ACCESS_TOKEN`, `RAREICON_GUEST_SECRET`) and `RAREICON_PLAY`.
  This covers soak, shot, ride, hitch log, map shot, lab, `SERVER` and
  `TOKEN_URL`. Every scripted run sets at least one, and each keeps today's
  behaviour;
- `RAREICON_PLAY` does not decide. `alone` or `realm` skips the menu that
  way, and `menu` raises it despite other variables.

In a browser the page has always decided: `rareicon:server-url` present means
`Realm`, absent means `Alone`, as `net::wanted()` reads it today. The page's
own menu is the browser's start menu, and a second one in the canvas would
be the same decision twice. The in-game Options panel still runs there.

### Mode choices

The front page lists Game Mode, Options and Quit. Game Mode opens a second page
with the ways to play and Back; Escape also returns.

| Choice | Offered when | What it does |
| ------ | ------------ | ------------ |
| Game Mode | always | opens the ways to play |
| Solo (offline) | `host` | `Way::Alone`: the server on its own thread, as today |
| Lobby | native `steam` | hosts as `Way::Alone` with `Hosting`, and opens a friends-only lobby; an accepted invite is `Way::Lobby`. See `net::lobby` |
| Realm | `net` | `Way::Realm`: admission and dial. Unnamed, the door is the live one, `https://wss.rareicon.com/token`, for every build reached through the menu |
| War Sim | listed always, open with `host` | hosts as `Way::Alone` with `WarSim`. See `docs/plans/rareicon-war-sim` |
| Back | on the modes page | returns to the front page |
| Options | always | the options panel over the menu |
| Quit | native | `AppExit::Success` |

### Options

It is an overlay, and `ui::options::Showing` says whether it is up. It is not
a `Way`, so closing it returns to whatever is underneath, menu or world,
untouched.

- **Opened** from the menu's Options button. In game, Escape opens it when
  nothing else would take that Escape: no window, map, bench, lock or
  conversation open, and no typing. It is asked in `PreUpdate`, after the
  menus that answer Escape first, so every other Escape reader sees the same
  frame it saw before.
- **Closed** by Back, or by Escape.
- **While it is up**, `GameSet::Input` is hushed: keys and buttons are
  released, as `Typing` does, and `PointerOverUi` holds. Nothing pauses.
  Online the world cannot, and hosting it is the same server. Closing hands
  input straight back.
- **Rows:** only settings that exist and take effect live.
  - Zoom: the stop `PixelZoom` eases to.
  - Gore: `Gore`.
  - Vsync: the window's present mode. Native only.
- **Persisted** by `crate::settings`:
  - natively, as a JSON map in `<config dir>/rareicon/settings.json`
    (`dirs::config_dir`), written off the frame;
  - in a browser, as `rareicon:<name>` in the page's store, where
    `rareicon:gore` already lives.
- **Read** in one order everywhere: an override (`RAREICON_<NAME>`, or the
  page's `rareicon:<name>` tag) first, then the kept value, then the default.

### Touch

Menu and options buttons are `Pressable`, so a tap presses them. While either
overlay is up, `touch::claim` gives every finger to the pointer, so the pads
under a full-screen menu do not take its taps. A phone has no Escape, so
opening Options in game needs a button of its own. That is deferred, and
phones play in the browser anyway, where the page asked the settings first.

## Second pass: the menu is the loading screen

The first pass worked and looked unfinished. The user judged it flat and
unstyled, with a dead background and a second load after choosing. What
changed:

- **Flyover.** `flyover::Flyover` drifts the view in a slow ellipse round
  where play opens (`spawn_at`). It is 14 by 9 tiles, a lap is 140s, and it
  shows the hour it is. `iso::follow` reads it in place of the player, and it
  never writes `CameraAnchor` or the player. `world::Watched` streams chunks
  and towns round it while nobody stands in the world, so what play opens on
  is built while the player chooses. Play's camera, which draws the HUD, is
  off while the flyover holds the view. The menu and the options are drawn by
  `ui::start::MenuCamera`.
- **Warming.** The ground, towns, roads and sites round the spawn stream in
  behind the menu. The rehearsal, the routes and the hails already start at
  boot. The watch, which a hosted world's first tick needs, is started when
  the menu rises. The cover waits on the watch only in `Alone`.
- **Cover.** `world::ready` publishes `Preparing`, shown at the foot of the
  menu: "preparing the world...", then "the world is ready". The cover now
  also waits for a chosen way and an arrived body.
- **Transition.** Picking a way slides the panel off and fades the shade over
  0.45s. Once the cover lifts, the view glides 1.6s onto where play's camera
  already stands, then play's camera, and the HUD with it, comes back. A
  player who arrives far off (a signed-in home elsewhere) is cut to.
- **Style.** Brass on ink, read in parchment, from the brand palette. The
  wordmark is styled text, since no wordmark art exists yet
  (`web/astro/public/branding` is empty). The shade is drawn as strips,
  because bevy's gradient stepped its alpha.
- **Keyboard.** W/S or the arrows move the focus, and Enter or Space takes
  it. The pointer moves the focus. The lobby can take focus, wears a "coming
  soon" tag, and says why when taken.
- **Options.** Grouped into View, Display and Content. Zoom is a stepped
  slider, the others are switches. W/S, A/D, Enter and Esc work it.
- **Unattended runs** (`dev::menu`): `RAREICON_FRAME_SHOT` draws the whole
  frame into a picture rather than the window. A covered or sleeping display
  hands the window shot back black, which is why the first pass's capture
  was. `RAREICON_MENU_FOCUS`, `_OPTIONS`, `_PICK`, `_FOR` and `_LOBBY`,
  and `RAREICON_WINDOW`, drive these runs. They hear no keys and take no
  focus: one run picked up a keystroke meant for another window and joined
  the live realm.

- **Keys under the panels.** While the menu or the options are up, the keys
  drive them and nothing else. `options::hush` releases every key in
  `PreUpdate`, after the panels read them and after touch's stick. That is
  before lightyear's `FixedPreUpdate` tick, so `net::intent::read_keys` sees
  nothing held. `net::intent`'s tests send window `KeyboardInput` through
  bevy's input path into `read_keys`, and assert that nothing is asked while
  W, S and D are held under the options, and that W walks once they shut.
  `RAREICON_MENU_KEYS` taps real keys in an unattended run and logs the focus
  after each.

Measured on the M4, from picking a way to the cover lifting:

| | before (decided at launch) | after (picked from the menu at 16s) |
| --- | --- | --- |
| Alone | 5.87s | 0.63s |
| Realm, live door | 5.16s | 1.22s (the door and the join) |

## Third pass: a face, and a subject

- **Faces.** The site's own: Playfair Display for titles and headings
  (`theme::display`), Lora for everything else. Both are SIL OFL 1.1 and
  built into the binary from `game/src/ui/fonts`, licences beside them.
  Lora takes bevy's default font handle, so every `TextFont` left at its
  default is set in it. They have the glyphs FiraMono lacked, so the strings
  use "…", "—" and "·" again.
- **Subject.** The flyover looks at the gate north of the spawn (its ring,
  banner, paving and cart, with the houses past it), set right of the middle
  so the panel does not cover it, and drifts a tile or so round it.
- **Frames.** The menu is render-bound: over-budget frames are almost all in
  the render schedule (instance buffers, clustering, the camera driver), not
  in any menu system. The one large main-thread cost is the first frame
  (`iso::follow`, `cart::lean` and animation each ~0.6s at once, under the
  cover), which looks like a shared cold start rather than the menu.

## Phases

1. **Menu, way, options shell.** The state, both paths dormant until chosen,
   overrides, the menu with Steam Lobby disabled, the Options panel with zoom,
   gore and vsync, native and browser persistence, i18n keys, and tests for
   the flow.
2. **Steam Lobby.** Steamworks P2P and lobbies. `Way::Lobby` arrives with
   them, and the button is enabled then.
3. **Later.**
   - Language, once a second `game.rareicon.json` exists. It needs live
     re-texting of spawned UI, which nothing does today.
   - Scale (`RAREICON_SCALE`) as a setting. Changing the scale factor live
     resizes the native window, and that needs trying on each platform first.
   - Key rebinding: `input::Bindings` has the seam, and `ui::help` already
     reads it.
   - An in-game Options button for touch.
   - Back to the menu from the world. That means tearing down a session,
     which `connect::hang_up` half does, and stopping the host thread, which
     nothing does.

## Open questions

- Should `game-dev` keep raising the menu? It is attended, so it does for
  now; `RAREICON_PLAY=alone` skips it.
- Should a browser get the in-canvas menu after all? It would need the
  page's renderer and sign-in picks moved into the game, and the page's
  version check (`/version` against `build.json`) with them.
- Should picking Realm in a non-Steam desktop build go to the live door, or
  to a local server? The live door is chosen, because a player has no local
  server. A dev names one with `RAREICON_SERVER`.
