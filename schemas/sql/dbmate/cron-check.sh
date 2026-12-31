#!/usr/bin/env bash
#
# cron-check.sh — is pg_cron running the jobs cron.job lists?
#
# Lists every active job with no recorded run, and every job that ran in the
# last two hours but is no longer in cron.job. pg_cron before 1.6.8 can keep an
# old list after a very large transaction (#131). cron.job does not record when
# a job was added or deleted, so a listed job is one to check, not a proven fault.
# Not detected: a changed schedule or command that pg_cron still runs the old way.
#
# Exit: 0 nothing listed, 1 something to check, 2 the check could not run.
# Read-only. Usage: cron-check.sh [local-container]   (default: a production standby)
set -euo pipefail

NS=${NS:-kilobase}
if [ -n "${1:-}" ]; then
    SOURCE=$1
    run() { docker exec -i "$SOURCE" psql -U supabase_admin -d supabase "$@"; }
else
    SOURCE=${STANDBY:-$(kubectl get pods -n "$NS" -l cnpg.io/cluster=supabase-cluster,cnpg.io/instanceRole=replica -o jsonpath='{.items[0].metadata.name}')} || exit 2
    run() { kubectl exec -i -n "$NS" "$SOURCE" -c postgres -- psql -d supabase "$@"; }
    [ "$(run -XAtc 'SELECT pg_is_in_recovery()')" = t ] || { echo "$SOURCE is not a standby" >&2; exit 2; }
fi

found=$(run -XAtq -v ON_ERROR_STOP=1 <<'SQL'
WITH clock AS (
    SELECT z.zone, now() AT TIME ZONE z.zone AS at
      FROM (SELECT coalesce(current_setting('cron.timezone', true), 'GMT') AS zone) z
), never AS (
    SELECT j.jobid, j.jobname, j.schedule, j.username,
           regexp_split_to_array(btrim(j.schedule), '\s+') AS f,
           btrim(j.schedule) ~ '^((\*(/[1-9]\d*)?|\d+(-\d+(/[1-9]\d*)?)?)(,(\*(/[1-9]\d*)?|\d+(-\d+(/[1-9]\d*)?)?))*(\s+|$)){5}$' AS readable
      FROM cron.job j
     WHERE j.active AND NOT EXISTS (SELECT 1 FROM cron.job_run_details d WHERE d.jobid = j.jobid)
), allowed AS (
    SELECT n.jobid, u.pos, array_agg(DISTINCT v) AS vals
      FROM never n
     CROSS JOIN (VALUES (1, 0, 59), (2, 0, 23), (3, 1, 31), (4, 1, 12), (5, 0, 7)) u(pos, lo, hi)
     CROSS JOIN LATERAL regexp_split_to_table(n.f[u.pos], ',') part
     CROSS JOIN LATERAL regexp_match(part, '^(?:\*|(\d+)(?:-(\d+))?)(?:/(\d+))?$') m
     CROSS JOIN LATERAL generate_series(coalesce(m[1]::int, u.lo), coalesce(m[2]::int, m[1]::int, u.hi), coalesce(m[3]::int, 1)) v
     WHERE n.readable
     GROUP BY n.jobid, u.pos
), slots AS (
    SELECT n.jobid, day + make_interval(hours => h, mins => mi) AS slot
      FROM never n
      JOIN allowed a1 ON a1.jobid = n.jobid AND a1.pos = 1
      JOIN allowed a2 ON a2.jobid = n.jobid AND a2.pos = 2
      JOIN allowed a3 ON a3.jobid = n.jobid AND a3.pos = 3
      JOIN allowed a4 ON a4.jobid = n.jobid AND a4.pos = 4
      JOIN allowed a5 ON a5.jobid = n.jobid AND a5.pos = 5
     CROSS JOIN clock c
     CROSS JOIN LATERAL generate_series(date_trunc('day', c.at) - interval '40 days', c.at + interval '40 days', interval '1 day') day
     CROSS JOIN LATERAL (SELECT extract(day FROM day)::int = ANY (a3.vals) AS dom,
                                extract(dow FROM day)::int = ANY (a5.vals) OR extract(isodow FROM day)::int = ANY (a5.vals) AS dow) hit
     CROSS JOIN LATERAL unnest(a2.vals) h
     CROSS JOIN LATERAL unnest(a1.vals) mi
     WHERE extract(month FROM day)::int = ANY (a4.vals)
       -- cron: day-of-month and day-of-week are ORed when neither starts with *
       AND CASE WHEN n.f[3] LIKE '*%' OR n.f[5] LIKE '*%' THEN hit.dom AND hit.dow ELSE hit.dom OR hit.dow END
), due AS (
    SELECT n.jobid, max(s.slot) FILTER (WHERE s.slot <= c.at) AS last, min(s.slot) FILTER (WHERE s.slot > c.at) AS next
      FROM never n CROSS JOIN clock c LEFT JOIN slots s USING (jobid)
     GROUP BY n.jobid
)
SELECT format(E'CHECK no run recorded: job %s %s (%s) as %s\n      ', n.jobid, coalesce(n.jobname, '(unnamed)'), n.schedule, n.username)
    || CASE WHEN NOT n.readable
            THEN 'slots not worked out from this schedule. Not due yet is fine: run this again after its next slot'
            ELSE format('last slot %s, next slot %s (%s). %s',
                        coalesce(to_char(d.last, 'YYYY-MM-DD HH24:MI'), 'none in 40 days'),
                        coalesce(to_char(d.next, 'YYYY-MM-DD HH24:MI'), 'none in 40 days'), c.zone,
                        CASE WHEN d.last IS NULL THEN 'Probably not due yet'
                             ELSE 'Not due yet if it was added or enabled after its last slot; missed if before' END)
       END
  FROM never n JOIN due d USING (jobid) CROSS JOIN clock c
UNION ALL
SELECT format(E'CHECK not in cron.job: job %s last ran %s (%s) as %s: %s\n      Fine if it was deleted after that run; pg_cron still runs it if before',
              d.jobid, to_char(max(d.start_time) AT TIME ZONE c.zone, 'YYYY-MM-DD HH24:MI'), c.zone, d.username, d.command)
  FROM cron.job_run_details d CROSS JOIN clock c
 WHERE d.start_time > now() - interval '2 hours'
   AND NOT EXISTS (SELECT 1 FROM cron.job j WHERE j.jobid = d.jobid)
 GROUP BY d.jobid, d.username, d.command, c.zone
 ORDER BY 1;
SQL
) || { echo "cron-check could not read $SOURCE" >&2; exit 2; }
if [ -z "$found" ]; then echo "CRON OK: every active job has run ($SOURCE)"; exit 0; fi
echo "$found"
echo "CRON CHECK ($SOURCE): these may be harmless. Run this again after the next slot; a job still listed then with no run, or with a newer last run, means pg_cron holds an old job list"
exit 1
