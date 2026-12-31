---
audited: 2026-12-17
status: partial
issues: [107]
---

# rareicon room browser

Tracked in #107.

A host's room can be set to "Anyone"; the door then lists it on rareicon.com
with a Join in Steam link. In the game, the front menu lists the rooms
friends are in, friends-only rooms included, so none needs an invite. Asked
for by the user 2026-11-10, alongside `docs/plans/rareicon-world-seed`, whose
seed the list carries.

## Where it stands

- **Who may join** is the room's `Who` (`game/src/ui/start/room.rs:22`):
  `Friends` → `LobbyType::FriendsOnly`, `Invited` → `Private`, `Anyone` →
  `Public` (`game/src/net/lobby.rs:232-249`). It is changeable while the room
  is open (`set_who`).
- **Lobby data** is `protocol`, `mode` (`coop`), `seed`, `who`, `seats`
  (`room_data` in `lobby.rs`), and `started` once the host presses Start.
- **Joining** is by invite (`GameLobbyJoinRequested`), `+connect_lobby` at
  launch, or a friend's room on the front menu, all through `Heard::Invited`.
  On entering, `protocol`, `mode` and `seed` are checked, and a room that
  fails any is left; a started world is walked into, one still gathering is
  waited on in its room.
- **Friends' rooms** come from each friend's `game_played()` lobby, read with
  `RequestLobbyData` (steamworks 0.13 does not wrap it) and listed as the
  `LobbyDataUpdate` answers arrive (`look`, `friends_room` in `lobby.rs`;
  `ui/start/friends.rs`).
- **No `request_lobby_list`.** Strangers' rooms are the site's.
- War Sim keeps its own lobby and match (see the war-sim plans); it does not
  share the co-op room, so the list must never show one to the other.

## Decisions proposed

- **Strangers' rooms are listed on rareicon.com, not in the game.** The site
  list (`web/astro/src/components/lobbies/`, `lib/lobbies.ts`), fed by the
  door's announcement, is the public list. The game asks Steam for no lobby
  list; its front menu shows only a short strip of friends' rooms. An in-game
  "Find a world" can still be built later on the same friends filter.
- **The friends strip asks Steam about friends' lobbies only.** It keeps
  friends whose game is rareicon and whose lobby is set, reads each lobby's
  data, and shows a lobby only if `protocol` is this build's and `mode` is
  `coop`, so it never shows a room it would refuse.
- **`mode` joins the lobby data now**, `coop` for the room, so War Sim can add
  `war` later without either seeing the other.
- **A friend's room is found without an invite.** The strip lists rooms the
  player's friends are in, from `friends().get_friends(..)` and their game
  info, friends-only rooms included.
- **A row says what the room is**, from lobby data only, never by joining:
  host's name, seats taken of seats, gathering or started, the world's name
  and seed (`seed`, `world` from the seed plan), and the host's language if
  set. Ping is Steam's distance band, not a measured ping; Steam relays the
  traffic anyway.
- **Picking a row is the same join as an invite.** It goes through `hear`'s
  `Invited` path, so the protocol check, the room-or-walk-in split and the
  "one room at a time" rule stay in one place.
- **Joining starts the realm building.** A row's `seed` is read before the
  join; the joiner builds that realm under `realm::scoped` while in the room,
  as the seed plan has it. A started world's late joiner waits on
  `realm::built(seed)` behind the room page, not a cover in play.
- **No relaunch, ever.** Nothing in this path closes the client.
- **Native Steam builds only.** `net::lobby` is compiled only with the `steam`
  feature off wasm (`game/src/net/mod.rs:47`); the browser build plays the
  deployed realm and gets no room, list or seed.
- **Held out of releases until kick and ban land** (phase 4). Decided
  2026-11-10: "Anyone" is safe today only because nobody can find a public
  room.

## Safety for "Anyone"

A public room lets strangers in, so before "Anyone" is offered in a release:

- **Kick, and ban for the session.** The host can remove a member from the
  room and from the world; a removed SteamID is refused where the server
  keys a joining link (`server/src/session.rs:141-160`, the SteamID from
  `identity.rs:152`) until the host's process ends.
- **The host is the authority already.** Strangers play by the server's
  rules like any friend; nothing in this plan trusts a client further.
- **Names and world names** are published as lobby data and read by
  strangers. The game has no name filter today; one is needed before world
  names are free text, or world names stay picked from a word list.
- **Saves** (seed plan, phase 7): a stranger's progress lives in the host's
  world file, as a friend's does. Stated in the room, not hidden.

## The strip

Under the front menu's list: friends' rooms, looked for each time the front
page comes up and by "Look again", never on a timer. A row whose `seed` this
game cannot stand on (`same_seed`) is greyed with no Join, rather than
failing after the join. With no friends' rooms the strip is hidden;
rareicon.com lists the rest. Built; the two-account Steam check is the
owner's (#94 setup).

## Phases

1. **`mode` in lobby data**, and `seed` beside it. Landed (359a7bf56,
   720936ba5); a joiner leaves a room whose `mode` is not `coop`.
2. **The list.** On rareicon.com, from the door's `/lobbies`, with a Join in
   Steam link. Landed (2b359a23f, 32539eff4, 86c928389).
3. **Friends' rooms** on the front menu, joined through `Invited`. Built.
4. **Kick and session ban.** Must land before a release advertises "Anyone".
   Landed (#47): the room page and, in play, the options overlay list each
   guest with Kick and Ban. `session::Roster` drops a turned-out link and
   refuses a barred SteamID until the lobby closes; a guest no longer in the
   Steam lobby leaves the world. Steam lets an owner kick nobody, so the host
   lists who it turned out under the lobby data `kicked` and `barred`, and the
   guest's `net::lobby` reads them, leaves, and says why. The door's
   list then gained its own limits: six new rooms a host per ten minutes, a
   refresh no sooner than a second after the last, ten unvouched tickets an
   address per minute, and a denylist of host SteamIDs in the
   `rareicon-lobby-deny` ConfigMap, read every minute. A host's bans are kept
   in `bans.json` beside its settings and barred again in every room it
   opens, liftable from the room card; anybody the host has blocked or
   ignored on Steam is refused without being banned here. The denylist
   also refuses a listed SteamID a token at `/token`, and a line may carry
   an end date and a reason (#93). Reporting (#93): the room card has
   Report beside a guest (for the host) and beside the host (for a guest),
   with five reasons; the site's list has Report host for a signed-in
   player. Both post to the door's `POST /reports`, which takes one report
   a reporter per player a day and five an hour, and logs each under
   `rareicon::report`. Left open: where reports are reviewed, and whether
   a reviewed ban is kept somewhere other than the ConfigMap.
5. **Seed-aware join.** `seed` is read before the join and greys a friend's
   row this game cannot stand on. Building another seed's realm in the room
   waits on the seed plan's phase 6 (#106 item 6): until then a room on
   another seed is refused, not built.

## Open

- A free-text search (world name) on top of the filters, or only sorting?
- Region: is Steam's distance band enough, or does the room publish the
  host's relay region?
