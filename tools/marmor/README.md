# Marmor

Props the games share, each a short script in `models/`, built to a `.glb` by [Marmor](https://github.com/AndreaDev3D/Marmor).

```bash
moon run marmor:build -- letter-box --to <dir>   # the glb, and a picture to look at; <dir> from here, or whole
moon run marmor:test                             # each is whole, within its limits and the same each time
```

- A script has a line `# most <n> triangles, <n> pixels, <n> metres`, and is refused past those: pixels are the longer side of its largest picture, metres the longest side of all its parts where they stand.
- An open surface is refused, as light falls through it. A script that means it, for a sail or a leaf, has a line `# open`.
- Its last line is `game_ready(...)`, or it is refused, so all that stands still is one draw with one baked picture. What moves has a `joint` and is a node of its own.
- Up is +z in a script and +y in the glb; the front is -y, and +z in the glb.
- `pnpm --filter @kbve/marmor-models exec marmor-3d spec` prints the language, and `... skills <name>` a guide to a subject.
- Good for props, tools and buildings. Rigged characters stay with Blender and each game's own `bake/`.

Marmor is GPL-3.0-or-later and a tool only: no game or image may depend on it or carry its code.
