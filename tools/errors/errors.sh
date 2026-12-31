#!/usr/bin/env bash
# Biggest errors in the cluster, read from the ClickHouse that vector ships pod
# logs into. Queries run through clickhouse-client inside the server pod as its
# localhost user, so no credential ever leaves the cluster.
set -euo pipefail

usage() {
	cat <<'EOF'
usage: errors.sh [top|app|sample|levels] [options]

  top       error groups from pod logs, biggest first (default)
  app       client/server error reports from telemetry.errors_distributed
  sample    newest raw lines for one group: --service, optionally --grep
  levels    log volume by level and service

  --since <N><m|h|d>   window, default 24h (logs keep 8 days)
  --service <name>     only this service
  --ns <namespace>     only this namespace
  --grep <text>        message contains text (case-insensitive)
  --levels <a,b>       levels counted as errors, default error,fatal,critical,panic
  --warn               also count warn,warning
  --limit <N>          rows, default 25
  --width <N>          message chars, default 180
EOF
}

mode=top
case "${1:-}" in
top | app | sample | levels) mode=$1; shift ;;
-h | --help) usage; exit 0 ;;
esac

since=24h service= ns= grep= limit=25 width=180
levels=error,fatal,critical,panic,err,crit,emerg,alert
while [ $# -gt 0 ]; do
	case "$1" in
	--since) since=$2; shift 2 ;;
	--service) service=$2; shift 2 ;;
	--ns) ns=$2; shift 2 ;;
	--grep) grep=$2; shift 2 ;;
	--levels) levels=$2; shift 2 ;;
	--warn) levels="$levels,warn,warning"; shift ;;
	--limit) limit=$2; shift 2 ;;
	--width) width=$2; shift 2 ;;
	-h | --help) usage; exit 0 ;;
	*) echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
	esac
done

[[ $since =~ ^([0-9]+)([mhd])$ ]] || { echo "--since wants N[m|h|d], got $since" >&2; exit 2; }
case ${BASH_REMATCH[2]} in m) unit=MINUTE ;; h) unit=HOUR ;; d) unit=DAY ;; esac
window="now() - INTERVAL ${BASH_REMATCH[1]} $unit"
[[ $limit =~ ^[0-9]+$ && $width =~ ^[0-9]+$ ]] || { echo "--limit and --width are numbers" >&2; exit 2; }

lit() { printf "'%s'" "$(printf '%s' "$1" | sed "s/\\\\/\\\\\\\\/g; s/'/\\\\'/g")"; }

level_list=$(IFS=,; for l in $levels; do printf '%s,' "$(lit "$l")"; done)
level_list=${level_list%,}

where="timestamp > $window"
[ -n "$service" ] && where+=" AND service = $(lit "$service")"
[ -n "$ns" ] && where+=" AND pod_namespace = $(lit "$ns")"
[ -n "$grep" ] && where+=" AND positionCaseInsensitive(message, $(lit "$grep")) > 0"

# Groups lines that differ only in when, where and which: klog and logfmt
# prefixes, timestamps, quoted names, key="value" fields other than msg, uuids,
# hex ids, addresses and bare numbers.
shape=$(cat <<'SQL'
replaceRegexpAll(replaceRegexpAll(replaceRegexpAll(replaceRegexpAll(replaceRegexpAll(replaceRegexpAll(replaceRegexpAll(replaceRegexpAll(replaceRegexpAll(replaceRegexpAll(
	trim(message),
	'\\bmsg="', 'msg:"'),
	'\\\\"[^"\\\\]*\\\\"', '<q>'),
	'(\\s[\\w.-]+)="[^"]*"', '\\1=<v>'),
	'^[IWEF]\\d{4} [\\d:.]+\\s+\\d+ [\\w.]+:\\d+\\] ', ''),
	'\\d{4}-\\d\\d-\\d\\d[T ][\\d:.]+(Z|[+-]\\d\\d:?\\d\\d)?', '<ts>'),
	'[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}', '<uuid>'),
	'\\b[0-9a-fA-F]{12,}\\b', '<hex>'),
	'\\d{1,3}(\\.\\d{1,3}){3}(:\\d+)?', '<ip>'),
	'\\b(pvc|pod|job)-[\\w-]+', '\\1-<id>'),
	'\\d+', 'N')
SQL
)

ch() {
	kubectl -n "${CH_NAMESPACE:-clickhouse}" exec -i "${CH_POD:-chi-clickhouse-cluster-cluster-0-0-0}" -c clickhouse -- \
		clickhouse-client --format PrettyCompactMonoBlock --multiquery
}

case $mode in
top)
	ch <<SQL
SELECT
	count() AS n,
	service,
	pod_namespace AS ns,
	formatDateTime(max(timestamp), '%m-%d %H:%i') AS last,
	uniqExact(pod_name) AS pods,
	substring(any(message), 1, $width) AS example
FROM observability.logs_distributed
WHERE $where AND lower(level) IN ($level_list)
GROUP BY service, pod_namespace, substring($shape, 1, 96)
ORDER BY n DESC
LIMIT $limit
SQL
	;;
app)
	awhere="timestamp > $window"
	[ -n "$service" ] && awhere+=" AND project = $(lit "$service")"
	[ -n "$grep" ] && awhere+=" AND positionCaseInsensitive(message, $(lit "$grep")) > 0"
	ch <<SQL
SELECT
	count() AS n,
	project,
	platform,
	any(release) AS release,
	formatDateTime(max(timestamp), '%m-%d %H:%i') AS last,
	uniqExact(session_id) AS sessions,
	any(error_type) AS type,
	substring(any(message), 1, $width) AS message
FROM telemetry.errors_distributed
WHERE $awhere
GROUP BY project, platform, fingerprint
ORDER BY n DESC
LIMIT $limit
SQL
	;;
sample)
	[ -n "$service$grep" ] || { echo "sample wants --service or --grep" >&2; exit 2; }
	ch <<SQL
SELECT
	formatDateTime(timestamp, '%m-%d %H:%i:%S') AS at,
	level,
	pod_name AS pod,
	substring(message, 1, $width) AS message
FROM observability.logs_distributed
WHERE $where AND lower(level) IN ($level_list)
ORDER BY timestamp DESC
LIMIT $limit
SQL
	;;
levels)
	ch <<SQL
SELECT level, service, pod_namespace AS ns, count() AS n
FROM observability.logs_distributed
WHERE $where
GROUP BY level, service, ns
ORDER BY n DESC
LIMIT $limit
SQL
	;;
esac
