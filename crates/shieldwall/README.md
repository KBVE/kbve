# shieldwall

The checks of the KBVE firewall ([docs/plans/firewall](../../docs/plans/firewall/README.md)),
run in-process by every Rust service. The rules come from a
`kbve.platform.v1.FirewallSnapshot` (`schemas/proto/kbve/platform/v1/firewall.proto`).

- `normalize`: normalisation v1, the form text and word patterns are compared in.
  Its vectors are in `tests/normalization_v1.json`; any other reader of the
  snapshot must pass them.
- `Filter`: a snapshot's word rules, matched in one scan per match kind.

- `Bans`: a snapshot's bans, looked up as `firewall.ban_effect` does; an
  address matches any banned range holding it.
- `Limiter`: fixed-window limits counted through a `Counter` (Valkey), falling
  back to a bounded per-process `Local` whenever the store cannot answer. An
  IPv6 address is counted by its /64; a subject that is not one of its kind is
  counted under one shared name, never skipped. CONCURRENT limits are not
  counted yet.
- `client_ip`: `X-Forwarded-For` counted from the right by trusted hops,
  `CF-Connecting-IP` only from a Cloudflare peer.
- `Firewall`: the last good snapshot and `check` of a `FirewallCheckRequest`
  (bans, then limits, then text), with `health` and verdict counts.

A Valkey `Counter` must make `add` with `by = 0` a plain read (no key made),
set the expiry in the same step as the first count, and time out to `None`.
