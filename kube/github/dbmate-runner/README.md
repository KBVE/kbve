# Runner for database migrations

A GitHub runner that `.github/workflows/migrations-prod.yml` uses, and nothing
else. Its account may replace the `dbmate-migrations` ConfigMap and create Jobs in
`kilobase`; `kube/kilobase/manifests/dbmate-runner-kyverno-policy.yaml` limits what
those Jobs look like. It never holds the database password: the Job reads it.

## Turn it on

1. The organization's runner group `kbve-main-dbmate` admits the repository
   `KBVE/kbve` alone and, so far, no workflow. It has to exist before the scale set
   is deployed, as that cannot register without its group.
2. Merge to `main`, and check that the scale set is registered:
   `kubectl -n arc-dbmate get autoscalingrunnerset`. Then allow the group this one
   workflow, which GitHub accepts only once the file is on `main`:
   `KBVE/kbve/.github/workflows/migrations-prod.yml@refs/heads/main`.
3. Set the repository variable `DBMATE_ENABLED` to `true` and start the workflow by
   hand. It shows the status and changes nothing.
4. Compare the pending migrations with what you expect.
5. Turn off GitLab's `dbmate-up`, then set `DBMATE_UP_ENABLED` to `true`. From then
   on, applying waits for an approval in the `kilobase-prod` environment.
6. Remove `gitlab-ci-dbmate` from the RoleBinding and the Kyverno policy.

## When a run fails

The public log shows file names only, since an error can quote a row. Read the rest
within 24 hours with the `kubectl` command the run prints.
