# godot

Godot addons shared by this workspace's Godot apps, one directory per addon and
one moon project each, as `unreal/` is for Unreal plugins.

An addon may be GDScript alone (`ecs`). Where one has a Rust half, that is a
crate an app's own GDExtension links, so an app ships one library however many
addons it uses. Its Godot half is the `addon/` directory, which the app links to
under `res://addons/`:

```bash
ln -s ../../../../godot/supabase/addon apps/<app>/app/addons/kbve_supabase
```

Logic with no Godot in it belongs in `crates/`, where games on other engines
reach it too. `godot/find.sh` prints the Godot 4.8 to use: `$GODOT`, the path in
the gitignored `godot/.path`, or the first `godot` on `PATH`.
