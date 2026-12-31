# Majors — 2026-12-21

What each breaks here and what it waits for. Facts are from the upstream
release and upgrade notes read on 2026-12-21; nothing here is bumped yet. Each
becomes its own issue when it starts.

| Order | Upgrade | Waits for | Deadline |
|---|---|---|---|
| 1 | Envoy Gateway 1.9 -> 1.10, envoy 1.40 | 1.9.5 landed | 1.9 ends 2027-02-14 |
| 2 | kube-prometheus-stack 92 -> 96 | nothing | 95 fixes a Grafana credential leak |
| 3 | Talos 1.14 -> 1.15 | 1.15.0, better 1.15.1; 1.14.8 done | 1.14 support ends with 1.15.0 |
| 4 | Kubernetes 1.36 -> 1.37 | Agones 1.63, Envoy Gateway 1.10, 1.36.8 done | 1.36 ends 2027-06-28 |
| 5 | Longhorn 1.12 -> 1.13.1 | 1.12.2 done | none set |
| 6 | Argo CD 3.5 -> 3.6 | 3.5.13 landed | none set |
| 7 | Valkey chart 0.12 -> 1.x | a quiet window | the image pin covers CVEs until then |
| 8 | Forgejo chart 13 -> 17 | 15.0.14 landed | Forgejo 15 LTS ends 2027-07-15 |

## Envoy Gateway 1.10

- **It does not need Gateway API 1.7**, which answers the question in #150: 1.10
  is built on v1.6.1 and we run v1.6.3. Gateway API 1.7 is for the release after.
- It ships and is tested with envoy 1.40, so the four raw envoy pins
  (`gatewayclass.yaml`, headscale `edge.yaml`, `kbve-gateway.yaml`,
  supabase-gateway `gateway.yaml`) move in the same commit, by digest.
- Breaking notes to check against our objects: rate-limited 429s carry
  `Retry-After`; health checks use the backend's own HTTP version; health check
  times of `0s` are rejected; a `Backend` needs endpoints. We use no Lua, Wasm,
  OIDC, JWT or session persistence.
- Steps: CRD chart, then controller, then watch every Gateway stay
  `Programmed=True`. Prove it first on the headscale edge.

## Talos 1.15

- `talosctl gen ca|crt|csr|key|keypair` are gone; IPVS becomes a module that is
  not loaded (Cilium replaces kube-proxy, so unused); `.machine.seccompProfiles`
  and `.cluster.etcd` are deprecated but still work.
- `talosctl validate` the live config against 1.15 before the night.
- Same runbook and risks as any Talos night. Never with a Kubernetes hop.

## Kubernetes 1.37

- **No longer blocked upstream**: Agones 1.63.0 lists 1.35 to 1.37. Bump Agones
  first, on its own.
- Talos 1.14 and Envoy Gateway 1.10 cover 1.37, Envoy Gateway 1.9 does not. So
  this follows Envoy Gateway. Still to confirm: Kyverno, KubeVirt, CDI, CNPG,
  KEDA (its 2.21 patches hold dependencies at 1.36), Longhorn.
- Upstream's action-required notes: `scheduling.k8s.io/v1alpha2` is dropped,
  kubelet `eventRecordQPS: 0` now means unlimited, and the kubelet logs its
  configuration, so `nodes/logs` stays with trusted users.
- 1.38 is out, and needs Talos 1.15.

## Longhorn 1.13.1

- Skip 1.13.0: its live upgrade deleted user snapshots of V2 volumes, and it
  lacks fixes that 1.12.2 has.
- The default instance-manager NetworkPolicy loses its iSCSI rule. We set
  `restrictInternalTraffic: false`; render and confirm no policy appears.
- Diff the CRDs for a `conversion` block before syncing: an SSA sync has dropped
  the webhook's CA before.
- No downgrade, and no volume but Postgres's has a backup. Snapshot set first.

## Argo CD 3.6

- Server-side apply now implies server-side diff, and the old structured merge
  diff is gone. Expect some apps to show new drift: compare
  `argocd app diff` across all apps before and after, and pause self-heal on any
  that would delete.
- 3.6.6 and later bundle Helm 4.3.3, which refuses a JSON schema with an
  external `$ref`. `kube-policy-check` pinned to the same Helm renders every app
  and finds these in the MR.
- Resources left out by `resource.selectors` are no longer applied; we set none.

## Valkey chart 1.x

- The chart refuses our values: `dataStorage` became `persistence`
  (`requestedSize` -> `size`, `className` -> `storageClass`). The PVC keeps its
  name, so the data stays. Read its `UPGRADE.md` for the rest, and compare the
  rendered PVC with the live one before the sync.
- 1.1.1 runs Valkey 9.2.2, a minor of its own. Keep `image.tag` on 9.1 for the
  chart move, then drop the pin separately.

## kube-prometheus-stack 96

- Four majors, all small for us: 93 is operator 0.95.1 with a CRD update; 94
  stops mounting a token in Alertmanager; 95 is Grafana chart 15, which refuses
  to render with `REQ_USERNAME`/`REQ_PASSWORD` sidecar overrides and fixes
  GHSA-w924-56xw-8jfv, a leak of the Grafana admin password; 96 is a distroless
  Alertmanager.
- CRDs first, then one major per commit.
- 92.16.2 only changes labels, so it is skipped.

## Forgejo chart 17

- Stay on app 15: it is the LTS, to 2027-07-15, while 17.0 ends 2027-01-28. The
  app moves to the next LTS.
- The chart is separate, and chart 17 defaults to Forgejo 15. 14 drops the
  bundled Postgres and Valkey (we use our own); 15 randomises an unset admin
  password (ours is a Secret).

## Not read yet

external-secrets 3.0, Cube 4.0, Agones 1.63's own notes, uv 0.13, Node 26,
trixie bases, Windmill's app minors, Guacamole 1.6.
