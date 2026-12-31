# Secrets audit: kbve/workspace (read-only), 2026-11-12

Scope: working tree (17,133 tracked files) and all of git history (`--all`, 4,286 commits; the oldest commit is 575f792d from 2026-09-16, so history from before this repo was re-rooted is **not** included). Also covered: client source, live bundles from kbve.com and discord.sh, CI config, and Dockerfiles.
Tools: gitleaks and trufflehog are not installed, so I used regex scans (`git grep`, plus `git log -p -U0` piped through perl) for PEM private keys, JWTs, glpat/glrt/ghp/github_pat/gho, AKIA, xox*, sk_live/sk-ant, sbp_, Discord bot tokens, DB/AMQP URLs with passwords, kube client-key-data, base64 PEM, Discord/Slack webhooks, npm authTokens, Steam/Hetzner/Cloudflare key assignments, high-entropy `secret|token|password|api_key = ...` values, and 64-hex strings.
Liveness was checked by comparing sha256 prefixes of the repo value and the in-cluster value (`kubectl get secret`, read only). No credential was used against any service.

## Findings

| Sev | Type | Location | Live? | Rotate? |
|---|---|---|---|---|
| **HIGH** | ClickHouse password in plaintext (`logflare` user, `kilobase/clickhouse-logs`), passed as a `--from-literal` | `kube/functions/manifests/seal-ch-logs-credentials.sh:14`, added in 06854f67 (first commit that carries the file) | **Yes.** matches the live `kilobase/clickhouse-logs` `.data.password` | **Yes** |
| MEDIUM | ClickHouse `admin` stored as an unsalted `password_sha256_hex`, with `networks/ip: ::/0` and `access_management: 1` | `kube/clickhouse/manifests/clickhouse-installation.yaml:9-12` | Yes. Matches the live CHI spec | Only if the password is weak or reused. An unsalted SHA-256 in a public repo can be brute-forced offline. The Service is ClusterIP-only, which mitigates this. |
| LOW | Steam upload job (`STEAM_CONFIG_VDF`, `STEAM_WEB_API_KEY`, `STEAM_BUILDER_USER`) runs on the general `kbve-k8s` runner, not the protected deploy runner | `apps/rareicon/ci.yml:847-885` | n/a | No. Confirm in GitLab that these variables are marked Protected, or move the job to the protected deploy runner the way `services/windmill` does. Its on_failure artifact (`dist/steam/output/steamcmd.log`) holds the steamcmd log. upload.sh writes config.vdf to `$HOME`, not into the artifact path. |
| LOW | `services/kilobase/.dockerignore` does not exclude `.env` | `services/kilobase/.dockerignore` | n/a | No. CI contexts are clean clones, so the exposure is local builds only. |
| INFO (known) | `GITLAB_PUSH_TOKEN` is runner-wide in every job pod, including MR pipelines | `kube/gitlab/runners/manifests/values.yaml:145-160`; used in 16 ci.yml files as `https://oauth2:${GITLAB_PUSH_TOKEN}@` | (not re-researched) | Already tracked. |
| INFO | Operator script prints a freshly generated password to the terminal by design | `kube/chuckrpg/rotate-symbol-archive-password.sh:141` | local only | No |

## Fixes
1. **Rotate the ClickHouse `logflare` password.** Then change `seal-ch-logs-credentials.sh` to read it from an env var or prompt (`${CH_LOGS_PASSWORD:?}`), like the other `seal-*.sh` scripts, reseal, and update the ClickHouse user and the `kilobase/clickhouse-logs` consumers. The old value stays in history, so a rewrite is not worth doing; rotation is the fix.
2. ClickHouse admin: move the hash out of git. Use `admin/k8s_secret_password_sha256_hex` (Altinity supports k8s-secret-sourced user passwords) backed by a SealedSecret or ExternalSecret, and narrow `admin/networks/ip` from `::/0` to the pod CIDR. If the current admin password is short or dictionary-like, rotate it.
3. Steam: check that the CI variables are Protected and Masked. Better, run `rareicon-steam-upload` on the protected deploy runner.
4. Add `.env` and `.env.*` to `services/kilobase/.dockerignore`.
5. Optional: install gitleaks and add a pre-commit or CI `gitleaks protect` job. Run the same scan over the pre-2026-09-16 history (the old repo or GitHub mirror) if it is still public.

