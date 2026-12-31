# Stalwart — MTA-only mail for `$username@herbmail.com`

[Stalwart](https://github.com/stalwartlabs/stalwart) runs as an MTA only. It
terminates SMTP on the shared public IP, runs SPF/DKIM/spam checks, then fires
an [MTA hook](https://stalw.art/docs/api/mta-hooks/overview/) (data stage) at
`herbmail-api`, which resolves recipients against `profile.username` and
inserts rows into `mail.messages` (supabase). The hook answers
`{"action": "discard"}` on success, so **Stalwart never stores mail** — the
`mail` schema is the single copy, purged after 90 days by `pg_cron`.

Internal user-to-user messages insert straight into `mail.messages`
(`via='internal'`) and never touch SMTP.

## Architecture

```
external MX traffic :25/:465/:587
        │  (shared LB IP 142.132.206.71, sharing-key public-71)
        ▼
Stalwart (ns stalwart, MTA-only, config + registry in kilobase stalwart schema)
        │  MTA hook POST /hooks/stalwart  (Bearer STALWART_HOOK_SECRET)
        ▼
herbmail-api (ns herbmail) ── rpc stalwart_ingest ──▶ mail.messages (supabase)
```

## Declarative bootstrap (no storage wizard)

v0.16 keeps almost all configuration in the **registry inside the data
store**; the only local file is `/etc/stalwart/config.json`, a single
serialized `DataStore` object. We mount it from the `stalwart-config`
ConfigMap with the password indirected through
`{"@type": "EnvironmentVariable", "variableName": "STALWART_DB_PASSWORD"}`
(fed by `stalwart-db-credentials`, an ExternalSecret mirror of the
`stalwart-db-password` sealed secret in kilobase). On first boot Stalwart
connects to kilobase, creates its key-value tables inside the `stalwart`
schema (role `search_path` pins them there — verified locally), and starts
default listeners: **25, 443, 465, 993, 995, 4190, 8080 — note: no 587 by
default**; add a submission listener in admin if needed.

`STALWART_HOSTNAME=mail.herbmail.com` is set via env. Registry-level objects
(domain, MTA hook, TLS, extra listeners) are configured once via web-admin —
they persist in postgres, not on the PVC.

## One-time setup

1. **Migrations** — `ci-dbmate-deploy` applies:
    - `20260807120000_stalwart_role_schema.sql` — `stalwart` role + schema,
      `search_path` pinned so Stalwart's tables land in its own schema.
    - `20260807121000_mail_schema_init.sql` — `mail.messages`, RLS,
      `public.stalwart_ingest` RPC, pg_cron purge (90d).
2. **Role password** — `./seal-stalwart-db-credentials.sh` writes
   `sealed-stalwart-db-password.yaml` into `kube/kilobase/manifests`.
   CNPG manages the `stalwart` role from that secret (`managed.roles` in
   `postgres-cluster.yaml`), and `manifest/externalsecret.yaml` mirrors it
   into this namespace as `stalwart-db-credentials`. No `ALTER ROLE` by hand;
   order against the migration does not matter.
3. **Admin login** — `./seal-stalwart-recovery-admin.sh` seals
   `user:password` as `stalwart-recovery-admin` in this namespace; the
   deployment injects it as `STALWART_RECOVERY_ADMIN`. The bootstrap
   credentials Stalwart is supposed to print on first boot never reached
   stdout here, so this is the login path. Admin UI via
   `kubectl port-forward -n stalwart svc/stalwart 8080:8080`, then `/login`.
4. **Hook secret** — `./seal-stalwart-hook-secret.sh` seals the bearer token
   as `stalwart-hook-secret` here; the deployment injects it as
   `STALWART_HOOK_SECRET`. Seal the same value into `herbmail` with
   `kube/herbmail/seal-stalwart-hook-secret.sh`.
5. **Registry config** — Stalwart 0.16 keeps every setting as a registry
   object. The admin UI is one client; the other is JMAP: `POST /jmap` with
   `using: ["urn:ietf:params:jmap:core","urn:stalwart:jmap"]` and
   `x:<Object>/get|set|query` (basic auth as the recovery admin works).
   `GET /api/schema` lists every object and field. Objects that must exist:
   - `x:Domain` `herbmail.com`, no catch-all address.
   - `x:Directory` of type `Sql` with an inline `PostgreSql` store
     (kilobase-rw, db `supabase`, user `stalwart`, `authSecret` =
     *Environment variable* `STALWART_DB_PASSWORD`), `queryRecipient` and
     `queryLogin` both `SELECT email, type, description FROM
     public.stalwart_rcpt($1)`, `columnEmail` `email`, `columnClass` `type`,
     `columnDescription` `description`, and `queryMemberOf` /
     `queryEmailAliases` set to null (the registry defaults them to tables
     that do not exist, which fails every RCPT with 451).
   - `x:Authentication` singleton `directoryId` = that directory. Per-domain
     `directoryId` is enterprise-only; community edition only consults the
     default directory, so RCPT TO is validated by `stalwart_rcpt` against
     `profile.username` and unknown local parts get 550 at RCPT. A catch-all
     address does not work here: Stalwart rewrites the envelope to the
     catch-all account before DATA and the hook payload carries no original
     recipient.
   - `x:MtaHook` url
     `http://mail-service.mail.svc.cluster.local:5600/hooks/stalwart`,
     stages `data`, enable `true`, auth Bearer of type *Environment variable*
     `STALWART_HOOK_SECRET` (a wrong literal here fails every settings reload
     with `Failed to read secret from file` and the hook silently never runs).

     **A live cluster still holds the old value**,
     `http://herbmail-service.herbmail.svc.cluster.local:4321/hooks/stalwart`.
     This setting lives in Stalwart's own database, so no manifest changes it
     and nothing in CI will: it is a webadmin edit, and it has to happen before
     `herbmail-deployment` is removed. `kube/mail` already holds the same token
     resealed for its namespace, so the bearer Stalwart presents keeps working
     across the move; a *different* secret there means every inbound message
     starts answering 401 the moment the URL changes.
   - `x:NetworkListener` `[::]:587` protocol `smtp`, implicit TLS off, next to
     the default 25 and 465.
   - `x:Certificate` pointing at `/opt/stalwart-tls/tls.crt` and `tls.key`.
   - `x:Tracer` of type `Stdout`; the default `Log` tracer writes to
     `/var/log/stalwart`, which does not exist in the pod, so delete it.
   - `x:Action` `ReloadSettings` after any change; listener and certificate
     changes still need `kubectl rollout restart deployment/stalwart`.
6. **TLS** — `stalwart-tls` Certificate (mail.herbmail.com) is mounted at
   `/opt/stalwart-tls`; point the TLS cert/key paths there in admin.

## Outbound (reply-only)

herbmail-api `POST /mail/send` (Supabase JWT) is the only sender. The
`From` is forced to `$username@herbmail.com`, `public.herbmail_outbound_prepare`
enforces reply-only (the recipient must have written to that user before) and a
daily cap, and the message is relayed to Stalwart's internal listener, which
DKIM-signs and delivers via MX. Registry objects, applied over `/jmap`:

- `x:NetworkListener` `relay`: bind `[::]:2525`, protocol `smtp`, `useTls` off.
  Exposed on the ClusterIP service only, never on `stalwart-lb`, so only pods
  can reach it.
- `x:MtaStageAuth` `require`: `local_port != 25 && local_port != 2525`.
- `x:MtaStageRcpt` `allowRelaying`: `!is_empty(authenticated_as) || local_port == 2525`.
- `x:MtaStageMail` `isSenderAllowed`: first match
  `local_port == 2525 && sender_domain != 'herbmail.com'` → `false`, then the
  default, so the relay port can only originate `@herbmail.com`.
- `x:MtaOutboundThrottle`: one keyed on `sender` (30 per hour) and one keyed on
  `sender_domain` (500 per hour), so an API bug cannot burn the domain's
  reputation past these.

SPF `ip4:` of the LB, PTR `mail.herbmail.com`, DKIM and DMARC are already in
DNS.

## Local lab (dry-run the whole thing)

```sh
docker network create stalwart-lab
docker run -d --rm --name lab-pg --network stalwart-lab \
  -e POSTGRES_PASSWORD=pgpass -e POSTGRES_DB=supabase postgres:17-alpine
docker exec lab-pg psql -U postgres -d supabase -c \
  "CREATE ROLE stalwart LOGIN PASSWORD 'stalwart-local-dev';
   CREATE SCHEMA stalwart AUTHORIZATION stalwart;
   ALTER ROLE stalwart SET search_path TO stalwart;"
# config.json as in the ConfigMap, host=lab-pg
docker run -d --rm --name lab-stalwart --network stalwart-lab -p 58080:8080 \
  -e STALWART_RECOVERY_ADMIN=admin:labpass \
  -e STALWART_HOSTNAME=mail.herbmail.com \
  -e STALWART_DB_PASSWORD=stalwart-local-dev \
  -v $PWD/lab-etc:/etc/stalwart stalwartlabs/stalwart:v0.16.16
```

Admin at http://localhost:58080 (admin/labpass). Because ALL registry config
lands in postgres, a fully configured local instance can be exported and
seeded into prod before first boot:
`pg_dump -U postgres -d supabase --schema=stalwart --data-only` from the lab
DB, restore into kilobase (only do this before the prod pod ever starts).
Inspect what Stalwart writes with `\dt stalwart.*`.

## DNS (registrar side)

| Record                | Value                                                        |
| --------------------- | ------------------------------------------------------------ |
| `mail.herbmail.com` A | `142.132.206.71`                                             |
| `herbmail.com` MX     | `10 mail.herbmail.com`                                       |
| SPF TXT               | `v=spf1 ip4:142.132.206.71 -all`                             |
| DKIM TXT              | generated by Stalwart admin — publish before sending         |
| DMARC TXT             | `v=DMARC1; p=quarantine; rua=mailto:postmaster@herbmail.com` |
| PTR (provider panel)  | `142.132.206.71` → `mail.herbmail.com`                       |

## Caveats

- **Source IP**: the LB IP is shared with the Cilium gateway
  (`sharing-key public-71`, default `externalTrafficPolicy: Cluster`), so
  Stalwart may see node-SNAT'd client IPs. That weakens SPF/DNSBL/rate limits.
  If it matters, test `externalTrafficPolicy: Local` (must not break IP
  sharing) or move to a dedicated IP in the LB pool.
- **Outbound**: sending (agent replies) leaves via the submission port; keep
  new accounts reply-only and rate-limited in Stalwart before opening
  arbitrary outbound send. One spam burst torches the domain's reputation.
- The bootstrap `STALWART_RECOVERY_ADMIN` backdoor env is intentionally NOT
  configured; bootstrap-mode credentials come from the pod log instead.
