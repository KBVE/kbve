# GeoAtlas

A companion app for delivery drivers in Houston, Texas, on Godot 4.8. It counts
a shift's miles, reads offers off the Uber Driver screen the driver chooses to
share, says what each is worth, and draws the city without a network.

| Part | Holds |
| --- | --- |
| `core/` | Map formats and index, offer reading, worth, shifts; `bake` makes the map |
| `gdext/` | `core` as Godot classes (`ShiftBook`, `RoadLayer`), and as JNI calls |
| `droid/` | Kotlin service: location, screen capture, ML Kit text, notices |
| `app/` | The Godot project |

Godot stops while another app is in front, so anything that must go on then
belongs in `core/`, called from `droid/`. Both load one `libgeoatlas.so` and
share one session.

## Privacy, which is part of the design

- The network is for sign-in only (`godot/supabase`), and an account is
  optional. Nothing in `core/` or `droid/` opens a connection: shifts, orders,
  location and screen text stay on the phone. The manifest also cuts ML Kit off
  from the service it reports usage through.
- A captured frame is held in memory until its text is out, and never written.
- Android asks the driver before every sharing session. An app that blocks
  capture is left alone; GeoAtlas says it cannot read it.
- A drop-off address is erased when the order ends.

## Building

Once per clone, write the path of Godot 4.8 to `godot/.path` (see
[godot/](../../godot/README.md)). Then:

```bash
moon run geoatlas:editor    # builds the library, opens the editor
moon run geoatlas:drive     # a shift through the real screen, no window
moon run geoatlas:android   # app/export/geoatlas-debug.apk
```

The app also runs on a laptop, for typing orders in and looking at the map. It
has no GPS there and cannot read another app's screen, so it counts no miles and
says so. **Directions** opens the address in the phone's maps app, or on a laptop
in Google Maps in the browser.

Four tabs: **Drive**, **Shifts** with what each earned, **Notes** on restaurants, and
**Account**. On a
keyboard, Tab goes from control to control, Ctrl+Tab and Ctrl+1 to 4 change tabs,
and Escape goes back to Drive.

The start screen shows the map's OpenStreetMap credit for five seconds or until a
tap, and Account, About and credits keeps it with its licence. The road data's
licence asks for both, so neither goes without the other going back on the map.

`drive` runs on data of its own and leaves saved shifts alone.

## Records

Shifts, orders, terms and notes are in `geoatlas.db` in the app's own folder,
through the workspace's [`embeddb`](../../crates/embeddb/README.md) and its
`BackgroundDb`: Godot and the service change what is in memory and go on, and a
thread writes it. A write the disk refuses is tried again, and the app says so
meanwhile. Only leaving the app waits for the disk, two seconds at most. To change
a table, add a step to `MIGRATIONS` in `core/src/store.rs`.

**Account > Name and cars** holds the driver's name and cars, on this device only and
with or without signing in. The car in use sets the cost per mile, and a shift keeps
its car and cost, so changing either later leaves old shifts as they were. The
sign-in is not in the database, for the reason below: `godot/supabase` keeps it in a
file of its own, gone on signing out.

A customer's address is never in the database, which keeps traces of what it
deleted. Those of open orders are in `open-orders.json`, gone with the last one.

An older `shifts.json` is taken over once and kept as `shifts.imported.json`,
without customers' addresses.

A note belongs to a restaurant's name: "McDonald's" shows on offers from every
branch, "McDonald's (Westheimer)" on that one's. **This area only** keeps it to
offers within 5 miles of where it was written. With a time, such as 11 AM when
breakfast ends, an offer whose trip runs into it says how many minutes are left,
on its card and in the notice. That uses the whole trip's minutes, since an offer
does not say how long the pickup alone takes.

## The map

Two files in `app/map/` come from OpenStreetMap, © OpenStreetMap contributors,
under the [ODbL](https://opendatacommons.org/licenses/odbl/); the app must show
that credit. `houston.pack` has the roads. `houston.land` has the buildings, water,
parks and grounds, and is in Git LFS, which a clone does not fetch:

```bash
git lfs pull -I 'apps/geoatlas/app/map/*' -X ''
```

Without it the app draws roads alone. To renew both, get
[Geofabrik's Texas extract](https://download.geofabrik.de/north-america/us/texas.html)
(730 MB) and bake it, which takes about half a minute. The box it cuts out,
Conroe to Galveston, is in `core/src/bin/bake.rs`.

```bash
cargo run --release -p geoatlas-core --features bake --bin bake -- texas-latest.osm.pbf apps/geoatlas/app/map
```

It has street names and crossings, not house numbers, so only an address like
"Kirby Dr & Westheimer Rd" gets a pin. Directions open the driver's own maps app.

## Not known yet

- The samples in `core/src/offer.rs` were written by hand. No real Uber Driver
  screen has been read, and Uber's app may block capture.
- Whether Uber's terms allow this, and Google Play's review of the
  screen-sharing service, both need an answer before drivers get it.
