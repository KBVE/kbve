# mmorpg_net

Wire protocol for the KBVE mmorpgs: replicated components, the per-tick input,
and the channels they travel on.

Separate from `bevy_kbve_net`, which is isometric's protocol — tiles, creatures,
a worldgen seed. The one thing both games share, netcode `ConnectToken`
helpers, stays in `bevy_kbve_net::net_config` rather than being copied here.

Linked by headless servers and by wasm clients, so it carries no renderer, no
tokio and no axum.

## Dimensions

Two games link this, and almost none of the protocol cares how many axes they
have: a name, a health bar, a join handshake and a channel are the same facts
either way. Those live in the crate root and compile once. Exactly two things
differ — the shape of a movement intent, and what owns the position being
replicated — so those live behind features.

| Feature | Module | Used by | Position |
| ------- | ------ | ------- | -------- |
| `2d` | `dim2` | `apps/rareicon` — top-down, tile grid | `dim2::Position(Vec2)`, no physics crate |
| `3d` | `dim3` | `apps/arcade/kbve-mmorpg` — character on a heightfield | avian3d `Position`/`Rotation`/`LinearVelocity` |

Neither is on by default, and the root exports no bare `ProtocolPlugin`:

```rust
use bevy::prelude::*;
use mmorpg_net::dim2::ProtocolPlugin;

fn main() {
    App::new().add_plugins(ProtocolPlugin).run();
}
```

The path is the choice. Both features may be enabled at once — cargo features
are additive, and a workspace where one crate wants each must still resolve —
which is why the two are separate plugin types rather than one that reads a
flag.

`dim2` declares its own `Position`/`Velocity` rather than replicating avian2d's.
The 2D game runs no physics engine: it integrates a `Vec2` velocity and resolves
collision against tile footprints, so naming avian2d on the wire would mean
adding a solver to both ends purely to have something to name.

Each dimension has its own `PROTOCOL_ID`. netcode checks it at connect, so a
client built against the wrong one is refused at the handshake rather than
deserializing a mismatched packet three messages in. Move the constant whenever
a replicated type in that module changes shape.

## License

MIT
