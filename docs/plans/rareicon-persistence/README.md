---
audited: 2026-11-26
status: partial
issues: [110]
---

# rareicon persistence

Tracked in #110.

The game server keeps what players did across a restart, on SQLite, in a shape
that Postgres can take over at 1.1.x. Asked for by the user 2026-11-05.

## Why SQLite first

Postgres migrations are expensive to get wrong and the game still changes shape
weekly. SQLite takes that churn: the whole save model is built out here, where a
changed record costs a version bump, and until 1.1.x a save can simply be wiped
if a change is not worth migrating. Postgres then gets one schema, designed from
record types that have stopped moving, rather than a long tail of migrations.

## Where it stands

Nothing survives a restart. Every release puts the world back: `Ground`
(fellings, picks, mining), deeds and house edits, tills, barrels, stalls, carts,
and every signed-in player's body, pack and purse. A keyed body outlives its
connection (`Lifetime::Persistent`, `Characters::kept`) but not the process.

The server has no storage dependency, no volume in `fleet.yaml`, and no
`Serialize` on any game state: only `door.rs` and `report.rs` derive it.
`crates/uniti` already uses `rusqlite` 0.32 with `bundled`, so the version and
the build are settled in this workspace.

## The rules it keeps

- **A tick never touches the disk.** Periodic tick stalls are what online
  snapping turned out to be (`rareicon-snapping-is-server-stalls`). Saving hands
  owned data to a writer thread and returns; loading happens before the world
  opens.
- **One save path online and offline.** The rule stays in `RareiconServer`; only
  the backend differs. A host build inside the client links no SQLite until
  somebody decides offline saves are wanted.
- **No relational schema yet.** The game is still changing shape, which is why
  Postgres waits for 1.1.x. Rows are key and versioned blob, keyed the way the
  Valkey plan already asked for: per player, per town, per cart.
- **Save names, never numbers that move.** A `Dweller` nth or a row index is
  renumbered by a data edit, and an `Entity` means nothing after a restart.

## Design

### The seam

A `Vault` in `apps/rareicon/server/src/vault.rs`, in the always-built half:

- `Vault::put(scope, key, version, bytes)` and `delete`: queue and return.
- `Vault::load(scope)`: startup only.
- Two backends: `Memory`, the default and what tests and hosts use; `Sqlite`,
  behind a new `sqlite` feature that `deploy` turns on.

Each system that owns state writes its own record when that state changes. A
dirty set flushed on a timer, not a whole-world snapshot: the world is too large
to walk inside a tick.

### SQLite

```sql
CREATE TABLE record (
    scope   TEXT    NOT NULL,   -- 'player', 'ground', 'deed', 'till', ...
    key     TEXT    NOT NULL,   -- stable id within the scope
    version INTEGER NOT NULL,   -- the blob's format
    body    BLOB    NOT NULL,
    at      INTEGER NOT NULL,
    PRIMARY KEY (scope, key)
) WITHOUT ROWID;

CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
```

- WAL, `synchronous=NORMAL`, one connection owned by one writer thread.
- One transaction per flush, every 5 seconds to start with. A crash loses at
  most that window. A purchase is never half-saved, because a flush is atomic.
- `PRAGMA user_version` for the table shape, `version` per record for its blob.
  A record of a version nobody can read is kept and logged, never dropped.
- Graceful close flushes: `Closing` and the drain in `cluster.rs` wait for the
  writer before the process leaves.

### Where it lives

A PVC on Longhorn mounted into the `GameServer` pod template, path from
`RAREICON_SAVE_PATH`; unset means `Memory`, so nothing changes until the
manifest says so.

- **Reclaim policy is `Delete` on every storage class.** Deleting the PVC deletes
  the world. It needs its own class with `Retain`, or backups before anything
  else depends on it.
- **Two worlds must never write one file.** A superseded world drains for up to
  `GRACE` (60s). Whether its successor can already be up in that window is not
  settled by reading the Fleet; design for yes. The writer takes a lease in
  `meta` at start, the old world releases it after its last flush, and a new
  world that cannot get it waits before opening the door.
- **Backups:** `VACUUM INTO` a file on a schedule, off the writer's hot path,
  copied out of the volume. Restoring one is tested before real progress is
  trusted to it.
- Single node and Longhorn together mean a node fault takes the game down, but
  not the data.

## What is saved, in order

Most valuable to a player first, and each step is shippable alone.

| Step | State | Key | Work first |
| --- | --- | --- | --- |
| 1 | Signed-in character: pack, purse, position, vitals | `PlayerKey` | A record form of each component |
| 2 | `Ground` overlay | one record per chunk | Check `Overlay` regrowth reads from the clock |
| 3 | `Holdings` and deeds, `Purses` | `Holding`, `Till` | Deed holder by `PlayerKey`, not `Entity` |
| 4 | House edits, barrels (`Beds`), stalls | lot, tile and storey | Stable lot id |
| 5 | Carts, parties, companions | cart id, `PlayerKey` | Companions are entity-heavy; last |

Guests are not saved. A keyless body goes with its link today; a keyed guest
(`Claim`) is a decision below.

The world clock has to be saved at step 2 at the latest: `Ground`, stock and
trips are all functions of the clock, and restoring them against a clock that
restarted from zero would regrow or expire everything at once.

## Phases

