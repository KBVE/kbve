# Godot ECS

Worlds, entities, components and systems for Godot 4.8 projects, in GDScript.
Friendslop was built on it.

    addons/GodotECS/    the ECS: ECSWorld, ECSEntity, ECSComponent, ECSSystem,
                        ECSRunner, and ECSScheduler for systems on threads
    addons/GodotUtils/  the events and packing it is built on
    addons/KBVEECS/     ObserverHub, which tells of components as they come and
                        go, and Relations, which link one entity to another

The first two are vendored: see [VENDORING.md](VENDORING.md) before a change.
KBVEECS is KBVE's own, written for Friendslop.

No pipeline has Godot yet, so its tests run by hand alone. Before a first
project takes it, it needs a CI job with a pinned Godot.

## Using it

Copy or link all three folders into a project's `addons/`. They have no plugin
to turn on.

    var world := ECSWorld.new("fx")
    var spark := world.create_entity()
    spark.add_component("Fades", ECSDataComponent.new(0.4))
    for seen in world.multi_view(["Fades"]):
        print(seen.entity.id(), seen.Fades.data)

`multi_view` gives a copy of what is there now: ask again after a change.

It is for what a game shows: effects, animation, interface. In a game with a
server the rules are in its Rust simulation (ChuckRPG's is
`apps/chuckrpg/game/sim`), and its tables in `docs/*db`.

## Tests

    GODOT=<the 4.8 binary> moon run godot-ecs:test-engine
