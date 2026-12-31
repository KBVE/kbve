---
audited: 2026-11-26
status: partial
issues: [106]
---

# rareicon world seed and saved worlds

Tracked in #106.

The host of a Steam co-op room picks the map's seed, or continues a world it
saved. Neither is possible today. This plans both so the room's settings slot
has a shape to fill. Asked for by the user 2026-11-08.

Builds on `docs/plans/rareicon-persistence`, whose `Vault` and SQLite shelf
have since shipped for the deployed server. Nothing here duplicates that: a
saved co-op world is the same shelf, opened by a host instead of a pod.

## Where it stands

### One seed, and it reaches little

- `drainage::SEED` (`crates/rareicon_world/src/drainage.rs:42`) is the only
  seed. Its own comment already means it for "a second realm". It flows
  through `Params::seed` (`:61`) into the country and rough rolls, the fall
  that decides where the sea lies (`:470`, `:475`, `:545`), the ranges
  (`:493`), cell jitter (`:1281`) and shore wander (`:1384`).
- `coast.rs:66` reads `drainage::SEED` directly rather than the realm's
  `Params`, for the fall, bays, coves, isles and wander.
- Everything else is unseeded. `noise::hash` (`noise.rs:50`) is the root of
  every random choice and takes no seed, by design (`noise.rs:1`): the world
  *is* the function. 44 files call it.
- Fixed offsets, not seeds, place every other field: `height.rs:33,47,62,180,193`
  (massif, height, bays, cliffs, crags) and `terrain.rs:32-182` (paths, ponds,
  dirt, dry ground, regions).
- Salts, also fixed: generated places `settle.rs:181` (`node`, a hash of the
  region), `settle_gen.rs:763` (`CITY_SALT`), roads `settle/network.rs:115`;
  scatter `props.rs:36,109,111,138,274,420,421,646`; villagers
  `villagers.rs:200-237`; commutes `commute.rs:20`; fauna `fauna.rs:39-42,625`;
  locks `thievery.rs:106-112`; squads `squad.rs:95`. The client's own detail
  (`game/src/world/tileset.rs:35-43`, tree shapes) is the same kind.

### Pinned by hand

- Rows with `placement.mode: 'fixed'`: `long-field-village` (-51,-1),
  `rareford` (36,97), `tower-dock-long-field` (22,36), `rare-port` (390,594),
  each with terraces that set their own levels. The drainage holds their
  ground (`drainage.rs` `HOLD`, `held_rows` `:1596`) and the coast keeps 480
  tiles off them (`coast.rs:31`), so any seed leaves them standing.
- `rare-port` is the exception. It is a port only while its water edge faces
  sea near by (`Port::of`, `coast.rs:244`). The fall is seed-picked, so most
  other seeds turn the sea away and leave a harbour in a field.
- Gates (`gates.rs:32`, `POSTS` at (0,72) and (1536,1024)), the spawn
  (`server/src/session.rs:37`, origin) and the realm's extent
  (`transport/stations.rs:33`) are constants. Docks come from rows
  (`airship.rs:77`). The war field is searched for (`server/src/war.rs:201`),
  so it follows the ground.

### Baked art does not depend on the map

What `tools/kit` bakes reads `sizing.rs`, `LEVEL_RISE` from `height.rs`
(`tools/kit/kit/sizing.py:62`), the `docs/mapdb` layouts, and its own Blender
RNG (`kit/rocks.py:132`, `kit/face.py:188`). Its outputs are a building atlas
and three material sheets: `iso/rocks.png` + `rocks.json`, `iso/rock_face.png`,
`world/river_bed.png` (`game/src/iso/ground.rs:241,254`,
`game/src/world/water.rs:331`). These are variants and tileable textures, chosen
per spot by hashes at runtime, not pictures of places. `kbve-registry`'s bake
reads only layouts. **A seed invalidates no baked art.** A seed that moved a
fixed row's terraces would, but none does.

### The world is made once per process

