# Operations of Zeta

A town of zombies, seen from above and aslant, and the bots that help you live
in it. Godot 4.8 draws it; `crates/simgrid` runs it.

| Part | Holds |
| --- | --- |
| `town/` | The layout: one street, three houses. Server and client share it |
| `server/` | The horde, noise, companion bots, and duels with wild ones |
| `bridge/` | `TownLink`, the wire and the player's prediction, and `TownMap` |
| `game/` | The Godot project |

## Running it

Once per clone, write the path of Godot 4.8 to `godot/.path` (see
[godot/](../../godot/README.md)). Then, each in a terminal of its own:

```bash
moon run opsz:server                     # the town, on 127.0.0.1:7985
moon run opsz:play                       # a player
moon run opsz:play -- --name=bea         # and another
moon run opsz:editor                     # the Godot editor
```

WASD moves and Shift runs. Space or a click strikes a zombie, E or a click
challenges a wild bot, and the wheel zooms.

```bash
moon run opsz:test opsz:lint opsz:format
moon run opsz:smoke                      # both clients, a duel and the horde, no window
```

`OPSZ_ADDR`, `OPSZ_SEED` and `OPSZ_ZOMBIES` set the server up. It lets anyone in
by name, so it refuses an address others can reach unless `SUPABASE_JWT_SECRET`
is set. The client cannot sign in yet.

## Rules

- A rule or a number goes into `server/`, never into GDScript.
- Zombies go for who they see, and else for what they hear: running, blows, and
  each turn of a duel, which is the loudest. Walls hide you, but noise goes
  through them.
- The town does not wait for a duel. Walking off or dying ends it, and a turn
  not taken in ten seconds is taken for you.

## Not there yet

- Loot, hunger, injuries, building, doors that shut, and a second floor.
- Duels between players; experience, evolution and a choice of active bot.
  `simgrid` has the parts, and `apps/arpg/server` shows their use.
- The server does not limit how often a player strikes; the client does.
- Anything kept between runs of the server, models, sound, and an export.
