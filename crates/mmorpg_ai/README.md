# mmorpg_ai

NPC decision-making for the KBVE mmorpg, shared by the client
(`apps/arcade/kbve-mmorpg`) and the dedicated server
(`apps/arcade/kbve-mmorpg/server`).

Pure by construction: a `DummyView` goes in, a list of `NpcAction` comes out.
No ECS, no physics, no renderer, no networking — so the same decision runs on
the client as a prediction and on the server as the authoritative answer, and
the two cannot drift apart the way two implementations of the same rule would.

- `brain` — the behaviour tree, its observation type and its leaves.
- `steering` — turning a decision into a direction, and keeping a crowd apart.
- `tuning` — the numbers both ends are tuned by.

Spawning, routing against a live nav grid, and applying a result to a body all
need a world to act on, so they stay with whichever end owns that world.