- 53 files in `rareicon_world` hold process-global caches: `OnceBox`,
  `LazyLock`, `memo::Shared`, `Kept`, and thread-locals backed by them.
  `drainage::realm()` returns `&'static Drainage` (`drainage.rs:1619`) from a
  `OnceBox` (`:1601`). `warm::{ROUTES, WATCH, HAILS}` (`warm.rs`) are one-shot
  jobs. Laid places, houses, roads and docks all hang off these.
- The client starts building at plugin build, before the menu
  (`game/src/world/mod.rs:83-104`): drainage, the estate, routes, hails. A
  hosted server shares those statics, since it is a thread in the same
  process (`net/host.rs:215`), and waits for the client's ground
  (`host.rs:100`).
- So **a seed cannot change once anything has read the world**, and a second
  host in one process (leaving play now returns to the menu in place) gets the
  first one's world. Rebuilding in place is not on the table: `&'static`
  answers are already handed out.
- Most of those caches never see the ground. Counted 2026-11-09, by what each
  static is built from:
  - **Row tables, about 40 statics.** Items, sheets, spells, crafts, crops,
    factions, garrisons, grounds, habitats, wears, yields, translations, the
    map registry and its rows, `settle_gen` shapes, `drainage::held_rows`,
    the estate's styled plans and made lots. Seed-free; they stay as they are.
  - **Keyed by the estate's `Stamp`, about 12.** `streets` graphs,
    `structures` laid and generated-laid, `curtain` walks, `house` raised,
    `bridge` patches, `built_index` standing, `villagers` changed. They already
    tell one estate from another; a stamp that carries the realm separates
    them by seed for free.
  - **Ground, unkeyed, about 50 statics in 22 files.** `drainage` built,
    `coast` shape and piles, `plateau` chunks, `river` courses, `terrain` pond
    levels and banks, `settle` nodes and seats, all of `settle::network`,
    `journey` fields, `settlement` mouths, `fauna` posts, pens, perches and
    outlines, `commute`, `watch` posts, `airship` docks and routes, `caravan`,
    `cart` laid, `great_doors` hails and doors, `built_index` world, the
    estate's rows standing, `villagers` rows and dealt, `laid`. Outside the
    crate, only `server/src/war.rs:202` (the war field).
  - The game's own statics are art rigs and settings; none reads the ground.
- The estate already has the shape this needs: one process-wide current
  (`estate::current`, `:1444`), a thread can work under another
  (`estate::scoped`, `:1599`), and caches tell them apart by `Stamp`.

### Nothing carries a seed on the wire

`JoinAccepted` (`crates/mmorpg_net/src/lib.rs:304`) has id, name, guest. The
lobby carries one datum, `protocol` (`game/src/net/lobby.rs:37`, set at `:231`,
checked at `:254`), and rich presence `connect` = `+connect_lobby <id>`
(`:232`). A client on another seed would draw water where the server has
ground (`noise.rs:9-22`), silently.

### Saves

- The deployed server saves: `Vault` (`server/src/vault.rs`), `Sqlite`
  (`server/src/vault/sqlite.rs:71`) with a lease in `meta`, opened from
  `RAREICON_SAVE_PATH` (`server/src/main.rs:57-70`). Scopes in
  `server/src/saving.rs:59-79`: clock, chunk, player, deed, tills, vault,
  cargo, stall, skills, house, barrel, laid, growth, companion, cart, sown,
  swap, fallen, and `closed` for telling a crash.
- A host keeps nothing. `host.rs:247` builds the app with the default
  `Vault`, which is `Memory`, and the client depends on `rareicon-server` with
  `default-features = false` (`game/Cargo.toml:139,288`), so no `sqlite`.
- The host's own body is a keyless guest: it dials as netcode client 1 with no
  user data (`host.rs:190`; `session.rs:141-160`). Friends get a stable key
  from their SteamID (`identity.rs:152`). As it stands the host's own
  character could not be saved.
- A halted host never sends `AppExit` (`host.rs:234`): the app is dropped. The
  shelf's `Drop` closes the writer, but `Vault::waiting` is never flushed and
  `close_up` (`saving.rs:919`) never writes `closed`, so up to 5s is lost and
  every clean leave reads as a crash at next open (`saving.rs:737`).

## Decisions proposed

- **One world per seed, kept for the process.** The ground caches are keyed
  by realm; a realm is built once, never rebuilt, and lives until exit, so
  every `&'static` answer stays good. A second seed is a second realm beside
  the first. The game never relaunches for a seed. Decided 2026-11-09, over
  relaunching: a restart in the middle of gathering friends is the worst
  moment to have one, and leaving play already returns to the menu in place.
