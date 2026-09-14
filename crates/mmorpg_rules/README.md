# mmorpg_rules

What the KBVE mmorpg fights by, shared by the client
(`apps/arcade/kbve-mmorpg`) and the dedicated server
(`apps/arcade/kbve-mmorpg/server`).

The `combat` crate owns the maths and knows nothing about this game. This crate
is this game's answers to the questions that maths asks: the starting ability
bar, the player and dummy stat blocks, and the health every body begins with.

Plain data — no ECS, no components, no systems. Each end hangs these on its own
entities, which is what lets the server resolve a swing against the same table
the client predicted it with. A number that lived only in the client was a
number the two could disagree about, and a player whose auto-attack hits for 12
locally and 9 on the server watches their own damage numbers lie.
