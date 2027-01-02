[![jedi](https://kbve.com/assets/images/brand/crates/jedicrate.png)](https://kbve.com/application/rust/#jedi)

# jedi

The shared backend toolkit of the KBVE services: caches, database pools, signed
webhooks, game server consoles and clients for the services around them.

```toml
[dependencies]
jedi = "0.3"
```

## Always there

| Module            | What it is for                                                                    |
| ----------------- | --------------------------------------------------------------------------------- |
| `webhook`         | Send signed webhooks to public https addresses only, and check the ones you get   |
| `rcon`            | Source RCON client, for Minecraft, Factorio and other servers that speak it       |
| `state::fresh`    | Keep one value from a slow upstream, fetched once however many callers ask        |
| `builder`         | Chain rules that clean and check a value                                          |
| `auth`            | JWT, API key and client address helpers for [axum](https://crates.io/crates/axum) |
| `transport::http` | Security and cache headers for axum services that serve a static site             |
| `entity`          | `JediError`, ULIDs, hashing, and GitHub and Groq clients                          |

## Features

None are on by default.

| Feature      | What it adds                                             |
| ------------ | -------------------------------------------------------- |
| `aws`        | S3 client and backup summaries                           |
| `clickhouse` | Queries with bound parameters                            |
| `forgejo`    | Forgejo API client                                       |
| `grpc`       | tonic, with health and reflection                        |
| `itch`       | itch.io builds and downloads                             |
| `observ`     | A `tracing` layer that reports errors                    |
| `postgres`   | Pooled Postgres over TLS, with read replicas             |
| `prometheus` | Metrics for axum                                         |
| `twitch`     | Twitch chat                                              |
| `valkey`     | Valkey or Redis, and a cache with memory in front of it  |

## Signed webhooks

The signature is `sha256=` and the hex HMAC-SHA256 of `{timestamp}.{body}`. It is
good for five minutes.

```rust
use jedi::webhook::{sign, verify};

let body = br#"{"event":"ping"}"#;
let signature = sign(b"secret", 1_700_000_000, body);

assert!(verify(b"secret", 1_700_000_000, body, &signature, 1_700_000_060));
assert!(!verify(b"secret", 1_700_000_000, body, &signature, 1_700_000_900));
```

## Game server console

```rust,no_run
use std::time::Duration;
use jedi::rcon::{RconClient, RconEndpoint, RconError};

async fn players() -> Result<String, RconError> {
    let server = RconEndpoint::new("127.0.0.1", 25575, "password");
    let mut console = RconClient::connect(&server, Duration::from_secs(3)).await?;
    console.exec("list").await
}
```

## One value from a slow upstream

Callers that arrive during a fetch wait for it and share the result.

```rust
use std::{sync::Arc, time::Duration};
use jedi::{entity::error::JediError, state::fresh::Fresh};

async fn rate(cache: &Fresh<u32>) -> Result<Arc<u32>, JediError> {
    cache.get(|| async { Ok(42) }).await
}

let cache: Fresh<u32> = Fresh::new(Duration::from_secs(60), Duration::from_secs(5)).or_stale();
assert!(cache.last().is_none());
```

## Moving from 0.2 to 0.3

- The ClickHouse query builders return `BoundSql`. Run it with
  `query.select(config).await`: sending only `query.sql` loses the values.
- `PgPoolConfig` has a new field, `acquire_timeout`. The built-in configuration
  uses three seconds.
- New, and optional: `logs::run_query_window` and `logs::run_stats_window` take a
  time window, and `ItchClient::versions_from_uploads` reuses a list of uploads.

## License

MIT
