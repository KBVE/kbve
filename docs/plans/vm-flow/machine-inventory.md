---
audited: 2026-12-13
status: in-progress
issues: [329]
---

# Machine inventory, and machines people rent

Part of [vm-flow](./README.md). Today every remote machine is staff-only and
hard-coded: the gmktec in `gameOps.ts`, `dashboardNav.ts`,
`AstroVMDashboard.astro` and `pages/dashboard/vm/win-2-gmktec.astro`; the
KubeVirt VM `windows-builder` in `services/desktop-proxy/src/policy.rs` and
`vnc.rs` (`NAMESPACE = "angelscript"`); the Vibeshine upstream in
`VIBESHINE_UPSTREAM_URL` and Secret `kbve/vibeshine-config`. This plan moves
them into one table, and then lets users rent machines that are not those.

Marked **[unverified]** where the repo or a read-only look could not confirm it.

## What already exists

- **Staff gate.** `jedi::jwt_cache` reads the caller's staff bitmask through
  PostgREST with the caller's own JWT; `Gate::check` in
  `services/dashboard-proxy/src/auth.rs` (and desktop-proxy's copy) asks
  `DASHBOARD_VIEW` or `DASHBOARD_MANAGE`. Both proxies hold only the anon key.
- **Credits and Stripe.** `services/wallet/src/topup.rs` is the only Stripe
  code: Checkout for fixed packs, a hand-checked webhook,
  `store.service_apply_topup` idempotent on `stripe_event_id`, credit through
  `wallet.service_credit('topup')`. `wallet.proto` has `SOURCE_KIND_REFUND`.
- **Holds.** `wallet.firecracker_hold` / `firecracker_place_hold` /
  `firecracker_settle` (`schemas/sql/schema/wallet/wallet_firecracker.sql`)
  reserve credits before a run and settle the actual cost after, idempotent
  on an idempotency key; `wallet.service_debit` will not spend held credits.
- **Capacity by rows.** `discordsh.ad_booking_weeks` keys `(slot, week,
  place)` so a slot cannot sell more places than it has.
- **Control.** The proxy is the authority for who may type
  (`close-control.md` shape (a)): only the control holder's SDP offer may
  carry a data channel; !1004/!1112 record stream owners and refuse others'
  signalling; !1111 makes one RFB client per VM with one driver.
- **[unverified] Credit unit.** `wallet.proto` says a credit is 1/100000 USD;
  the packs in `topup.rs` give 100 credits for 100 cents. Prices below are in
  credits and wait on which is true.

## Inventory model

Proto: `schemas/proto/kbve/vm/v1/vm_machine.proto`, a sibling in
`kbve.vm.v1` rather than a new package. `Machine` (staff and proxy view),
`MachineCard` (what the web lists), `MachineList`; enums `MachineKind`
(`vibeshine_host`, `kubevirt_vm`, `kasm_workspace`), `MachineStatus`
(`active`, `maintenance`, `retired`), and `MachineCap`, the bits of a
capability mask (phase 1b, in place of a one-word `MachineAudience`).

Postgres: schema `machine`, table `machine.machines`:

| Column | Rule |
| --- | --- |
| `id` | `gen_ulid()`: 32 lowercase hex (12 time, 20 random), not a Crockford ULID |
| `slug` | URL segment, unique: `/dashboard/vm/{slug}/` |
| `name`, `detail`, `region`, `notes` | display; `notes` staff-only |
| `kind`, `status` | the enums, lowercased |
| `staff_caps`, `rental_caps` | `MachineCap` masks, no default: every row is marked when added (below) |
| `upstream_ref` | unique, one spelling per kind, spellings disjoint: a Secret name with no `/` (Vibeshine), `kasm/<deployment>` (Kasm), `<namespace>/<vm>` outside `kasm` (KubeVirt); nothing URL-shaped passes |
| `seats` | people connected at once, 1..64; a rental has 1 |
| `holds_secrets` | runs more than its user's session; a rental requires false |

The rules hold for the box, not only the row:

- **Kind and upstream are fixed.** `kind` and `upstream_ref` never change after
  insert (trigger), so a row cannot be repointed at another box.
- **Rows are never deleted.** DELETE and TRUNCATE are refused; a row is
  retired instead. A box's row cannot be deleted and added again as rental.
- **Rental is only a `rentals` VM.** `rental_caps <> 0` exactly when
  `kind = 'kubevirt_vm'` and `upstream_ref` is under `rentals/`, and only
  with one seat and `holds_secrets = false`. A staff box (the gmktec's
  Secret, `angelscript/windows-builder`) can never be marked rentable under
  any spelling.
- **The flag only goes on.** `holds_secrets` can be set but never cleared.
- **Seeded:** `win-2-gmktec` (`vibeshine-config`) and `windows-builder`
  (`angelscript/windows-builder`, confirmed in
  `kube/angelscript/manifests/vm-windows-builder.yaml`). Both are staff and
  hold secrets.
- **Not caught by the database:** two differently named Secrets that hold the
  same host URL. Adding a Vibeshine Secret is reviewed by hand.

### Capability masks (phase 1b)

Each row carries two `MachineCap` masks: `staff_caps`, what staff may do on
it, and `rental_caps`, what a lease holder gets. A caller gets the bits of
their audience's mask that their own grants reach, and nothing else. A bit
the proto does not name grants nothing.

| Bit | Cap | Staff need |
| --- | --- | --- |
| 0x01 | `LIST` | `DASHBOARD_VIEW` |
| 0x02 | `VIEW` | `DASHBOARD_VIEW` |
| 0x04 | `CONTROL` | `DASHBOARD_VIEW` |
| 0x08 | `CLIPBOARD` | `DASHBOARD_VIEW` |
| 0x10 | `AUDIO` | `DASHBOARD_VIEW` |
| 0x20 | `FILES` | `DASHBOARD_MANAGE` |
| 0x40 | `POWER` | `DASHBOARD_MANAGE` |
| 0x80 | `END_SESSIONS` | `DASHBOARD_MANAGE` |

- A `maintenance` or rentable machine gives staff nothing without
  `DASHBOARD_MANAGE`; a `retired` one gives nobody anything.
  `machine.staff_caps_for` computes it.
- Bits outside 0xff are refused, and a non-zero mask must hold `LIST`.
- A renter never holds `END_SESSIONS`.
- On a rentable VM, staff hold only `LIST`, `POWER` and `END_SESSIONS`: they
  can find, restart and empty it, never watch or drive the renter's screen.
- Marked: `win-2-gmktec` 223 (all but `FILES`), `windows-builder` 71 (`LIST`,
  `VIEW`, `CONTROL`, `POWER`: one staff driver at a time), `kasm-vpn` 95 (all but
  `FILES` and `END_SESSIONS`). All three have `rental_caps = 0`.
- The masks are an upper bound. The proxies still decide per action, and a
  feature the upstream lacks stays off whatever the bit says.

The guard trigger's function belongs to the migration user. Nobody else may
execute it, so `service_role` cannot run it, own it or drop it.

RLS forced. `service_role` may SELECT and nothing else; anon and
authenticated have no schema usage. Writes in phase 0 come only from
migrations; phase 3 adds `machine.service_upsert` / `_set_status`, SECURITY
DEFINER, which require `STAFF_PERMISSION_ADMIN` or `SYSTEM_CONFIG` on the
actor and append to `machine.audit`.

**How the proxies read it.** Each proxy gets its own login role
(`machine_reader`, the `firewall_publisher` pattern, owned by CNPG
`managed.roles`, per `docs/plans/per-service-db-roles`) with SELECT on every
column but `notes`, and on leases. RLS is forced, so that role also needs its
own `FOR SELECT TO machine_reader` policy on each table (the
`firewall_publisher_read` pattern). Without one it reads zero rows and fails
closed. The proxy loads the inventory at boot and
every 30 s. Until the first load succeeds it refuses every machine (503).
After that a failed refresh keeps the last good copy for staff machines for 5
minutes and refuses rental machines at once.

- [unverified] Neither proxy connects to Postgres today. A direct connection
  is new for them. The other way is PostgREST with a role JWT, which needs the
  authenticator to be granted that role.

**Credentials.** Per machine, never in the table. A Vibeshine host's
`upstream_ref` names a Secret (`vibeshine-config` for the gmktec), and that
Secret holds `url`, `api-token`, `webrtc-token` and `public-host`. It is
mounted into dashboard-proxy as `/etc/machines/<ref>/`. A row whose Secret is
not mounted is refused. This means adding a machine is a SealedSecret, a
volume and a row, and the proxy needs no RBAC on Secrets. KubeVirt and Kasm
use desktop-proxy's existing service account. Its RBAC today covers
`angelscript` and `kasm`. A rental VM's screen comes over the KubeVirt `vnc`
subresource through the API server, so desktop-proxy needs a Role in
`rentals` granting `virtualmachineinstances/vnc` (and start/stop on
`virtualmachines`).

**How the web lists machines.** `public.kbve_machine_list()` returns
`MachineList`. It is SECURITY DEFINER, granted to authenticated, and keyed on
`auth.uid()`. It lists:

- staff machines on which the caller holds `LIST`, each card with the
  `caps` they hold there. `maintenance` machines are listed only to
  `DASHBOARD_MANAGE`.
- rental machines on which the caller holds a lease that is pending or in
  force.

It never returns `upstream_ref` or `notes`. Bookable machines are a separate
listing (phase 6).

## Access

One decision, one place: a `machine_access` module in `crates/jedi`, next to
`staff_perm`, used by both proxies:

```
decide(caller: &TokenInfo, machine: &Machine, lease: Option<&Lease>, need: Need) -> Allow | Deny(reason)
```

- `status = retired`: deny. `maintenance`: only `DASHBOARD_MANAGE`.
- `Need` becomes a `MachineCap` bit. Staff: allowed when
  `staff_caps_for(staff_caps, …)` holds it.
- Renter: allowed when `rental_caps` holds it and the caller has an active
  lease on this machine with `now` in `[starts_at, ends_at)`.
- Staff Manage may force-end a renter's session through `END_SESSIONS`, and
  that is audited. Staff View gets nothing on a rental machine.
- A firewall ban on `global` denies (`firewall.is_banned`).

The lease is read per request from `machine.leases`, and cached per
`(user, machine)` for at most 15 s.

The proxies already keep a map of live sessions to their owners (`sessions.rs`
and the VNC hub). A 15 s ticker re-decides every live session. When a session
is now denied, the proxy ends it: `DELETE` on the Vibeshine host session, or
close frame 1008 on VNC.

**Audit.** Every allow, deny, force and cut is logged at info with user,
machine, need and reason (already the style of !1004). Lease lifecycle rows
are their own record. `machine.audit` holds admin writes.

## Rentals

`machine.leases`:

| Column | Rule |
| --- | --- |
| `id`, `machine_id`, `user_id` | ULID, FK, `auth.users` |
| `starts_at`, `ends_at` | whole hours; length 1–12 h |
| `state` | `pending` (paid, not started), `active`, `ended`, `cancelled`, `revoked` |
| `idempotency_key` | the booking request's (UUID) |

Holds and charges are keyed per lease segment, the booking or one extension
(see Billing), so a lease's money lives in its segments, not in one column.

- **No double booking.** `EXCLUDE USING gist (machine_id WITH =,
  tstzrange(starts_at, ends_at) WITH &&) WHERE state IN ('pending',
  'active')`. `btree_gist` is installed (`mc_lot_system`). A rental machine
  has `seats = 1`: one renter per box. Sharing a rented screen with a guest is
  a later choice.
- **Allocation.** `machine.service_book(user, machine | kind, start, hours,
  key)`. It takes the first free machine of a kind when none is named, places
  the hold, and inserts the lease. All of this runs in one transaction.
- **One lease per user at a time**, by a partial unique index on `user_id`.
- **Start.** A sweep flips `pending` to `active` at `starts_at` and starts the
  VM (desktop-proxy already starts VMs with Manage; here the sweep does it).
- **End.** At `ends_at` the sweep marks the lease `ended`. The proxies' ticker
  cuts sessions within 15 s. Then the machine is wiped (below), and it stays
  in `maintenance` until the wipe succeeds.
- **Extend.** Allowed if the next hours are free. It is a new segment with
  its own hold, and it moves `ends_at` forward, as long as the lease has not
  ended. It cannot grow the first hold, because a hold is one row per id and
  `place_hold` is idempotent on `(id, account, amount)`: a second amount
  under the same id is a mismatch.
- **Control.** The renter holds control on their machine. Staff Manage can
  force-take it, which is audited and ends the renter's input session per
  `close-control.md`. There are no watchers on a rental unless the owner
  decides otherwise.
- **Abuse.**
  - CPU and memory are capped by the VM spec.
  - Egress is capped (below), and port 25 is blocked.
  - Each user can hold one lease at a time.
  - A firewall ban ends a lease.
  - Stripe disputes are **new work**: `topup.rs` handles no dispute or refund
    event today. Credits are fungible, so a disputed top-up cannot be traced
    to the lease it paid for. The dispute handler would claw back the disputed
    credits, ending leases if the balance cannot cover them, and mark the
    account.
  - The ToS needs a rental clause [owner].

## Billing

This reuses what exists: there is no new payment path.

- **Price.** `credits_per_hour` on the machine row (phase 5 migration).
  Renters buy credits through the existing Stripe top-up.
- **Booking.** Place a hold for `hours × rate` per segment.
  - A hold only reserves if the spend checks count it. Today
    `wallet.service_debit` and `firecracker_place_hold` subtract only
    `wallet.firecracker_active_hold_total`, so a separate `machine_hold` table
    would reserve nothing.
  - Either generalise the table to `wallet.hold (id, account, purpose, amount,
    …)` and make the total sum it, or make that total also sum a
    `machine_hold` [decision]. The first is one place to change and the one I
    would pick.
- **Settle.** When a segment ends, settle the way `firecracker_settle` does:
  1. lock the account;
  2. lock and **delete that segment's own hold first**, because
     `service_debit` refuses to spend held credits, including the ones it is
     settling;
  3. `wallet.service_debit` with a new `SOURCE_KIND_MACHINE_LEASE`.

  A failed debit rolls the delete back.
  - The idempotency key is a UUID: UUIDv5 over `lease_id:segment:hours`, so a
    retried sweep never charges twice.
  - Whole booked hours are charged; an early leave is not refunded.
- **Refunds.**
  - An outage or wipe failure on our side, or a staff revoke, refunds the
    unused hours with `SOURCE_KIND_REFUND`. The key is a UUIDv5 over
    `lease_id:refund`.
  - Cash refunds of credits stay a manual Stripe action, as they are today.
- **Ledger.** It is the wallet ledger; no second one is kept.
  Each segment's hold id and ledger entry id tie a lease to its money.
- **Taxes** are out of scope. Stripe Tax on top-ups is the later path.

## Isolation for renters

This is a hard requirement. A machine passes every check below before it
may carry rental bits.

- **Never the gmktec.** It is the `gmktec/windows/pwsh` GitLab runner and a
  WireGuard peer (`10.10.0.5`), and it is seeded with `holds_secrets = true`.
  The same goes for `windows-builder`: it is the KubeVirt GitLab runner
  (`kube/kubevirt/runner`) and holds the `windows-builder-admin` Secret. Both
  are seeded as staff. Neither upstream is under `rentals/`, and an upstream
  never changes, so no row for either box can be rental.
- **Dedicated.** Rental machines are KubeVirt VMs in their own namespace
  (`rentals`) and run nothing else: no runner, no autologon of an admin, and
  no service account token mounted. Bare-metal rentals are out of scope
  [decision].
- **Wiped per lease.** The VM is deleted and recreated from a golden
  DataVolume snapshot at every lease end. No disk survives a renter.
  - [unverified] CDI snapshot clone on Longhorn; `memory:
    cdi-apiserver-stale-cert` says CDI has been unreliable.
- **Non-admin Windows account.** The golden image has a local standard user
  for the renter and no admin session. Its password is minted per lease and
  passed to the guest at boot (sysprep unattend or cloud-init), never stored
  in the table.
- **Network.**
  - A NetworkPolicy on `rentals` allows egress to `kube-dns` (UDP/TCP 53)
    and the internet only.
  - For IPv4 it denies `10.0.0.0/8` (cluster and `10.10.0.0/16` WireGuard),
    `172.16.0.0/12`, `192.168.0.0/16`, `100.64.0.0/10`, `169.254.0.0/16`, and
    TCP 25.
  - IPv6 egress is denied outright, unless the cluster is dual-stack and the
    ULA, link-local and cluster ranges are listed. [unverified] whether it is
    dual-stack.
  - Ingress is deny-all. The screen comes over the KubeVirt `vnc` subresource,
    API server to virt-handler, not as pod traffic. [unverified] that
    virt-handler's connection to the launcher pod is not caught by the
    namespace policy.
  - No WireGuard, and no route to the cluster API.
  - Bandwidth cap: [unverified] how the cluster's CNI applies a per-VM rate
    limit.
- **Input control** per `close-control.md`: the proxy grants the data channel
  only to the lease holder and cuts it at expiry. For VNC, !1111's single RFB
  client drops non-drivers' input.
- **Credentials per machine.** Each machine has its own Secret or VM, and no
  token is shared between machines. `upstream_ref` is unique, and its
  spellings are disjoint across kinds.
- **Streaming.** VNC through desktop-proxy works today. Vibeshine inside a
  rental VM needs a GPU and direct UDP to the VM without a relay (#322).
  [unverified] Whether any cluster node can do either.

## Migration from hard-coded machines

The web keeps its routes. `/dashboard/vm/{slug}/` becomes one page that reads
the card and picks the Vibeshine or VNC player by `kind`. The win-2-gmktec
page stays as a redirect to it.

## Phases, each with its smallest first MR

| # | What | Smallest first MR | Behaviour change |
| --- | --- | --- | --- |
| 0 | Plan, proto, `machine.machines` seeded with win-2-gmktec and windows-builder | this one (`wt/vm-inventory`) | none; nothing reads it |
| 1 | Seed the Kasm workspaces (`kasm/<deployment>`); `kbve_machine_list()`; the dashboard lists from it | migration + RPC + web list, same machines shown | none for staff |
| 1b | Capability masks: every machine marked with `staff_caps` and `rental_caps` in place of `audience`; the list returns the caller's `caps` | migration + `MachineCap` in the proto | none for staff; marks what phase 2 enforces |
| 2 | Proxies read the inventory; `jedi::machine_access::decide`; dashboard-proxy finds the Vibeshine upstream by slug; desktop-proxy checks VM names against the inventory instead of `valid_name` | the `machine_reader` role with its own RLS policies + desktop-proxy VM check | an unknown VM name is refused |
| 3 | Admin writes with audit; a staff page to edit machines | `machine.service_upsert` + `machine.audit` | admins edit rows without a migration |
| 4 | Leases without money: staff grant a user a lease by hand; the proxies enforce it and cut at expiry; the first rental VM built to the isolation list | `machine.leases` + the proxies' 15 s ticker | first non-staff access, to one test VM |
| 5 | Billing: price, hold, settle, refund | `credits_per_hour` + hold/settle functions + `SOURCE_KIND_MACHINE_LEASE` | leases cost credits |
| 6 | Self-serve booking, extension, bookable listing | the booking page | users rent on their own |

Each migration goes through `dbmate new`, is mirrored into
`schemas/sql/schema/machine/`, and is applied by the owner through
`dbmate-up`. Each proto change needs its line in
`tools/git-mirror/reviewed/proto.txt`, signed off by the owner.

## Open decisions for the owner

1. Is a renter's screen VNC only to start with, or is the goal Vibeshine in a
   GPU VM? The second needs hardware and direct UDP.
2. Rentals on KubeVirt in-cluster only, or also bare metal such as a second
   mini PC? Bare metal needs its own wipe story (PXE reimage).
3. Should hourly blocks be charged whole, or metered per minute from a hold
   (the firecracker style)?
4. Generalise `firecracker_hold` into one `wallet.hold`, or keep a
   `machine_hold` and widen the hold total to count it? Either way, every
   hold must count in the total that `service_debit` checks.
5. Which is the credit unit: 1/100000 USD or 1 cent? `wallet.proto` and
   `topup.rs` disagree.
6. The `seats` values for the gmktec and windows-builder (both seeded as 4
   [unverified]). Rentals are fixed at 1; would a guest ever be allowed?
7. Do the proxies get a direct Postgres login (`machine_reader`), or a
   PostgREST role JWT?
8. ToS text for rentals: acceptable use, no refund on early leave, and data
   wiped at the end.
9. ~~May staff with View, not Manage, still see a rental machine's card?~~
   Decided by the masks: on a rentable VM staff hold only `LIST`, `POWER`
   and `END_SESSIONS`, which a row may grant to Manage.
10. What happens on a Stripe dispute, given credits are fungible: claw the
    credits back, end the user's leases, or ban the account?
