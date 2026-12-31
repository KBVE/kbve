---
audited: 2026-12-01
status: proposed
issues: [44, 45]
---

# mail-receive-rules — 2026-12-01

Tracked in [#44](https://gitlab.com/kbve/workspace/-/work_items/44); the plan goes when it closes.

GitLab #44, the last open item under the agent roadmap #45. A proposed
definition for the owner to accept by merging or reject by closing: which
receive rules a mailbox gets, and the error codes every mail refusal carries.
#45 stays open until this ships (#45's plan, option 1).

## What already exists

| Piece | Where | Use here |
| --- | --- | --- |
| Inbound verdict | `mail.ingest` (`schemas/sql/schema/mail/mail_ingest.sql`) returns `accepted`/`rejected` per recipient; `services/mail/src/transport/hooks.rs` turns it into Stalwart `discard` or `reject(550, "no such user at …")` | Rules run inside `mail.ingest`, per recipient, before the insert |
| Sender verification | `p_sender_verified` (hook's SPF result), stored as `from_verified` | A rule may match only verified senders |
| Outbound reasons | `herbmail_outbound_prepare` returns `no_username`, `bad_recipient`, `self`, `empty_body`, `too_large`, `not_a_reply`, `daily_cap`; `policy_status` in `transport/mail.rs` maps them to HTTP | Already stable snake_case: adopt as codes unchanged |
| Error body | `Failure { error }` in `schemas/proto/kbve/mail/v1/mail.proto`, built by `supa::Reject` | Gains a `code`; `error` kept for existing clients |
| User blocks | `profile.service_block` via `/mail/friends` | Covers KBVE users only; rules cover outside senders |

## Proposal

**Error codes.** `Failure` gains `string code = 2`: one stable snake_case
code per refusal, and `error` stays as the human text. Codes
already used as reasons keep their names. Each prose reason gets a code:

| Today's `error` | `code` | HTTP |
| --- | --- | --- |
| missing bearer token, invalid token, token expired, authentication failed | `unauthenticated`, `token_expired` | 401 |
| not found | `not_found` | 404 |
| message too large / `too_large` | `too_large` | 422 |
| `bad_body`, `bad_recipient`, `bad_cursor`, `bad_direction`, `empty_body` | same | 422 |
| `not_a_reply`, `no_username`, `self` | same | 403 |
| `daily_cap`, per-minute limiter | `daily_cap`, `rate_limited` | 429 |
| mail store error, relay failed | `store_error`, `relay_failed` | 502 |
| mail store unavailable | `unavailable` | 503 |

Inbound refusals get codes too, carried in the SMTP text as an enhanced
status prefix so a sending MTA's log names the rule: `no_such_user`
(550 5.1.1), `rule_rejected` (550 5.7.1).

**Receive rules, v1.** One table `mail.receive_rules(id, user_id, match,
pattern, action, verified_only, created_at)`:

- `match`: `address` (exact sender) or `domain` (sender's domain, whole match,
  never a suffix).
- `action`: `reject` (550 back to the sender), `discard` (accepted, then
  dropped silently), or `allow` (beats a `reject`/`discard` rule that also matches).
- `verified_only`: the rule applies only when SPF passed. An `allow` rule is
  always verified-only, so a forged sender cannot get past a deny rule.
- Max 100 rules a user. Evaluated in `mail.ingest` per recipient: `allow`
  first, then `reject`, then `discard`, then the current default (accept).
- Management: session-only definer RPCs like keys and webhooks:
  `mail_rule_create`, `_list`, `_delete`. No update; delete and re-create.

**Out of v1:** labels/folders, auto-reply (a bounce amplifier, and it sends
mail as the user), a per-user size cap (the service-wide body cap already
applies), and rules on outbound mail.

## Phases

1. Error codes: proto `code`, `supa::Reject` carries it, `policy_status`
   keyed on it, proto-zod regenerated, tests per code.
2. Migration `mail_receive_rules` (via `dbmate new`) + mirror in
   `schemas/sql/schema/mail/` + migration test; `mail.ingest` consults rules.
   Through `dbmate-up` only.
3. Hook maps `rule_rejected` to its 550 text. Neither a rejected nor a
   discarded message is inserted, so neither emits `mail.message.received`.
4. Rules panel in `packages/astro/src/mail/ui/`, mounted on herbmail /profile
   and kbve.com /dashboard/account in the same MR; `guides/agents.mdx` lists
   the codes.

## Open, for the owner

- Accept the v1 rule set above, or add one of the deferred kinds?
- Session-only management, or also an API key scope `mail:rules` so an agent
  can manage its person's rules?
- Expose rules on the MCP server, or keep it to the read/reply toolset?
- `discard` hides mail from its owner with no trace; keep it, or offer only
  `reject`?
