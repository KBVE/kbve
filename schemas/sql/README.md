# The database's schema

What the KBVE Postgres database holds, and how it changes.

| Folder | Holds |
| --- | --- |
| `dbmate/migrations/` | every change, in order: what the database runs |
| `dbmate/migration-tests/` | a test for each new migration |
| `schema/` | the current shape, one folder per Postgres schema: read this one |
| `advisor/` | [supabase/splinter](https://github.com/supabase/splinter), unchanged, and our own lint, `kbve.sql` |

Merging here changes no database. GitLab still applies migrations to the live one.

## Changing it

You need docker, [dbmate](https://github.com/amacneil/dbmate), `psql`, and python with `pyyaml`.

```bash
cd schemas/sql/dbmate
dbmate new add_a_thing           # write its up and its down part
```

1. Change the same thing in `schema/<name>/`. A test compares the two.
2. Write `migration-tests/<the migration's name>.test.sql`, with `-- SEED`,
   `-- ASSERT_AFTER_UP` and `-- ASSERT_AFTER_DOWN` sections. An assertion is a
   `DO` block that raises an exception.
3. Run `moon run sql:test-changed`. It takes each migration you added up, down
   and up again on the image production runs. CI does the same.

Rules the tests hold you to:

- **An applied migration is history.** Add a new one instead of editing, renaming
  or deleting it. Its down part may still be mended.
- **A new function can be called by nobody but its owner.** Grant `EXECUTE` by
  name to each role that needs it.
- **A `SECURITY DEFINER` function sets `search_path = ''`** and is closed to
  `PUBLIC`.
- **Extensions come from migrations**, never by hand.

## The replica

`dbmate/kilobase-docker-compose.yml` starts the [`kilobase`](../../services/kilobase)
image with the cluster's settings (`replica.yaml`) and the auth service's own
migrations. The image is for amd64, so it is slower on an ARM Mac.

```bash
moon run sql:smoke-keep          # every migration applied, on localhost:54322
KILOBASE_IMAGE=<image> moon run sql:test-changed   # try another build of the image
```
