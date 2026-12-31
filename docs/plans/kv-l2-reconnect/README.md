---
audited: 2026-11-26
status: done
issues: [151]
---

# KvCache — L2 that heals itself

Tracked in [#151](https://gitlab.com/kbve/workspace/-/work_items/151).

A service that boots before Valkey accepts connections runs L1-only for the
rest of its life. Nothing says so after the one boot warning, and nothing
brings it back short of a restart.

## What happened

2026-10-17: the node restarted everything at once. `kbve-bbs` came up while
Valkey still refused connections and logged, once:

```
WARN jedi::state::kv: [KvCache] L2 disabled: Valkey pool build failed
  error=KV pool init failed: IO Error: Os { code: 111, kind: ConnectionRefused, ... }
```

Valkey was back seconds later. bbs never looked again. Its chat and post
limiters treated a missing counter as "refuse", so every caller got
`-- slow down --` while Discord lines kept arriving over IRC, which has its own
10s reconnect loop. Fixed at the caller in `62d1d38b` and `983a51ae`: bbs now
falls back to in-process windows. The cause is still in jedi.

## Cause

`build_valkey_pool` in `crates/jedi/src/state/kv.rs` sets
`ReconnectPolicy::default()` (constant 1s, `max_attempts: 0` = forever) and
then awaits `pool.init()`. fred's `Config::fail_fast` defaults to `true`, and
under it the reconnect policy only covers connections that drop *after*
succeeding once. A first connection that fails is returned as an error,
`from_env` maps the error to `l2: None`, and the pool is gone.

## Fix

1. In `build_valkey_pool`, set `config.fail_fast = false` before building the
   pool. The existing reconnect policy then also governs the first connection.
2. Replace the awaited `pool.init()` with `pool.connect()` plus a bounded
   `wait_for_connect()` (a few seconds). On timeout, log once and **keep the
   pool**. The connection tasks keep retrying in the background.
3. While the pool is disconnected, commands fail at the existing 750ms
   `default_command_timeout`, so every `Option`-returning call degrades exactly
   as it does today for a transient error. No caller changes.
4. A URL that does not parse still fails `from_env` and stays L1-only: a bad
   config should not retry forever.
5. Add `KvCache::l2_connected() -> bool` (fred `is_connected` across the pool)
   for the next section.

Test: start a cache pointed at a closed port, then bind a listener there (or
start a throwaway valkey in the test), and assert `check_rate` goes from `None`
to `Some` without rebuilding the cache.

## Seeing it

The failure stayed hidden because the only signal was one boot-time line.

- Surface `l2_connected` in each service's `/health` payload as detail, not as
  readiness. A cache miss should not pull a pod from the Service.
- Export it as a gauge (`kbve_kv_l2_connected`) next to the cache hit metrics,
  and alert on 0 for more than 2 minutes. The rule needs the
  `release: monitoring` label, or Prometheus never loads it.

## Callers to audit once L2 heals

`KvCache::from_env` is used by bbs, the chat gateway, forum, wallet, the
discordsh bot and the cryptothrone gameserver. For each `Option` result, decide
what `None` means:

| Caller | `None` today | Wanted |
| --- | --- | --- |
| bbs chat / post limiters | in-process window | keep |
| bbs claim (`api.rs`) | allow (fail open) | in-process window, same `Limiter` |
| chat gateway `ratelimit.rs` | in-process window | keep |
| forum, wallet, discordsh, cryptothrone | L1-only reads | fine as a cache; check that nothing stores *state* only in L2 |

wallet and discordsh deserve a closer look. If either keeps idempotency keys or
locks in Valkey, a silent L1-only process loses that guarantee, not just speed.
One hand-off already lives only in L2: discordsh's blocklist sync writes
`chat:filter:words` and the chat gateway reads it, so a down L2 on either side
freezes the word list without a word.

## Order

1. ~~jedi fix and test~~: `428a48f7`, with `l2_connected()`. Verified against
   cluster Valkey; it attached 6.5s after the port came up.
2. ~~Release each consumer image on its next cut~~: every consumer has been
   released since.
3. ~~Health detail~~: `jedi::state::kv::health_detail` puts `kv_l2` in the
   `/health` body of bbs, chat, forum, wallet, discordsh, mail and profile
   (mail and profile through their API key limits' cache). `KvCache` logs each
   connected/disconnected transition, which the log triage reads. The gauge
   and alert are dropped: no consumer serves `/metrics` (!782). The
   cryptothrone gameserver has no HTTP server and gets the log line only.
4. ~~Caller audit~~: bbs claim uses `Limiter` (`5fff7497`); wallet's ledger
   read is tagged `wallet:caller:{user}` like its balance read; the chat word
   list fallback is #263.
