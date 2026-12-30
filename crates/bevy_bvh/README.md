# bevy_bvh

Rays against what is drawn, on [`obvhs`](https://crates.io/crates/obvhs): for
picking, sight and baking. Physics stays with avian, whose rays meet colliders
and are never a frame old.

```rust,ignore
app.add_plugins(BvhPlugin);

commands.spawn((Traced::Mesh, Mesh3d(wall), transform));
commands.spawn((Traced::Capsule { a: Vec3::Y * 0.3, b: Vec3::Y * 1.5, radius: 0.3 }, transform));

fn under_cursor(rays: SceneRays) {
    let hit = rays.cast(ray, 60.0); // entity, triangle, distance
}
```

| | |
| --- | --- |
| `MeshTree` | One per mesh, in the mesh's own space, shared by every copy of it |
| `SceneTree` | One over the placed things: meshes, capsules, cuboids |
| `SceneRays` | The system parameter: a ray, in place, against the last good scene tree |

## Off the frame

Both trees are built on bevy's async compute pool and swapped in on a later
frame. A build under way is always let finish, then the next one starts with
whatever changed meanwhile, so a thing that moves every frame is still followed.
The frame copies only what changed, and at most about 1 MB of mesh at a time.

On wasm that pool is the page's own thread, so builds there do take frame time.

## What to know

- The scene tree can be some frames old. A thing struck may have moved or be
  despawned; look it up before using it.
- After moving the whole world (a floating origin), call `Scene::carry` with
  what moved it. Until a tree built since is in, rays are taken back by as much.
- A mesh loaded `RENDER_WORLD` only may have no triangles left to read. Give it
  a tree with `MeshTrees::insert`.
- A skinned figure's triangles are not where they are drawn: use a capsule or a
  cuboid.
- Hidden things are still struck. Filter with `SceneRays::cast_where`.

`cargo bench -p bevy_bvh` times rays against trying every triangle, the builds,
and what the plugin takes of the main thread.
