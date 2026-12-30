# tools/devstack

The shared datastores for local development: one Postgres, one Redis, one
network. Started once, used by every project that needs them.

```bash
moon run devstack:dev-up                    # start
moon run devstack:ensure-db -- discordsh    # a database for one project
moon run devstack:dev-down                  # stop
moon run devstack:dev-reset                 # stop, drop the volume, start empty
```

## The Postgres is kilobase

Not `postgres:17-alpine`. `services/kilobase` is what CNPG runs, and a dev
database without the Supabase `auth.*` schema and the ownership chain around it
accepts migrations that fail in production on permission errors — the reason
`schemas/sql` retired its vanilla smoke target.

The cost is speed: the image is x86-only, so an ARM Mac runs it under Rosetta.
The first `dev-up` also applies supabase's bundled migrations, which is why the
healthcheck allows a minute rather than a few seconds.

The init stubs are bind-mounted from `schemas/sql/dbmate/init/` rather than
copied here: they exist once, and a dev database that drifts from the smoke
lane's is worse than no dev database.

The tag is the kilobase version in `services/kilobase/version.toml`, which
`main` publishes as `ghcr.io/kbve/kbve/kilobase:<version>`. That package is
public, so there is no `docker login` before the first `dev-up`. A volume an
older image made keeps that image's init; `dev-reset` starts it over.

## Why one Postgres

Three services in flight should not mean three Postgres containers, three
volumes and three migration states. What stays per-project is the data, not the
server: each gets its own database and its own Redis logical database, so
nothing shares a namespace and one project resets without touching another.

The exception is a project whose infrastructure is genuinely its own — a mock
API, a game server, a second broker. That gets a `compose.dev.yaml` next to its
`moon.yml`, joins `kbve-dev` as an external network, and depends on
`devstack:dev-up`. It still does not run a second Postgres.

## Ports

Not 5432 and 6379, because a workstation usually already has one of those from
brew or a previous project.

| Service  | Host port | In-network address |
| -------- | --------- | ------------------ |
| postgres | `54320`   | `postgres:5432`    |
| redis    | `63790`   | `redis:6379`       |

The superuser is `supabase_admin` on database `supabase`, because that is what
the image's initdb creates. Connection string for a project's own database,
which `ensure-db.sh` also prints:

```
postgres://<project>:<project>@localhost:54320/<project>?sslmode=disable
```

Role, password and database all share the project's name. This is a container
on a laptop with its ports bound to localhost, and a secret written down in the
repository is not a secret — it is a login pretending to be one.

## Redis database registry

Redis has sixteen logical databases and no way to create more, so unlike
Postgres this one needs a list. Claim the next free index when a project starts
using Redis.

| Index | Project |
| ----- | ------- |
| 0     | _unassigned — scratch, `redis-cli` with no `-n`_ |

## Adding a project

Nothing to add here unless it needs Redis. In the project's `moon.yml`:

```yaml
tasks:
    dev-up:
        deps: ['devstack:dev-up']
        script: 'bash tools/devstack/ensure-db.sh <project>'
        options:
            cache: false
            runInCI: false
            runFromWorkspaceRoot: true
```

If it also brings containers of its own, write `compose.dev.yaml` beside its
`moon.yml` and have `dev-up` bring both up:

```yaml
networks:
    kbve-dev:
        external: true
```

External rather than defined, so the project stack refuses to start without the
devstack instead of quietly creating a second, empty network that Postgres is
not on.

## OrbStack

Nothing here is OrbStack-specific — these files work on Docker Desktop and
colima too. OrbStack does give every container a name under `.orb.local` with
no configuration, so `postgres.kbve-devstack.orb.local` reaches the database
without the published port.

If something ever does need OrbStack settings, it goes in a
`compose.orbstack.yaml` overlay rather than in the file above:

```bash
docker compose -f compose.dev.yaml -f compose.orbstack.yaml up -d
```

That keeps the base file runnable for anyone not using OrbStack.

## Not for CI

Every task here is `runInCI: false` except `check`, which only parses
`ensure-db.sh` and starts nothing. CI gets its services from the pipeline,
and an e2e harness that needs a database brings its own throwaway one — see
`services/*/e2e/` for that pattern, which is deliberately separate from this.
