# chuckrpg

ChuckRPG, at `chuckrpg.com`. A grouping, not a moon project:

    web/     the site and the axum that serves it, moon id `chuckrpg-web`
    game/    the game at /play and its zone server, moon id `chuckrpg-game`
    hd/      the same game drawn by Godot, for download, moon id `chuckrpg-hd`

`.moon/workspace.yml` names each project; `pnpm-workspace.yaml` names `web` and `game`.
[THIRD-PARTY.md](THIRD-PARTY.md) lists the code by others in it.

The game was called psx while it was made, and its image, its crates, its proto
package and the keys its saves are under still are. The keys have to stay: a save
is found by them.