- **The room is the loading screen.** The menu's flyover keeps drawing the
  default realm, which is what warms the shader pipelines; pipelines do not
  depend on the seed, so they carry over. A picked seed's realm is built on
  workers while friends gather, and Start waits on it.
- **The seed is a realm, not a reshuffle.** It moves the land: country,
  ranges, rivers, lakes, coast, isles, and in a later step the local fields
  and generated places. It does not move fixed rows, gates or the spawn, and
  never the lock, villager or art hashes, which would change nothing a player
  sees as a different map.
- **Not folded into `noise::hash`.** That would reach locks, chatter, stone
  variants and keyed records in 44 files for no visible gain.
- **A seed must fit before it is offered.** `realm::fits(seed)` checks, from
  the coast's shape alone (no realm built): every row that is a port on the
  default realm is one on this seed, no other row meets the sea, and the spawn
  and both gates stand more than `SEA_FAR` inland. The room offers a reroll,
  not a free number box, unless it fits.
- **The fall is pinned** (phase 2, 2026-11-10). With the fall seeded, 273 of
  400 seeds stranded Rare Port. The seed now rolls everything but which way
  the land falls to the sea.
- **The coast keeps off the gates** (`coast.rs` `GATE_KEEP`, 320 tiles, with
  the rows' wander). Found by `fits`: the Meadow gate (1536,1024) stood 51
  tiles out to sea on the live map, the gate being older than the coast. This
  moved the live coast back from the Meadow. With both, 357 of 400 seeds fit;
  the rest are Rareford meeting the sea (27), Rare Port stranded (6) and the
  Meadow still close to the shore (10). Drainage-level misfits (a lake or river
  over a gate) are checked once a second realm can be built, in phase 3.
- **A world is a file, and a file is one seed.** Positional state (chunks,
  tills, sown fields, lots of generated places) only means anything over the
  ground it was made on. Seed and world-gen version are in the file's `meta`;
  a world is never opened against another.
- **Default seed stays `0x5EED_0001`.** The live realm, the web build, tests,
  soaks and benches see no change.

## Design

### The seed

`rareicon_world::seed`:

```rust
pub struct Realm { pub seed: u32, id: u16 }   // id: the slot its caches use

pub fn current() -> Realm;                     // the process's, default at first
pub fn enter(seed: u32);                       // makes it current; never rebuilds
pub fn scoped<T>(seed: u32, run: impl FnOnce() -> T) -> T; // this thread only
pub fn built(seed: u32) -> bool;               // what Start waits on
pub fn fits(seed: u32) -> Result<(), Misfit>;
```

Modelled on the estate's `current`/`scoped`. A thread's realm is its scoped
one, else the process's. `Params::realm()` and `coast::Shape::of` read
`current().seed` in place of `SEED`. Natively `main` enters `+seed <n>`
before any plugin builds; the deployed server reads `RAREICON_SEED`.

### Keying the caches

- **`PerRealm<T>`** in `memo`: a few slots, each a seed and a `OnceBox<T>`,
  with `get_or_init` as `OnceBox` has it. Swapping `static X: OnceBox<T>` for
  `static X: PerRealm<T>` is the whole change at most of the 50 ground sites.
  Slots are few on purpose (four): a session sees the default and one or two
  picked seeds, and a fifth is refused, not evicted, since its answers are
  `&'static`.
- **Thread-locals and `memo::Shared`** (`settle`, `settle::network`,
  `journey`, `river`, `terrain`, `plateau`) gain the realm id in their key, or
  are dropped by a thread that sees the realm change, as the estate's `Local`
  drops a `seen` estate.
- **`estate::Stamp` carries the realm.** `Stamp::ROWS` becomes one per realm,
  and `Estate::rows()` is per realm; the 12 stamp-keyed caches then separate
  by seed with no change of their own.
- `war.rs`'s field becomes a `PerRealm` too.
- A debug assertion that a ground cache is never read under a realm whose
  drainage is not built catches a site missed in the sweep.

### Reaching clients

- **Lobby data** gains `seed` and `world` beside `protocol`. A joiner checks
  `seed` where it checks `protocol` (`lobby.rs:254`), and starts building that
  realm the moment it reads it, so it is ready by the time the host starts.
- **Rich presence** `connect` becomes `+connect_lobby <id> +seed <n>`, so a
  friend launching cold enters the right realm before any plugin builds.
- **`JoinAccepted.seed`.** The backstop. A client whose realm differs
  leaves with a message rather than walk into ponds it cannot see. A wire
  change: one `PROTOCOL_ID` move, shared with whatever else is in that cut.
- **Strangers find rooms** through the room browser
  (`docs/plans/rareicon-room-browser`), whose rows show `seed` and `world`
  from this lobby data and start the realm building on join.

### The room as the loading screen

- The menu and flyover stay on the default realm, warming the world and the
  shader pipelines as now (`world/ready.rs`, `flyover.rs`).
- Picking a seed in the room starts its warm-up on workers under
  `realm::scoped(seed, ..)`: drainage, the estate, routes, hails, the same jobs
  as `world/mod.rs:83-104`, and the watch.
- The room shows how far it has got, from the counts `ready.rs` already gives
  the start menu. Start is greyed until `built(seed)`, for the host and each
  joiner alike.
- Start enters the realm (`realm::enter`), then the hosted server and the
  client stand on it. Leaving and hosting another seed is another build in
  another slot, never a restart.

### Saved worlds

One SQLite file per world, the server's shelf unchanged:

```
<dirs::data_dir()>/rareicon/worlds/<world-id>/world.sqlite
  macOS   ~/Library/Application Support/rareicon/worlds/...
  Windows %APPDATA%\rareicon\worlds\...
  Linux   ~/.local/share/rareicon/worlds/...
```

`dirs` is already a client dependency (`settings.rs:71`, `lobby.rs:90`).
`world-id` is minted at creation (ULID); the name is the player's and lives in
`meta`, so renaming moves nothing.

`meta` gains, beside the lease: `seed`, `gen` (a world-gen version bumped by
hand when a change moves terrain or generated places), `name`, `created`,
`played`, `game` (the build that last wrote it), `host` (the host's SteamID).

What it holds is what the server already saves: every scope in `saving.rs`.
For a co-op world that is deeds and tills (by `LotKey`), purses and the vault,
players' packs, skills and positions, companions, households, barrels and
stalls, carts and cargo, sown fields, growth, fallen towns, the ground overlay
and the clock. No new scope is needed for a first cut.

Three things are new to the host:

1. **The host has a key.** The host's own link is keyed by its SteamID, as a
   friend's is, so its character is saved and is the same body when a friend
   hosts the next session. Without Steam, a local profile key in the config
   dir.
2. **A halt is an exit.** The halted server writes `AppExit` and runs one last
   update before its thread returns, so `close_up` and the last flush happen.
3. **Opening is the host's.** `serve` opens `Sqlite` on the chosen file with
   owner `<steamid>:<pid>` and a wait of zero: a second process on this
   machine hosting the same world is refused, not queued.

### Continue world

The menu's "Continue" and the room's world list:

- **Peek.** A read-only open of each file's `meta`, no lease, no writer.
  Shows name, seed, last played, and refuses a `gen` this build cannot read.
- **Choose.** Picking a world starts its seed's realm building, as a picked
  seed does.
- **Host.** Open the shelf, publish `seed` and `world` in the lobby, play.
- **New world** in the room is a seed (default, rolled, or typed and checked by
  `fits`) and a name. The file is made when hosting starts, not when the room
  opens, so an abandoned room leaves nothing behind.

### The room's settings slot

What the room being built can hold now, with only the default filled:

```rust
pub struct RoomWorld {
    pub seed: u32,              // realm::current().seed until this lands
    pub world: Option<WorldId>, // None: a fresh, unsaved world, as today
}
```

Published as lobby data `seed` and `world` from the first cut, so joiners can
check it before anything else here exists.

## Phases

Each is a reviewable step and ships alone.

1. **Seed plumbing, default only.** `rareicon_world::realm` with `current` and
   `enter`; `Params::realm` and `coast.rs:66` read it. No behaviour change; a
   test that the realm's drainage is the same as before. World tests run with
   `--features bevy`.
2. **`fits`.** Done: the checks above, the fall pinned, the gates kept dry,
   and a test over 400 seeds that holds at least a quarter fitting (89% do).
3. **Caches keyed by realm.** `PerRealm`, the thread-local keys, the realm in
   `estate::Stamp`, `scoped`. A test that builds two seeds in one process and
   finds each one's drainage, coast and estate its own; the soak on the
   default realm shows no frame cost. Reviewable a few files at a time.
4. **`+seed` at launch.** Native only. A dev can play another map from the
   command line, the first time anybody sees one.
5. **Seed on the wire.** Lobby `seed`, rich presence `+seed`,
   `JoinAccepted.seed` and the leave on mismatch. Paired server+web cut;
   `PROTOCOL_ID` moves once.
6. **The room builds the picked realm.** Seed choice in the room, warm-up
   under `scoped`, progress shown, Start greyed until built, joiners build on
   reading the lobby. Measure the build alongside the flyover on the frame
   budget.
7. **Host saves.** `host` turns on `rareicon-server/sqlite`; host key; halt as
   exit; one fixed world file. No menu yet: hosting always continues "the"
   world. Measure the sweep on the host's frame budget, since its server shares
   the machine with the renderer.
8. **Worlds.** `meta` fields, peek, the world list, new and continue in the
   room.
9. **More of the map seeded.** Seed into the fixed offsets of `height.rs` and
   `terrain.rs` and into the generated-place salts (`settle.rs` node,
   `CITY_SALT`, `NORTH_SALT`), behind `gen` bumps. Each is visible and each
   needs `fits` to grow.

## Risks

- **A world-gen change orphans saves.** Already true of the live server: a
  tweak to a drainage constant moves rivers under saved ground. `gen` makes it
  explicit; a mismatched world is refused, not opened. Until 1.1.x such a save
  can be wiped, as the persistence plan allows.
- **Generated places move their `LotKey`s with the seed.** Fine inside one
  file; it means a deed is never portable between worlds.
- **Tests and soaks assume the default map.** Fixed coordinates in benches and
  playbots stay on the default; a seed is never read from the environment in
  tests.
- **A ground cache missed in the sweep** answers one seed's ground for
  another, silently. The two-seed test and the debug assertion in "Keying the
  caches" are what catch it; a new ground cache added later must use
  `PerRealm`, which review has to hold.
- **Memory.** Each kept realm holds its drainage, chunks, roads and estate.
  Measured in phase 3; the slot limit bounds it.
- **A thread-local cache read on a pooled worker** that last ran under another
  realm. Covered by keying on the realm, never by trusting the thread.
- **Steam Cloud and WAL.** Syncing a live `world.sqlite` with its `-wal`
  beside it can restore a torn pair. If Cloud is wanted, sync a `VACUUM INTO`
  copy written on close, not the working file.
- **Host-only save means a host's absence is the world's.** Friends' progress
  lives in the host's file.

## Open

- **Is `rare-port` worth pinning the fall for,** or should the seed pick a
  different row as the port and `rare-port` become a river town on some maps?
- **How much should a seed move:** land only (phase 1), or generated towns and
  roads too (phase 9)? Fixed towns never move under either.
- **Steam Cloud for saves,** and whether a friend can take a copy and host it.
- **Seeds offered as numbers or words?** A short word list over `u32` is easier
  to read aloud in a call.
