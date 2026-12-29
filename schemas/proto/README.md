# schemas/proto

The source of truth for every KBVE wire type, shared by Rust, TypeScript and C#.

- Files live at `kbve/<domain>/v1/*.proto`, and imports resolve from this
  directory.
- `kbve/type/v1` and `kbve/common/v1` are imported by nearly every domain, so
  change them with care.
- `kbve/common.proto` and `meme/meme.proto` are the older, unversioned pair the
  memes site still generates from. `buf.yaml` leaves both out of lint.
- Generated code goes to the project that imports it, not here.

`moon run proto:lint` checks format and lint.

`packages/proto` and `packages/data/proto` are the previous copies. They stay
until the projects that read them have moved here; make schema changes here.
