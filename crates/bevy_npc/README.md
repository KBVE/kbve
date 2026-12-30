# bevy_npc

Proto-driven NPC definitions for Bevy games.

The `kbve-proto` crate generates NPC types from `schemas/proto/kbve/npc/v1/npc.proto`.
`NpcDb` indexes them by slug and ULID and lets you filter by type flags, rarity, level or creature family.

## Loading the registry

Read an encoded `NpcRegistry` from a file or a network response and pass its bytes to `NpcDb::from_bytes`.
With the default `bevy` feature, insert the database as a resource during startup.

```rust
use bevy::prelude::Commands;
use bevy_npc::NpcDb;

fn load_npcs(mut commands: Commands) {
    let bytes = std::fs::read("assets/npcdb.binpb").expect("NPC registry file");
    let db = NpcDb::from_bytes(&bytes).expect("valid NPC registry");
    commands.insert_resource(db);
}
```

For a JSON array of NPC definitions, use `NpcDb::from_json` instead.

## Features

| Feature    | Description                                                                                                                                                                                   |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `creature` | Game-agnostic ECS components for creature pooling, capture, and interaction. Enables `CreaturePoolIndex`, `CreatureState`, `CapturedCreatures`, `CreatureCaptureEvent`, and `CreaturePlugin`. |

## License

MIT
