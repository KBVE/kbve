# `vm.proto` + `firecracker.proto` migration notes

Captured 2026-09-14 from `kbve/kbve` @ `packages/data/proto/kbve/vm.proto`
(125 lines) and `packages/data/proto/kbve/firecracker.proto` (179 lines).

**Status: landed as `kbve/vm/v1/`, and the Zod half moved with it.** The frozen
protos stay compiled so their descriptors are still checked for staleness.

---

## 1. The split was the defect

`kbve.vm` held the shapes and `kbve.firecracker` held verbs over them. Two
packages, one domain, and the seam ran through the middle of every message:
`CreateVmRequest` is a `VmSpec` and an idempotency key, `GetVmResponse` is a
`VmInfo` and a `VmResult`.

One package now, four files by concern:

| file | what |
|---|---|
| `vm.proto` | `VmStatus`, `VmExitReason`, `VmSpec`, `VmInfo`, `VmResult` |
| `vm_billing.proto` | metering, rate cards, quotes, charges |
| `vm_fleet.proto` | tiers, endpoints, capacity, quota |
| `vm_workflow.proto` | multi-step runs where each step is a VM |

The request and response wrappers did **not** migrate. They are one transport's
shape, the module defines no service over them, and nothing outside the app
reads them — the same call `kbve/osrs/v1/` made about `OSRSData`.

## 2. Defects fixed on the way in

### 2.1 Billing re-implemented the wallet

`VmCharge` carried `credits_debited` and `khash_credited` as two `uint64`
fields and a bare `ledger_id` pointing into a ledger it never named. Those two
fields are exactly `kbve.wallet.v1.CurrencyKind`'s two currencies, and
`ledger_id` is `kbve.wallet.v1.LedgerEntry.id`.

A third currency would have meant a third field here and a renumber. It is
`repeated VmChargeAmount { CurrencyKind currency; int64 delta; }` instead, and
`ledger_entry_id` is named for what it points at and optional, because an
outcome of `FREE_TIER` or `WAIVED` writes no entry.

`kbve.wallet.v1.SourceKind` gained `SOURCE_KIND_COMPUTE = 11`, so a VM charge
can say why it exists. Appending a value is not a breaking change; `buf
breaking` against `dev` is clean.

### 2.2 A quote could price something no rate card sold

`VmCostBreakdown` has `credits_per_1k_requests` and `estimated_requests`.
`VmRateCard` had no per-request rate at all, so that line of a quote could not
be derived from any card. The card carries it now.

### 2.3 `google.protobuf.Duration` is banned in this module

`AgentWorkflowDefinition.max_duration` was one. `prost-types` implements `Eq`
for `Timestamp` and not for `Duration`, so a single field of it strips the
derive from every message that transitively holds it. It is
`max_duration_seconds`, and 3 is reserved.

### 2.4 A finished run could not say why it finished

`VmResult` had `exit_code` and no reason, so a clean exit and a timeout were
indistinguishable once the process was gone — the reason existed only on the
billing event, which is emitted later and by someone else. `VmResult` carries
`exit_reason`, `started_at` and `ended_at` now.

### 2.5 A quota could name a number the ledger could not hold

`Quota.daily_credits_budget` and `.daily_credits_spent` were `uint64`;
`kbve.wallet.v1.LedgerEntry.delta` is `int64`. They are `int64`.

### 2.6 `kbve.common.UUID` → `kbve.type.v1.Uuid`

Eight fields. Ids are 16 bytes in the canonical module, not a 36-character
string.

## 3. Naming

The frozen `WorkflowStep` / `AgentWorkflowDefinition` / `WorkflowRun` are
`VmWorkflow*`. `kbve/workflow.proto` — the dashboard canvas — has its own
`Backend`, `NodeStatus` and `WorkflowRegistry`, and the two are not the same
thing: one is a DAG of VMs, the other a canvas of nodes that may target a VM
among other backends. Prefixing keeps that clear until `kbve.workflow` moves.

## 4. Open questions

1. **`VmResult` and `VmUsageEvent` overlap.** Both carry `vm_id`, an exit code,
   a duration and now a reason. They are emitted at different times by
   different components — one when the VM stops, one when billing runs — and
   collapsing them would couple the runtime to the meter. Left as two.
2. **`VmWorkflowStatus` and `kbve.workflow`'s `NodeStatus`.** Whether a VM DAG
   and the canvas share a status enum is a real question, and not this
   migration's: `kbve.workflow` has not moved.
3. **`vm_id` is a bare string.** It is the orchestrator's own handle, not a
   ULID and not a UUID, so it stays a string. If a second orchestrator ever
   issues ids in a different shape, this is where it bites.

## 5. Not in this migration

`kbve/pool.proto` sits in the same "infra" bucket by filename and is not infra:
it is a prefab and item registry for game objects, and its `ItemDefinition`
overlaps `kbve.item.v1.Item`. It belongs with the content domains, not here.
