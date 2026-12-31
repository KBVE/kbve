---
audited: 2026-12-01
status: partial
issues: [39]
---

# kbve-webhooks — 2026-11-19

Tracked in [#39](https://gitlab.com/kbve/workspace/-/work_items/39); the plan goes when it closes.

GitLab #39, under the agent roadmap #45. A KBVE account registers an https
endpoint and receives signed events as they happen, so an agent stops polling.
Mail is the first producer (`mail.message.received`, `mail.message.sent`,
`mail.message.failed`, `mail.thread.created`); every KBVE service can emit into the same pipe.

## What already exists

| Piece | Where | Use here |
| --- | --- | --- |
| User-registered outbound hook, SSRF-safe delivery | `services/ballot/src/hook.rs` (`target`, `pinned`, `is_global`, no redirects, 5s), table `discordsh.listing_hooks` (failures, auto-off at 50, rotation) | Lift the delivery into `jedi::webhook`; ballot can adopt it later |
| KBVE signature headers | `services/workflows/src/api.rs` (`x-kbve-timestamp`, `x-kbve-signature: sha256=<hex>`, 300s skew) | Same headers outbound, so one verify snippet serves both directions |
| Retry with backoff | `services/workflows/src/exec.rs` (1s doubling, capped) | Same shape, but persisted, not in-process sleeps |
| The moment mail lands / leaves | `public.stalwart_ingest` inserts `mail.messages`; `herbmail_outbound_mark` and the pg_cron stuck sweep move `status` | A trigger on `mail.messages` sees all three, including sweep failures the service never learns of |
| pg_net | installed, unused | Not used: the database pod can reach cluster-internal addresses, and SQL cannot pin a resolved public IP |

## Design

**Outbox in the database.** New schema `events`:

- `events.outbox(id, user_id, type, payload jsonb, created_at)`: one row per event.
  Producers insert inside their own transaction, so an event exists exactly when
  its cause committed.
- `events.endpoints(id, user_id, url, secret, types text[], active, failures,
  last_status, last_at, created_at)`: `url` https only and checked again at
  send time; `secret` is the HMAC key the server must read back, so it is stored
  like `discordsh.listing_hooks.secret`: no API role can read the table, only
  the definer functions. Max 5 endpoints a user.
- `events.deliveries(id, event_id, endpoint_id, attempt, next_at, status,
  response_status, last_error)`: fan-out of an event to each matching endpoint,
  claimed with `FOR UPDATE SKIP LOCKED`.

**Mail as producer.** `AFTER INSERT` on `mail.messages` (direction `in`) emits
`mail.message.received`; `AFTER UPDATE OF status` to `sent`/`failed` emits
`mail.message.sent`/`failed`. Payload: ids, thread id, from, to, subject,
received/sent time. Never the body: the receiver fetches it with its key, so a
leaked endpoint log does not leak mail.

**Delivery in services/workflows.** A loop claims due deliveries through a
service RPC, signs, POSTs with `jedi::webhook`, and records the result:

- Headers: `x-kbve-event`, `x-kbve-delivery`, `x-kbve-timestamp`,
  `x-kbve-signature: sha256=hex(HMAC_SHA256(secret, "{timestamp}.{body}"))`.
- 2xx is delivered. Otherwise retry at 30s, 2m, 10m, 1h, 6h, then give up.
- An endpoint off after 50 consecutive failures; saving it again turns it on.
- SSRF: https only, every resolved address public, connection pinned to it,
  no redirects, 5s timeout, response body ignored.

**Management.** Session-only RPCs like the API keys: `kbve_webhook_create(url,
types)` returns the secret once, `_list`, `_update`, `_rotate`, `_delete`,
`_test` (enqueues a `ping`). Shared panel in `@kbve/astro` beside the keys
panel, on herbmail /profile and kbve.com /dashboard/account/.

## Phases

1. Migration `events_schema_init` + mail triggers + RPCs, with a migration test.
2. `jedi::webhook`: sign, verify, SSRF-safe POST (lifted from ballot), tests.
3. Deliverer loop in services/workflows + tests against a local receiver.
4. Shared webhooks panel; herbmail and kbve.com mount it.
5. Docs: verify snippet, event reference, agent guide and prompt.

Phase 1 is inert until 3 ships: events queue and age out (7 days) with
nothing delivering them.

## Status

Phases 1-5, the delivery log and `mail.thread.created` are in the tree. Still open against #39:

- The Discord bot does not subscribe; it still pulls.
- `20261215222543_events_mail_thread_created` waits on `dbmate-up`.
- Not checked live: a real endpoint receiving a signed
  `mail.message.received`.

## Open

- workflows' egress: no policy selects it (the only CNPs in `kbve` are the graph's), so 443 out is open.
- Retention: outbox and deliveries pruned after 7 days by pg_cron.
