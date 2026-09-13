# mmorpg_world

The ground both halves of the KBVE mmorpg stand on.

Every elevation in the game comes from `height_at`, a pure function of a
position and a fixed seed. The client meshes it and walks on it; the dedicated
server builds its colliders from it. One copy, because two would drift and a
drifting height field is a player standing on nothing.

No bevy systems and no renderer — the server links this without linking a game.

## License

MIT