1. **Seam.** `Vault` with `Memory`, the record types, and a test that saves,
   drops the app, builds a new one and finds the state. No behaviour change.
2. **SQLite.** Backend, writer thread, migrations, lease. Tests for a kill
   mid-flush and for an unreadable version. Measure a flush against the tick.
3. **Cluster.** Retained volume, `RAREICON_SAVE_PATH`, backup job, restore
   drill. Server-only release; `PROTOCOL_ID` does not move.
4. **Step 1 of the table**, then each later step as its own release.

## Scoped 2026-11-05

Four read-only passes over the server. Findings marked verified were checked
against the code afterwards; the rest are from reading only, and nothing here
was run.

### Fix first: defects in what shipped

Ordered, because each of these damages or misplaces saved data.

1. **An unreadable save is overwritten (verified).** `read` skips a record it
   cannot parse, then `keep_clock` and the ledger rewrite the same fixed keys.
   A rollback, or a field added without a default, boots blank and destroys the
   clock and tills within one sweep. One `VERSION` serves every scope. Give each
   scope its own, and never write a scope whose load refused a row.
2. **Restored mana is overwritten or inflated (verified).** `vitals::outfit`
   keys on a missing `Energy`, which is not restored, so it can replace saved
   mana and rage. Failing that, a fresh `Attuned` adds the kit bonus to a saved
   max that already holds it, compounding on each return. Save the base pool,
   restore `Energy`, and order `unpack` after `outfit` and `attune`.
3. **Saved ids are positional (verified).** `raise` numbers houses with one
   counter across every settlement, and `CartId` indexes flattened rows, so one
   added lot or cart moves deeds, baked tills and cargo onto neighbours. A deed
   to a missing house cannot be sold and blocks buying another. Key deeds and
   tills by `LotKey` or corner, carts by `slug:piece:x,y`. A row that no longer
   resolves is left and logged. Worth doing before a real deed exists.
4. **`Written` starts empty.** A deed sold before the first sweep keeps its row
   and comes back. Seed it from `reopen`, as a Resource.
5. **Small ones.** `Changed4` omits mana, rage and storey. `WAIT_FOR_THE_SAVE`
   (45s) is under `GRACE` (60s), against its own comment. `failed` grows without
   bound if commits keep failing. A world that loses its lease plays on and only
   logs. `minted` drifts because generated floats are minted again each boot.
6. **Measure the sweep.** `keep_stores` clones every store each 5s on the frame
   thread, the snapshot this plan said not to take, and a day's rollover may
   dirty many chunks in one tick. Time it in `rareicon-bench` with full stores,
   then move to dirty sets if it shows.

### Then, by what a player would miss

1. **XP.** `payout::Ledger` gates mining and crafting, so a restart undoes
   earned progress. Scope `skills`, keyed by player, never deleted. Send a
   `Gathered` with the total at join; no wire change. Verified unsaved.
2. **Barrels and households.** Scopes `barrel`, `laid`, `house`. All or nothing:
   barrels without `seeded` reseed free goods every restart, and `seeded`
   without barrels empties them for good. Skip generated state, as tills do.
   Fill pending maps consumed in `unfilled` and `workshop`, so nothing asks the
   world at boot. `make_up_house` restamps on every look, so write from a dirty
   set on goods changes, not by comparison. Tools in hand at shutdown need
   putting back, or a house stops working.
3. **A place's tier.** `Growth`, restored at Startup so `follow_growth` does not
   generate cold on a tick.
4. **Companions.** Identity is `(PlayerId, slot)`; nothing is minted and `enlist`
   stays the only spawner. Observer on `Add<Companion>` restores bag, gear,
   stance and health; `Carrying` makes `kit_out` skip it. Never delete rows.
5. **Cart position.** Scope `cart`, spawned once a player exists. `held_by`,
   seats and hitches are not saved.
6. **Sown fields, swaps, `Fallen`.** Small records, spawned directly so existing
   observers do the work. Swaps today only come from env vars. `WayRef` has no
   stable key, so way swaps wait for one.
7. **The rest.** `Lying` goods, `Stocks`, `Larders`, `Beds.left`, `Hauls`,
   `Journeys`, `Dice`. `Payroll` is saved, 2026-11-21, as the `payroll` scope:
   what each worker is owed and the day wages are settled to.

House room edits have no code yet, so there is nothing to save until they do.
Doors, wardens, wars and `Held` are derived and need nothing.

### Not established

A real Agones rollover under load, Longhorn reattach, Agones after `exit(1)`,
how much of the above costs in a filled world, whether generated houses can be
bought, and the cold cost of `site_at` and `settlements()`.

### Open

- A risen minion has no timer and is lost on restart. Left out for now:
  `Summoner` holds an `Entity`.
- Keyed guests are saved with no expiry.

## After SQLite

At 1.1.x `Vault` gains a Postgres backend and records become tables one scope at
a time, stablest first. Blobs are read out through the same record types, so the
migration is a one-off job, not a rewrite of the game. SQLite stays useful for
offline saves in the Steam build.

## Open

- **Does SQLite replace the Valkey tier?** The 2026-10-16 plan went memory,
  Valkey, Postgres. Recommended: yes for durability, and Valkey comes back only
  if there is ever more than one world to share state between.
- **Keyed guests.** Saved with an expiry, or only signed-in players?
- **Offline saves for the Steam build.** Same `Vault`, a file per save. Wanted
  now, or after the server?
