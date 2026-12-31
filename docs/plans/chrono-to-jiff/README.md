---
audited: 2026-11-26
status: partial
issues: [144]
---

# chrono → jiff

Tracked in #144.

chrono's maintainer soft-deprecated it on 2026-01-22
([chronotope/chrono#1768](https://github.com/chronotope/chrono/issues/1768)) and
RustSec lists it as unmaintained
([RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543.html), no
patched version). Both recommend jiff. This is a maintenance notice, not a
vulnerability, so the work goes crate by crate.

Target jiff 1.x: 1.0.0 shipped 2026-11-15 with an indefinite commitment to the
API. 0.2 would mean a second migration (`Zoned` becomes `ZonedDateTime`).

## What supports jiff 1 (checked 2026-11-24)

| Crate          | State                                      | Until then                                 |
| -------------- | ------------------------------------------ | ------------------------------------------ |
| diesel         | `jiff-diesel` 1.0.0; native in PR #5398    | wrappers with `deserialize_as`             |
| sqlx           | `jiff-sqlx` 1.0.0 (sqlx ^0.9)              | wrappers with `try_from`                   |
| postgres-types | jiff 0.2 only, on master too               | read `SystemTime`, convert to `Timestamp`  |
| utoipa         | `jiff_0_2` only; jiff 1 in PR #1659, open  | `#[schema(value_type = String)]`, or wait  |
| k8s-openapi    | 0.28 on jiff 0.2; master on jiff 1         | nothing; two jiffs in the lock             |

## Steps

1. Done: `jedi`, and `jobboard`'s unused `with-chrono-0_4`.
2. Done: `kbve-workflows`: JSON fields, cron matching, no SQL types.
3. Done: `discordsh-bot`, `factorio-ctl`, `kbve-mc`.
4. Done: `kbve` (`wallet`, `lot`, `referral`, the gate and github store) with
   `kbve-wallet`, and `with-chrono-0_4` left `jedi`. diesel reads `timestamptz`
   through `kbve::timestamptz` (`deserialize_as`, bound with `to_pg`), and
   tokio-postgres through wallet's `PgTs` over `SystemTime`; `jiff-diesel` would
   pull jiff 1.1. Wallet's `rfc3339` keeps chrono's wire form, tested.
5. `rows`, after utoipa releases jiff 1 support. Largest JSON and OpenAPI surface.
6. `kbve`'s `legacy-sync-db` modules: deleted, nothing enabled the feature.
   `erust` (`NaiveDateTime` → `civil::DateTime`) waits on the owner: it is a
   released crate, so either way is a 0.3.
7. Drop `chrono` from `[workspace.dependencies]`.

chrono stays in `Cargo.lock` after step 7 through lightyear, serenity, russh,
turso and arrow. A lockfile scan keeps reporting the advisory until they move.

## Differences that compile and then bite

- api-gate, chat, firecracker and rows build from their own `Cargo.workspace.toml`.
  A crate they share takes `jiff = { workspace = true }` only once each of those
  tables has it; a check from the root manifest does not notice.
- `Timestamp` arithmetic rejects days and larger, and the operator panics. Use
  `SignedDuration::from_hours(24 * n)`.
- `to_rfc3339()` writes `+00:00`; `Timestamp`'s `Display` writes `Z`. Fractional
  digits differ too. Wallet returns these strings to clients and takes some back
  as cursors, so step 4 pins the format in a test.
- chrono's `SecondsFormat::Secs` is `format!("{ts:.0}")`.
- `Timestamp` refuses to parse a string with no offset; `civil::DateTime` is the
  `NaiveDateTime` equivalent.
- `Timestamp` covers years -9999 to 9999, so postgres `infinity` still has no
  value to decode into.
