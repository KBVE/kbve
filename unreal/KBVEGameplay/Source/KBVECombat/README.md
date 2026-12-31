# KBVECombat

Shared combat domain for KBVE games — server-authoritative damage, teams/factions, and death — built on **KBVEGameplay** primitives. Backend-agnostic: Mover pawns, CMC characters, and Mass-backed NPC proxies all fight through one interface.

Depends on KBVEGameplay (never the reverse): combat _consumes_ the stat/effect primitives; it doesn't define them.

## Pieces

- **`UKBVECombatComponent`** — server-authoritative combat state on an actor. Resolves damage against the owner's **Health stat** via `IKBVEStatTarget` (`ApplyStatDelta(HealthStatId, -Amount)`), tracks `TeamId` + replicated dead state, fires `OnDamaged` / `OnDeath`. Implements `IKBVECombatant`.
- **`IKBVECombatant`** — `GetTeamId` / `IsAlive` / `ApplyDamage`. Any actor (or its combat component) participates uniformly regardless of movement backend.
- **`FKBVEDamageEvent`** — amount, `EKBVEDamageElement`, instigator, hit location/bone.
- **`UKBVECombatStatics`** — `ApplyDamage` / `IsAlive` / `GetTeamId` / `AreHostile`; resolves a combatant whether the actor implements `IKBVECombatant` directly or carries a `UKBVECombatComponent`.

## Usage

1. Enable the plugin (pulls KBVEGameplay).
2. Add `UKBVECombatComponent` to a pawn/character that implements `IKBVEStatTarget` with a `Health` stat (e.g. `AKBVEMoverPawn`, `AchuckCoreCharacter`). Set `TeamId`.
3. Deal damage from anywhere:

```cpp
FKBVEDamageEvent Dmg;
Dmg.Amount = 25.f;
Dmg.Element = EKBVEDamageElement::Fire;
Dmg.Instigator = Attacker;
UKBVECombatStatics::ApplyDamage(Target, Dmg);   // authority-only effect
```

Damage flows through the Health stat, so it composes with KBVEGameplay effects/modifiers and replicates via whatever transport the owner uses (Iris / KBVENet).

## Resist scaling

`UKBVECombatComponent.Resistances` is a list of `FKBVEElementAffinity` (element → multiplier; `<1` resist, `>1` weakness, `0` immune). Incoming damage is scaled by the matching element before hitting the Health stat. Games seed these from npcdb affinities.

## Attack / ability driver

`UKBVEAbilityComponent` holds `FKBVEAbilityDef`s (damage, element, range, AoE radius, windup, cooldown, friendly-fire). `TryActivate(AbilityId)` (authority) runs the windup, then resolves a hit — single line trace or AoE sphere overlap on `ECC_Pawn` — and applies damage to hostile combatants via `UKBVECombatStatics`. Cooldowns tracked per ability; one windup at a time.

## Threat / aggro

`UKBVEThreatComponent` auto-binds to the owner's `OnDamaged` and accumulates threat per instigator (`ThreatPerDamage`). AI reads `GetTopThreatTarget()` to choose who to fight. `AddThreat` / `ClearThreat` for manual control.

## Death loot

`UKBVELootComponent` auto-binds to `OnDeath`, rolls its `FKBVELootEntry` table (drop rate + quantity range) on the authority, and emits `OnLootDropped(Drops, Killer)` + an `XpReward`. The game spawns the actual pickups (KBVEItemDB) — combat stays decoupled from the item DB.

## Combat-event feed

`UKBVECombatFeedSubsystem` (per-world) collects `FKBVECombatFeedEntry` events (damage, death, ability) into a ring buffer and broadcasts `OnCombatEvent`. UI (damage numbers, combat log) subscribes. Combat/ability components push automatically.

## Multithreaded / Mass path

For large-scale combat (crowds, ECS NPCs) the actor-component path is too heavy. The batched path is **parallel produce, serial apply**:

- **`FKBVECombatFragment`** + `FKBVECombatTag` — combat state (health, team, dead) on a Mass entity, no per-actor component.
- **`FKBVEDamageRequest`** — blittable POD (entity-handle targets, no UObject pointers), safe to build inside parallel jobs / Mass processors.
- **`UKBVECombatBatchSubsystem`** — `EnqueueDamage` is thread-safe (MPSC queue), so any number of producer threads enqueue concurrently. Each tick the subsystem drains the queue on the authority **game thread** and applies to the target fragments, collecting deaths and broadcasting `OnEntityDied`.

Producer pattern (e.g. a Mass combat processor): compute hits across chunks in parallel, `EnqueueDamage(...)` per hit (lock-free MPSC), never touch fragments from the worker. The single-threaded drain mutates fragments — no races, no per-entity locks. Mirrors the Rareicon combat pipeline (parallel producers + main-thread apply).

The actor path (`UKBVECombatComponent` / `UKBVECombatStatics`) stays for hero/boss-grade fighters; the Mass path is for the swarm. Both can coexist in one fight.

## Entity-target helpers

`UKBVECombatStatics::ApplyDamageToEntity(WorldContext, Target, Amount, Element, Instigator)` enqueues a `FKBVEDamageRequest` to the batch subsystem, so actor-side code can damage a Mass entity through the same call surface as actors. `IsEntityAlive` reads the entity's `FKBVECombatFragment`.

## Mass resist

`FKBVECombatResistFragment` (per-element affinities) is optional on a Mass combatant; the batch drain scales incoming damage by the matching element before applying — parity with the actor component's `Resistances`.

## Status effects

`UKBVEStatusEffectComponent` applies a `FKBVEStatusEffectDef` (authority): adds its `FKBVEStatModifierSpec` list to the owner via `IKBVEStatTarget::AddStatModifier` (Additive / Multiplicative), runs an optional DoT (`DotPerSecond` × `DotInterval`, routed through `ApplyDamage` so it composes with resists/feed), and removes the modifiers on expiry. Re-applying the same `EffectId` refreshes it; `OnStatusApplied` / `OnStatusRemoved` fire for UI.

## Mass DoT path

`FKBVECombatDotFragment` holds active DoTs (`FKBVEActiveDot`: element, damage/sec, remaining, interval) on a combatant entity. `UKBVECombatDotProcessor` (Mass `PrePhysics`) ticks them in parallel — decrement timers, and each interval **enqueue** a self-targeted `FKBVEDamageRequest` to the batch subsystem rather than mutating health in the worker. So DoT deaths, resists, and feed events flow through the same serial drain as everything else; dead entities clear their DoTs. `UKBVECombatStatics::ApplyDotToEntity` adds a DoT to an entity (which must carry the fragment).

This is the swarm counterpart to the actor `UKBVEStatusEffectComponent` DoT.

## Roadmap

- Status replication + stacking rules (stack count, diminishing returns).
- Mass status (stat-modifier) fragment for non-DoT effects on the swarm.

## License

[Sustainable Use License](https://kbve.com/legal/sul/) — see [LICENSE](../../LICENSE). Commercial use is under the [KBVE Enterprise License](https://kbve.com/legal/enterprise/).
