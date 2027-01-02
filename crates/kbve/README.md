# kbve

Building blocks for [axum](https://crates.io/crates/axum) services, as used by the
KBVE sites and APIs.

```toml
[dependencies]
kbve = "0.2"
```

| Module               | What it is for                                                                  |
| -------------------- | ------------------------------------------------------------------------------- |
| `error`              | `ApiError`, one error type that answers with the right status                   |
| `markdown`           | Members' Markdown to safe HTML, with the mentions and hashtags it holds         |
| `web::astro`         | Serve an Astro build, with compressed files and its 404 page                    |
| `social`             | Open Graph and Twitter card tags                                                |
| `entity::middleware` | Request ids, rate limits and security headers                                   |
| `db`                 | A Postgres pool, with [diesel-async](https://crates.io/crates/diesel-async)     |

## Errors a client can act on

Handlers return `ApiError`, and `?` does the rest. Errors from
[`holy`](https://crates.io/crates/holy) convert by themselves.

```rust
use kbve::error::{ApiError, FieldContext};

fn age(text: &str) -> Result<u8, ApiError> {
    text.parse::<u8>().field("age")
}

assert_eq!(age("36").unwrap(), 36);
assert_eq!(age("old").unwrap_err().status(), 400);
assert_eq!(ApiError::Unavailable("database").status(), 503);
```

## Markdown from members

Raw HTML is removed, and images only load from hosts you allow.

```rust
use kbve::markdown::{RenderCtx, render};

let post = render("Hi @ada, **look** <script>alert(1)</script> #rust", &RenderCtx::default());

assert!(post.html.contains("<strong>look</strong>"));
assert!(!post.html.contains("<script"));
assert_eq!(post.mentions, ["ada"]);
assert_eq!(post.hashtags, ["rust"]);
```

## Serving an Astro site

`STATIC_DIR` sets the folder, `templates/dist` if it is not set.

```rust,no_run
use axum::Router;
use kbve::web::astro::{StaticConfig, build_static_router};

fn site() -> std::io::Result<Router> {
    let config = StaticConfig::from_env();
    config.validate()?;
    Ok(build_static_router(&config))
}
```

## Features

None are on by default.

| Feature     | What it adds                                                                      |
| ----------- | --------------------------------------------------------------------------------- |
| `gate`      | A reverse proxy that lets a request through only with a valid Supabase login      |
| `gate-auth` | Only the login checks of `gate`                                                   |
| `image-gen` | SVG to PNG                                                                        |
| `kv`        | A shared cache in Valkey, and `supabase`                                          |
| `supabase`  | Supabase clients, from [`bevy_supa`](https://crates.io/crates/bevy_supa)           |
| `wallet`    | Clients for KBVE's own wallet, store, referral and land tables                    |

`wallet` expects the KBVE database, so it is of little use elsewhere.

## License

MIT
