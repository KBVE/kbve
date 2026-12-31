---
audited: 2026-12-15
status: planned
issues: []
---

# proto-routes — the proto names the route, generators write the rest

A dashboard endpoint is written three times today: as a comment in its
`.proto`, as a route in dashboard-proxy's router, and as a path string in
`@kbve/dash`. Its access rule is a fourth thing, a `check_read(headers, "argo")`
inside the handler that nothing makes anyone write. This plan moves the route
and its rule into the proto, so a new endpoint is one `rpc` line plus the Rust
that computes its answer.

Sits beside [proto-source-of-truth](../proto-source-of-truth/README.md), which
covers content shapes and registries; this one covers live HTTP reads.

## Decisions

| Decision | Choice | Why |
| -------- | ------ | --- |
| Where a route is declared | A custom method option on an `rpc` in the proto | The proto already holds the request and response; the path and rule belong beside them |
| Option shape | `kbve.route` with `post`/`get` path and `read` (the gate's service name) | `read` is what `Gate::check_read` takes today; nothing new to learn |
| TypeScript output | A typed client per service in `@kbve/proto`, taking the caller's `DashGet` | Both apps already pass a `DashGet` into `@kbve/dash`; the client stays transport-free |
| Rust output | A route table and one handler trait per service in kbve-proto | The proxy implements the trait; the router and gate check come from the table |
| Rust generator | A protoc plugin beside `tools/protoc-gen-prost`, run by the same `render.sh` | prost writes messages; services are ours, and a plugin reads the same descriptor |
| Enums in TypeScript | Numeric schema by default for any enum used as a field | kbve-proto's serde writes enums as `i32`; per-enum config was only ever restating that |
| The gate | CI's `proto-contract` checks the new outputs like the old | One job already fails a proto that was not regenerated |

## What exists

- Generation: `kbve-proto:generate` (Rust, `crates/kbve-proto/render.sh`
  through `tools/protoc-gen-prost`), `kbve-proto:descriptor`
  (`src/descriptor.binpb`), `proto-zod:generate` (zod from the descriptor,
  configured per package in `packages/proto-zod/config/*.json`).
- CI: `proto-contract` (`schemas/proto/ci.yml`) runs `buf format`, `buf lint`,
  regenerates both sides and fails on any difference.
- Mirror review: a changed `.proto` needs a line in
  `tools/git-mirror/reviewed/proto.txt` or kbve-web's prerender drops it. Stays
  manual: it is the owner's sign-off.
- Routes by hand: `services/dashboard-proxy/src/app.rs` (router),
  `src/deployments.rs` and peers (handlers with `check_read`), `src/tests.rs`
  (the policy matrix, one row per route), `packages/dash/src/*.ts` (paths).
- `ClickHouseService` in `kbve/clickhouse/v1/clickhouse.proto` declares rpcs
  (`QueryLogs`, `QueryLogStats`, …) that are not the routes the proxy serves
  (`/dashboard/clickhouse/v1/{logs,stats,errors,volume,alerts}`). Step 4
  reconciles them.

Hand-written per enum when `deployments.proto` landed (a145c57e0): a
`constArrays`, a `numericEnums` and a `fieldOverrides` entry for each of
`ServiceStatus`, `AppHealth`, `AppSync`. Step 1 makes that the default.

## Steps

Each lands green on its own.

1. **Numeric enums by default.** In `proto-zod/codegen/field-mapper.ts`, an
   enum-typed field with no `fieldOverrides` entry maps to `<Enum>CodeSchema`
   (`z.number().int()` over the enum's values), and the emitter writes that
   schema and the name array for every enum a config's messages use. Config
   keeps only exceptions (string-coded enums some producer writes by name).
   Check: regenerate every config; the only diff is schemas that were wrong
   (`z.string()` over a field Rust writes as a number). List them in the
   commit.
2. **The option.** `schemas/proto/kbve/api/v1/route.proto` extends
   `google.protobuf.MethodOptions` with `Route { oneof verb { string get; string
   post; } string read; }`. Put it on `kbve.platform.v1` first:
   ```proto
   service ClusterReads {
     rpc Overview(ClusterOverviewRequest) returns (ClusterOverview) {
       option (kbve.api.v1.route) = { post: "/dashboard/cluster/v1/overview", read: "cluster" };
     }
     rpc Deployments(DeploymentsRequest) returns (Deployments) {
       option (kbve.api.v1.route) = { post: "/dashboard/cluster/v1/deployments", read: "argo" };
     }
   }
   ```
   Needs the owner's mirror review for both files. `buf lint` must pass
   (`RPC_REQUEST_STANDARD_NAME` may need the response named `…Response` or a
   lint exception; decide here, once).
3. **Generators.**
   - TypeScript: `proto-zod` emits `clusterReads(get).deployments()` into the
     package's schema module: posts to the path, parses with the generated
     schema, returns the type. `@kbve/dash` drops its path strings and calls it.
   - Rust: `tools/protoc-gen-kbve-routes` writes, per service, a `ROUTES`
     table (`{ method, path, read }`) and a trait
     (`async fn deployments(&self, req) -> Result<Deployments, Status>`).
     dashboard-proxy builds its router from the table, runs
     `check_read(headers, route.read)` before every handler, and its policy
     matrix test iterates the table, so a route without a matrix row cannot
     exist.
   Check: dashboard-proxy's `cargo test` matrix passes unchanged; kbve.com and
   the desktop read through the generated client; `proto-contract` checks the
   new files.
4. **Move the remaining dashboard reads.** ClickHouse
   (`logs`, `stats`, `errors`, `volume`, `alerts`) gets a `DashboardReads`
   service with the routes the proxy already serves; the old `ClickHouseService`
   rpcs stay for the service that implements them. Then telemetry. One proxy
   release per step; no path changes, so clients notice nothing.
5. **One command.** `moon run proto:gen` depends on `kbve-proto:generate`,
   `kbve-proto:descriptor` and `proto-zod:generate` in that order (zod reads
   the descriptor). An opt-in pre-commit hook in `tools/hooks` runs it when a
   staged path is under `schemas/proto`. CI stays the gate.

## Not in this plan

- gRPC. The option describes the JSON-over-HTTP routes the proxy serves; a
  service may also be served over gRPC later without changing it.
- Generating handlers' bodies. What a route computes (the Argo summary, the
  Prometheus queries) stays hand-written Rust.
- Content shapes and registries: [proto-source-of-truth](../proto-source-of-truth/README.md).

## Risks

- Every new `rpc` changes a reviewed proto's hash, so each endpoint asks the
  owner for a mirror review. Batching a service's routes into one change keeps
  that to one sign-off.
- Emitting a numeric schema where a producer writes enum names breaks parsing
  at runtime, not compile time. Step 1's diff list is the place to catch it;
  check each changed schema's producer before landing.
