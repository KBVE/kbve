# kbve-proto

The [KBVE protobuf schemas](https://github.com/KBVE/kbve/tree/main/schemas/proto)
as Rust types, generated with [prost](https://crates.io/crates/prost).

```toml
[dependencies]
kbve-proto = "0.2"
```

Each schema package is a module: `kbve.item.v1` is `kbve_proto::item::v1`. They
cover game content (`item`, `npc`, `quest`, `map`, `spell`, `dialogue` and more)
and services (`redis`, `clickhouse`, `git`, `groq` and more).

```rust
use kbve_proto::item::v1::Item;

let item = Item {
    r#ref: "fire-flask".into(),
    name: "Fire Flask".into(),
    ..Default::default()
};
assert_eq!(item.name, "Fire Flask");
assert!(item.id.is_none());
```

## Features

None are on by default.

| Feature | What it adds                                                                                                    |
| ------- | --------------------------------------------------------------------------------------------------------------- |
| `grpc`  | [tonic](https://crates.io/crates/tonic) clients and servers for the Redis and ClickHouse services, in `grpc`    |
| `json`  | Standard proto3 JSON: enums by name, unknown fields refused                                                     |

## ULIDs

A ULID is sixteen bytes in the schema and its usual 26 characters in JSON.
`ulid_text` gives you the text:

```rust
use kbve_proto::{r#type::v1::Ulid, ulid_text};

let id = Ulid { value: vec![0; 16] };
assert_eq!(ulid_text(Some(&id)).as_deref(), Some("00000000000000000000000000"));
assert_eq!(ulid_text(None), None);
```

## Changing a type

`src/gen` is generated. Change the `.proto` in `schemas/proto`, then run
`moon run kbve-proto:generate kbve-proto:descriptor`.

## License

MIT