## Ruled out (false positives / by design)
- **Supabase anon JWT.** One key(`role: anon`, exp 2030) is in 7 places: kbve, discordsh, herbmail, memesh, rareicon web, the rareicon game `signin.rs`, and packages/rn. No `service_role` JWT appears in the tree, in history, or in the live bundles (the `cm9sZSI6InNlcnZpY2Vfcm9sZSI` pattern found 0 hits).
- **Live bundles.** I fetched 9 chunks from kbve.com and 9 from discord.sh (index, Head, ReactNav, DashboardNav, auth, auth-anon, useAuthBridge, authBridge, discordshEdge, navAuth, ReactServerGrid, ...). The only secret-like item is the anon key above. There are no internal hosts or IPs. Hosts seen: supabase.kbve.com and metrics.kbve.com, both public.
- **Dashboard proxies.** The kbve web source references admin endpoints (`/dashboard/*/proxy`, `/api/v1/admin/*`). Unauthenticated GETs to the argo and grafana proxies return 401. `kasmService.ts:194` builds a `svc.cluster.local` URL string as data. That is not a secret.
- `PUBLIC_REEL_TOKEN` (`reelService.ts:184`) is a dev-only override and is not set in builds.
- `crates/jedi/src/auth/jwks.rs:255` holds an ES256 PEM inside `#[cfg(test)]`. It is a test fixture, and its public x-coordinate appears nowhere else.
- **Netcode keys.** `DEV_PRIVATE_KEY = [0u8;32]` is in bevy_kbve_net, rareicon server, and the client. The servers refuse it in the cluster or without `RAREICON_DEV`. The live `rareicon/rareicon-netcode` and `kbve-mmorpg/kbve-mmorpg-netcode` secrets are 64-hex values that are not the zero key (fingerprints compared).
- **Rows `OWS_API_KEY` GUID** in `services/rows/moon.yml`, e2e specs, and the sql-init configmap. It is the OWS sample GUID and does **not** match either live customer-guid secret .
- **DB URLs with passwords** (21 locations, all in history too) are local or e2e placeholders: `postgres`, `forgejo-local-dev`, `e2e…`, `test`, `pass`, `changeme`, `<project>`. They appear in dbmate README/.env.example/compose, rows `config.rs` defaults, windmill docs, kbve-py tests, and the postgrest e2e compose.
- `kube/kasm/manifests/secret-vnc-pw.yaml` is the only plain `kind: Secret` with `stringData`. Its value is a placeholder that a sidecar rotates at runtime (Argo ignoreDifferences on `/data/password`). The barman-cloud-plugin Secret holds only an image name.
- **SealedSecrets.** All 82 SealedSecret manifests carry `encryptedData`, and 70 ExternalSecrets are present. Files deleted from history (e.g. `gameserver-secrets.yaml`) were RBAC, not secrets.
- **Talos and WireGuard.** `kube/talos-worker.yaml` is a skeleton with empty token, CA, and key fields. `wireguard-wg0-peers.yaml` holds public keys only. There is no talosconfig or kubeconfig in the tree or history, and no `privateKey:` with a 44-char base64 value in history.
- **Local .env files.** `.env` at the repo root exists locally but is gitignored and was never committed. `kube/cube/local/.env.example` and `stalwart/README.md` use lab placeholders. The guacamole configmap uses the `__GU…` template token.
- **CI logging.** There is no `set -x`, `printenv`, or echo of a secret variable in `.gitlab-ci.yml` or any ci.yml. `printf "$CI_REGISTRY_USER:$CI_JOB_TOKEN" | base64` writes to `$HOME/.docker/config.json`, which is not an artifact. `WMILL_TOKEN` is held only by the protected deploy runner. The dotenv reports (`rareicon-web.env`, `edge.env`) carry version strings.
- **Dockerfiles** (39). None COPYs `.env`, keys, or credentials, and none has an ARG or ENV secret. The root `.dockerignore` excludes `.env`.
- **64-hex history hits** are digests and checksums (Dockerfile ARG SHA256s, the talos factory schematic, proptest seeds), test vectors, and the pgsodium dev getkey (all zeros, local init).
