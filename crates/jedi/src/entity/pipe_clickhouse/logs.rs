// Query builders for observability.logs_distributed. Text from a caller travels
// as a bound parameter; only clamped numbers are written into the SQL.

use serde::{Deserialize, Serialize};

use super::super::super::error::JediError;
use super::super::super::state::sidecar::ClickHouseConfig;
use super::bound::{BoundSql, Conditions};

pub const MAX_MINUTES: u32 = 10_080; // 7 days
pub const DEFAULT_MINUTES: u32 = 60;
pub const MAX_LIMIT: u32 = 500;
pub const DEFAULT_LIMIT: u32 = 100;
pub const MAX_SEARCH_LENGTH: usize = 100;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LogsQueryParams {
    #[serde(default)]
    pub pod_namespace: Option<String>,
    #[serde(default)]
    pub pod_name: Option<String>,
    #[serde(default)]
    pub service: Option<String>,
    #[serde(default)]
    pub level: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub minutes: Option<u32>,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LogsStatsParams {
    #[serde(default)]
    pub minutes: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LogsQueryWindow {
    #[serde(default)]
    pub pod_namespace: Option<String>,
    #[serde(default)]
    pub pod_name: Option<String>,
    #[serde(default)]
    pub service: Option<String>,
    #[serde(default)]
    pub level: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub minutes: Option<u32>,
    #[serde(default)]
    pub limit: Option<u32>,
    /// Unix seconds. Both given, they replace `minutes` with an exact window
    /// (a bucket the dashboard's volume chart was clicked on).
    #[serde(default)]
    pub from_ts: Option<u64>,
    #[serde(default)]
    pub to_ts: Option<u64>,
    #[serde(default)]
    pub hide_heartbeat: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LogsStatsWindow {
    #[serde(default)]
    pub minutes: Option<u32>,
    /// Shifts the window back, so a caller can count the one before it.
    #[serde(default)]
    pub offset_minutes: Option<u32>,
    #[serde(default)]
    pub hide_heartbeat: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ErrorGroupsParams {
    #[serde(default)]
    pub pod_namespace: Option<String>,
    #[serde(default)]
    pub minutes: Option<u32>,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogsResult {
    pub rows: Vec<serde_json::Value>,
    pub count: usize,
}

pub(crate) fn clamped_minutes(raw: Option<u32>) -> u32 {
    raw.unwrap_or(DEFAULT_MINUTES).clamp(1, MAX_MINUTES)
}

/// Time-window condition for the query WHERE clause. `Some(0)` is the ALL
/// sentinel and returns `None` (no timestamp filter), letting the dashboard
/// scan the full retention window.
pub(crate) fn time_condition(raw: Option<u32>) -> Option<String> {
    match raw {
        Some(0) => None,
        other => Some(format!(
            "timestamp > now() - INTERVAL {} MINUTE",
            clamped_minutes(other)
        )),
    }
}

/// Heartbeats are liveness pings, not log lines; callers reading logs ask to
/// leave them out.
const NOT_HEARTBEAT: &str = "lower(level) != 'heartbeat'";

/// An exact window from two unix-second bounds, its span capped at
/// `MAX_MINUTES`. Numbers only, so nothing reaches the SQL as text.
fn exact_window(from: u64, to: u64) -> String {
    // ClickHouse toDateTime uses UInt32 seconds. Reserve one second for the
    // exclusive upper bound even when both inputs exceed that range.
    let max_end = u64::from(u32::MAX);
    let from = from.min(max_end - 1);
    let to = to.clamp(from + 1, max_end);
    let from = from.max(to.saturating_sub(u64::from(MAX_MINUTES) * 60));
    format!("timestamp >= toDateTime({from}) AND timestamp < toDateTime({to})")
}

fn clamped_limit(raw: Option<u32>) -> u32 {
    raw.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
}

/// Level predicate — `warn` and `warning` are stored interchangeably by
/// different emitters, so either input matches both spellings.
fn level_condition(conditions: &mut Conditions, raw: &str) {
    let lvl = raw.to_lowercase();
    if lvl == "warn" || lvl == "warning" {
        conditions.push("level IN ('warn', 'warning')");
    } else {
        conditions.eq("level", Some(&lvl));
    }
}

// Older dashboard callers construct the original parameter structs directly.
impl From<&LogsQueryParams> for LogsQueryWindow {
    fn from(params: &LogsQueryParams) -> Self {
        Self {
            pod_namespace: params.pod_namespace.clone(),
            pod_name: params.pod_name.clone(),
            service: params.service.clone(),
            level: params.level.clone(),
            search: params.search.clone(),
            minutes: params.minutes,
            limit: params.limit,
            ..Self::default()
        }
    }
}

impl From<&LogsStatsParams> for LogsStatsWindow {
    fn from(params: &LogsStatsParams) -> Self {
        Self {
            minutes: params.minutes,
            ..Self::default()
        }
    }
}

pub fn build_query_sql(params: &LogsQueryParams) -> BoundSql {
    build_query_sql_window(&params.into())
}

pub fn build_stats_sql(params: &LogsStatsParams) -> String {
    build_stats_sql_window(&params.into())
}

pub async fn run_query(
    config: &ClickHouseConfig,
    params: &LogsQueryParams,
) -> Result<LogsResult, JediError> {
    run_query_window(config, &params.into()).await
}

pub async fn run_stats(
    config: &ClickHouseConfig,
    params: &LogsStatsParams,
) -> Result<LogsResult, JediError> {
    run_stats_window(config, &params.into()).await
}

/// Build the `query` SQL — filtered SELECT against logs_distributed,
/// ordered by timestamp DESC.
pub fn build_query_sql_window(params: &LogsQueryWindow) -> BoundSql {
    let limit = clamped_limit(params.limit);

    let mut conditions = Conditions::default();
    match (params.from_ts, params.to_ts) {
        (Some(from), Some(to)) => conditions.push(exact_window(from, to)),
        _ => {
            if let Some(cond) = time_condition(params.minutes) {
                conditions.push(cond);
            }
        }
    }
    if params.hide_heartbeat == Some(true) {
        conditions.push(NOT_HEARTBEAT);
    }

    conditions.eq("pod_namespace", params.pod_namespace.as_deref());
    conditions.eq("pod_name", params.pod_name.as_deref());
    conditions.eq("service", params.service.as_deref());
    if let Some(lvl) = params.level.as_deref().filter(|s| !s.is_empty()) {
        level_condition(&mut conditions, lvl);
    }
    if let Some(search) = params.search.as_deref().filter(|s| !s.is_empty()) {
        let search: String = search.chars().take(MAX_SEARCH_LENGTH).collect();
        conditions.bind(
            "search",
            "message ILIKE {search:String}",
            format!("%{search}%"),
        );
    }

    let sql = format!(
        "SELECT timestamp, pod_namespace, service, level, message, pod_name, metadata \
         FROM logs_distributed \
         {}\
         ORDER BY timestamp DESC \
         LIMIT {}",
        conditions.where_clause(),
        limit
    );
    conditions.into_bound(sql)
}

/// Build the `stats` SQL — GROUP BY namespace+service+level for the last
/// `minutes` minutes.
pub fn build_stats_sql_window(params: &LogsStatsWindow) -> String {
    let mut conditions = Conditions::default();
    match (
        time_condition(params.minutes),
        params.offset_minutes.filter(|o| *o > 0),
    ) {
        (Some(_), Some(offset)) => {
            let offset = offset.min(MAX_MINUTES);
            let span = clamped_minutes(params.minutes);
            conditions.push(format!(
                "timestamp > now() - INTERVAL {} MINUTE AND timestamp <= now() - INTERVAL {offset} MINUTE",
                span + offset
            ));
        }
        (Some(cond), None) => conditions.push(cond),
        (None, _) => {}
    }
    if params.hide_heartbeat == Some(true) {
        conditions.push(NOT_HEARTBEAT);
    }
    let where_clause = conditions.where_clause();
    format!(
        "SELECT pod_namespace, service, level, count() AS cnt \
		 FROM logs_distributed \
		 {}\
		 GROUP BY pod_namespace, service, level \
		 ORDER BY cnt DESC \
		 LIMIT 5000",
        where_clause
    )
}

pub async fn run_query_window(
    config: &ClickHouseConfig,
    params: &LogsQueryWindow,
) -> Result<LogsResult, JediError> {
    let rows = build_query_sql_window(params).select(config).await?;
    Ok(LogsResult {
        count: rows.len(),
        rows,
    })
}

pub async fn run_stats_window(
    config: &ClickHouseConfig,
    params: &LogsStatsWindow,
) -> Result<LogsResult, JediError> {
    let sql = build_stats_sql_window(params);
    let rows = config.execute_select(&sql).await?;
    Ok(LogsResult {
        count: rows.len(),
        rows,
    })
}

pub const MAX_ERROR_GROUPS: u32 = 100;
pub const DEFAULT_ERROR_GROUPS: u32 = 25;

/// Sits between the masked message and the masked error in a signature.
pub const SIGNATURE_ERROR: &str = " | error: ";

/// A line's masked message, up to 200 characters, then its cause where those miss it: a `talos` or
/// `cnpg-system` line's `metadata.error`, an `argocd` line's `grpc.error`, or the gRPC error that ends
/// a Longhorn CSI line. The cause is masked alike, with paths masked too, up to 400. Go prints a short
/// duration in µs and a longer one in ms, so both read as ms.
pub const ERROR_SIGNATURE: &str = r#"concat(substring(replaceAll(replaceRegexpAll(replaceRegexpAll(message, '[0-9a-fA-F-]{16,}', '<id>'), '[0-9]+', 'N'), 'Nµs', 'Nms'), 1, 200), if(multiIf(pod_namespace IN ('talos', 'cnpg-system'), JSONExtractString(metadata, 'error'), pod_namespace = 'argocd', JSONExtractString(metadata, 'grpc.error'), pod_namespace = 'longhorn-system', extract(message, ' err: (rpc error: .*)" func='), '') != '', concat(' | error: ', substring(replaceRegexpAll(replaceRegexpAll(replaceRegexpAll(multiIf(pod_namespace IN ('talos', 'cnpg-system'), JSONExtractString(metadata, 'error'), pod_namespace = 'argocd', JSONExtractString(metadata, 'grpc.error'), pod_namespace = 'longhorn-system', extract(message, ' err: (rpc error: .*)" func='), ''), '[0-9a-fA-F-]{16,}', '<id>'), '[0-9]+', 'N'), '(^|[ "(=])/[^ ]*[^ :",)]', '\\1<path>'), 1, 400)), ''))"#;

fn clamped_error_groups(raw: Option<u32>) -> u32 {
    raw.unwrap_or(DEFAULT_ERROR_GROUPS)
        .clamp(1, MAX_ERROR_GROUPS)
}

/// Build the `error_groups` SQL — collapse `level = 'error'` messages into
/// normalized signatures (numbers and long id/hex tokens masked) and aggregate
/// by frequency. Turns a flat error stream into "this error ×1840, last seen
/// 2m ago" so callers can triage the dominant failure first. Optionally scoped
/// to a single namespace.
pub const TREND_SLOTS: u32 = 12;

/// Counts per twelfth of the window, oldest first, so each signature can say
/// whether it is growing, steady or fading. The ALL window has no edges to
/// slice, so it gets none.
fn trend_slots(minutes: Option<u32>) -> String {
    if minutes == Some(0) {
        return "CAST([] AS Array(UInt64))".to_string();
    }
    let span = u64::from(clamped_minutes(minutes)) * 60;
    let slots = u64::from(TREND_SLOTS);
    let parts: Vec<String> = (0..slots)
        .map(|k| {
            let start = span * (slots - k) / slots;
            let end = span * (slots - k - 1) / slots;
            format!(
                "countIf(timestamp >= now() - INTERVAL {start} SECOND AND timestamp < now() - INTERVAL {end} SECOND)"
            )
        })
        .collect();
    format!("[{}]", parts.join(", "))
}

pub fn build_error_groups_sql(params: &ErrorGroupsParams) -> BoundSql {
    let limit = clamped_error_groups(params.limit);

    // The scan covers all retention, the window only selects and counts: a
    // first_seen taken inside the window could never predate it, and every
    // recurring error would read as new.
    let window = time_condition(params.minutes).unwrap_or_else(|| "1".to_string());
    let mut conditions = Conditions::default();
    conditions.push("level = 'error'");
    conditions.eq("pod_namespace", params.pod_namespace.as_deref());

    let sql = format!(
        "SELECT \
            pod_namespace, \
            anyIf(service, {window}) AS service, \
            {ERROR_SIGNATURE} AS signature, \
            countIf({window}) AS cnt, \
            min(timestamp) AS first_seen, \
            maxIf(timestamp, {window}) AS last_seen, \
            {trend} AS trend, \
            anyIf(message, {window}) AS sample \
         FROM logs_distributed \
         {where_clause}\
         GROUP BY pod_namespace, signature \
         HAVING cnt > 0 \
         ORDER BY cnt DESC \
         LIMIT {limit}",
        trend = trend_slots(params.minutes),
        window = window,
        where_clause = conditions.where_clause(),
        limit = limit,
    );
    conditions.into_bound(sql)
}

pub async fn run_error_groups(
    config: &ClickHouseConfig,
    params: &ErrorGroupsParams,
) -> Result<LogsResult, JediError> {
    let rows = build_error_groups_sql(params).select(config).await?;
    Ok(LogsResult {
        count: rows.len(),
        rows,
    })
}

// ─── ROWS-specific aggregates ─────────────────────────────────────────
//
// The ROWS service emits structured JSON traces into logs_distributed.message
// (target = "rows::trace", fields.message = "request completed", span carrying
// method/path/status/latency_ms/customer/id). These builders extract those
// fields via JSONExtract* and pre-aggregate server-side so the dashboard
// only renders shaped data.
//
// Every tenant runs in its own `rows-<tenant>` namespace, so the queries select
// on the container name, `service = 'rows'`, which also leads the sort key.

pub const MAX_BUCKET_SECONDS: u32 = 3_600; // 1h buckets max
pub const MIN_BUCKET_SECONDS: u32 = 5;
pub const DEFAULT_BUCKET_SECONDS: u32 = 30;
pub const MAX_TOP_ENDPOINTS: u32 = 50;
pub const DEFAULT_TOP_ENDPOINTS: u32 = 20;
pub const MAX_ERROR_ROWS: u32 = 200;
pub const DEFAULT_ERROR_ROWS: u32 = 50;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RowsRequestRateParams {
    #[serde(default)]
    pub minutes: Option<u32>,
    #[serde(default)]
    pub bucket_seconds: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RowsStatusHistogramParams {
    #[serde(default)]
    pub minutes: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RowsTopEndpointsParams {
    #[serde(default)]
    pub minutes: Option<u32>,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RowsErrorsParams {
    #[serde(default)]
    pub minutes: Option<u32>,
    #[serde(default)]
    pub limit: Option<u32>,
}

fn clamped_bucket_seconds(raw: Option<u32>) -> u32 {
    raw.unwrap_or(DEFAULT_BUCKET_SECONDS)
        .clamp(MIN_BUCKET_SECONDS, MAX_BUCKET_SECONDS)
}

fn clamped_top_endpoints(raw: Option<u32>) -> u32 {
    raw.unwrap_or(DEFAULT_TOP_ENDPOINTS)
        .clamp(1, MAX_TOP_ENDPOINTS)
}

fn clamped_error_rows(raw: Option<u32>) -> u32 {
    raw.unwrap_or(DEFAULT_ERROR_ROWS).clamp(1, MAX_ERROR_ROWS)
}

const ROWS_REQUEST_FILTER: &str = "service = 'rows' \
     AND JSONExtractString(message, 'target') = 'rows::trace' \
     AND JSONExtractString(message, 'fields', 'message') = 'request completed'";

pub fn build_rows_request_rate_sql(params: &RowsRequestRateParams) -> String {
    let minutes = clamped_minutes(params.minutes);
    let bucket = clamped_bucket_seconds(params.bucket_seconds);
    format!(
        "SELECT \
            toStartOfInterval(timestamp, INTERVAL {bucket} SECOND) AS bucket, \
            count() AS reqs \
         FROM logs_distributed \
         WHERE timestamp > now() - INTERVAL {minutes} MINUTE \
            AND {ROWS_REQUEST_FILTER} \
         GROUP BY bucket \
         ORDER BY bucket"
    )
}

pub fn build_rows_status_histogram_sql(params: &RowsStatusHistogramParams) -> String {
    let minutes = clamped_minutes(params.minutes);
    format!(
        "SELECT \
            JSONExtractInt(message, 'span', 'status') AS status, \
            count() AS n \
         FROM logs_distributed \
         WHERE timestamp > now() - INTERVAL {minutes} MINUTE \
            AND {ROWS_REQUEST_FILTER} \
         GROUP BY status \
         ORDER BY status"
    )
}

pub fn build_rows_top_endpoints_sql(params: &RowsTopEndpointsParams) -> String {
    let minutes = clamped_minutes(params.minutes);
    let limit = clamped_top_endpoints(params.limit);
    format!(
        "SELECT \
            JSONExtractString(message, 'span', 'path') AS path, \
            count() AS n, \
            quantile(0.5)(JSONExtractInt(message, 'span', 'latency_ms')) AS p50, \
            quantile(0.95)(JSONExtractInt(message, 'span', 'latency_ms')) AS p95, \
            quantile(0.99)(JSONExtractInt(message, 'span', 'latency_ms')) AS p99 \
         FROM logs_distributed \
         WHERE timestamp > now() - INTERVAL {minutes} MINUTE \
            AND {ROWS_REQUEST_FILTER} \
         GROUP BY path \
         ORDER BY n DESC \
         LIMIT {limit}"
    )
}

pub fn build_rows_errors_sql(params: &RowsErrorsParams) -> String {
    let minutes = clamped_minutes(params.minutes);
    let limit = clamped_error_rows(params.limit);
    format!(
        "SELECT \
            timestamp, \
            JSONExtractString(message, 'span', 'method') AS method, \
            JSONExtractString(message, 'span', 'path') AS path, \
            JSONExtractInt(message, 'span', 'status') AS status, \
            JSONExtractInt(message, 'span', 'latency_ms') AS latency_ms, \
            JSONExtractString(message, 'span', 'customer') AS customer, \
            JSONExtractString(message, 'span', 'id') AS request_id \
         FROM logs_distributed \
         WHERE timestamp > now() - INTERVAL {minutes} MINUTE \
            AND {ROWS_REQUEST_FILTER} \
            AND JSONExtractInt(message, 'span', 'status') >= 400 \
         ORDER BY timestamp DESC \
         LIMIT {limit}"
    )
}

pub async fn run_rows_request_rate(
    config: &ClickHouseConfig,
    params: &RowsRequestRateParams,
) -> Result<LogsResult, JediError> {
    let sql = build_rows_request_rate_sql(params);
    let rows = config.execute_select(&sql).await?;
    Ok(LogsResult {
        count: rows.len(),
        rows,
    })
}

pub async fn run_rows_status_histogram(
    config: &ClickHouseConfig,
    params: &RowsStatusHistogramParams,
) -> Result<LogsResult, JediError> {
    let sql = build_rows_status_histogram_sql(params);
    let rows = config.execute_select(&sql).await?;
    Ok(LogsResult {
        count: rows.len(),
        rows,
    })
}

pub async fn run_rows_top_endpoints(
    config: &ClickHouseConfig,
    params: &RowsTopEndpointsParams,
) -> Result<LogsResult, JediError> {
    let sql = build_rows_top_endpoints_sql(params);
    let rows = config.execute_select(&sql).await?;
    Ok(LogsResult {
        count: rows.len(),
        rows,
    })
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LogsVolumeParams {
    #[serde(default)]
    pub pod_namespace: Option<String>,
    #[serde(default)]
    pub minutes: Option<u32>,
    #[serde(default)]
    pub bucket_seconds: Option<u32>,
    #[serde(default)]
    pub hide_heartbeat: Option<bool>,
}

/// Build the `volume` SQL — log lines per time bucket and level tone, so the
/// dashboard can draw the whole window instead of the newest page of rows.
/// Emitters disagree on level spelling, so they fold into four tones here,
/// once, rather than in every caller.
pub fn build_volume_sql(params: &LogsVolumeParams) -> BoundSql {
    let bucket = clamped_bucket_seconds(params.bucket_seconds);
    let mut conditions = Conditions::default();
    if let Some(cond) = time_condition(params.minutes) {
        conditions.push(cond);
    }
    if params.hide_heartbeat == Some(true) {
        conditions.push(NOT_HEARTBEAT);
    }
    conditions.eq("pod_namespace", params.pod_namespace.as_deref());
    let where_clause = conditions.where_clause();
    let sql = format!(
        "SELECT \
            toStartOfInterval(timestamp, INTERVAL {bucket} SECOND) AS bucket, \
            multiIf(\
                lower(level) IN ('error', 'fatal', 'critical', 'panic'), 'error', \
                lower(level) IN ('warn', 'warning'), 'warn', \
                lower(level) IN ('info', 'notice'), 'info', \
                'other') AS tone, \
            count() AS cnt \
         FROM logs_distributed \
         {where_clause}\
         GROUP BY bucket, tone \
         ORDER BY bucket"
    );
    conditions.into_bound(sql)
}

pub async fn run_volume(
    config: &ClickHouseConfig,
    params: &LogsVolumeParams,
) -> Result<LogsResult, JediError> {
    let rows = build_volume_sql(params).select(config).await?;
    Ok(LogsResult {
        count: rows.len(),
        rows,
    })
}

pub async fn run_rows_errors(
    config: &ClickHouseConfig,
    params: &RowsErrorsParams,
) -> Result<LogsResult, JediError> {
    let sql = build_rows_errors_sql(params);
    let rows = config.execute_select(&sql).await?;
    Ok(LogsResult {
        count: rows.len(),
        rows,
    })
}

#[cfg(test)]
mod tests {
    use super::super::bound::bound;
    use super::*;

    #[test]
    fn clamps_minutes_and_limit() {
        assert_eq!(clamped_minutes(None), DEFAULT_MINUTES);
        assert_eq!(clamped_minutes(Some(0)), 1);
        assert_eq!(clamped_minutes(Some(99_999)), MAX_MINUTES);
        assert_eq!(clamped_limit(Some(0)), 1);
        assert_eq!(clamped_limit(Some(9_999)), MAX_LIMIT);
    }

    #[test]
    fn build_query_sql_with_filters() {
        let q = build_query_sql_window(&LogsQueryWindow {
            pod_namespace: Some("kbve".into()),
            pod_name: Some("axum-0".into()),
            service: Some("axum".into()),
            level: Some("ERROR".into()),
            search: Some("panic".into()),
            minutes: Some(15),
            limit: Some(50),
            ..Default::default()
        });
        assert_eq!(
            q.sql,
            "SELECT timestamp, pod_namespace, service, level, message, pod_name, metadata \
             FROM logs_distributed \
             WHERE timestamp > now() - INTERVAL 15 MINUTE \
             AND pod_namespace = {pod_namespace:String} \
             AND pod_name = {pod_name:String} \
             AND service = {service:String} \
             AND level = {level:String} \
             AND message ILIKE {search:String} \
             ORDER BY timestamp DESC LIMIT 50"
        );
        assert_eq!(bound(&q, "pod_namespace"), "kbve");
        assert_eq!(bound(&q, "pod_name"), "axum-0");
        assert_eq!(bound(&q, "service"), "axum");
        assert_eq!(bound(&q, "level"), "error");
        assert_eq!(bound(&q, "search"), "%panic%");
        assert_eq!(q.params.len(), 5);
    }

    #[test]
    fn an_empty_filter_binds_nothing() {
        let empty = || Some(String::new());
        let q = build_query_sql_window(&LogsQueryWindow {
            pod_namespace: empty(),
            pod_name: empty(),
            service: empty(),
            level: empty(),
            search: empty(),
            ..Default::default()
        });
        assert_eq!(q, build_query_sql_window(&LogsQueryWindow::default()));
        assert!(q.params.is_empty());
    }

    #[test]
    fn search_is_cut_by_character() {
        let q = build_query_sql_window(&LogsQueryWindow {
            search: Some("é".repeat(MAX_SEARCH_LENGTH + 5)),
            ..Default::default()
        });
        let kept = "é".repeat(MAX_SEARCH_LENGTH);
        assert_eq!(bound(&q, "search"), format!("%{kept}%"));
    }

    #[test]
    fn warn_level_matches_warning_alias() {
        for input in ["warn", "WARNING"] {
            let sql = build_query_sql_window(&LogsQueryWindow {
                level: Some(input.into()),
                ..Default::default()
            })
            .sql;
            assert!(
                sql.contains("level IN ('warn', 'warning')"),
                "level={input} should match both spellings: {sql}"
            );
        }
        let sql = build_query_sql_window(&LogsQueryWindow {
            level: Some("error".into()),
            ..Default::default()
        })
        .sql;
        assert!(sql.contains("level = {level:String}"));
    }

    #[test]
    fn build_stats_sql_default_minutes() {
        let sql = build_stats_sql_window(&LogsStatsWindow::default());
        assert!(sql.contains(&format!("INTERVAL {} MINUTE", DEFAULT_MINUTES)));
        assert!(sql.contains("GROUP BY pod_namespace, service, level"));
    }

    #[test]
    fn all_sentinel_drops_time_filter() {
        assert!(time_condition(Some(0)).is_none());
        assert!(time_condition(None).is_some());

        let query = build_query_sql_window(&LogsQueryWindow {
            minutes: Some(0),
            ..Default::default()
        })
        .sql;
        assert!(!query.contains("INTERVAL"));

        let stats = build_stats_sql_window(&LogsStatsWindow {
            minutes: Some(0),
            ..Default::default()
        });
        assert!(!stats.contains("INTERVAL"));
        assert!(!stats.contains("WHERE"));
        assert!(stats.contains("GROUP BY pod_namespace, service, level"));

        let groups = build_error_groups_sql(&ErrorGroupsParams {
            pod_namespace: None,
            minutes: Some(0),
            limit: Some(10),
        })
        .sql;
        assert!(!groups.contains("INTERVAL"));
        assert!(groups.contains("level = 'error'"));
    }

    #[test]
    fn build_error_groups_sql_shape() {
        let sql = build_error_groups_sql(&ErrorGroupsParams {
            pod_namespace: Some("kbve".into()),
            minutes: Some(120),
            limit: Some(10),
        })
        .sql;
        assert!(sql.contains("INTERVAL 120 MINUTE"));
        assert!(sql.contains("level = 'error'"));
        assert!(
            sql.contains("WHERE level = 'error' AND pod_namespace = {pod_namespace:String} GROUP")
        );
        assert!(sql.contains("AS signature"));
        assert!(sql.contains("countIf(timestamp > now() - INTERVAL 120 MINUTE) AS cnt"));
        assert!(
            sql.contains("maxIf(timestamp, timestamp > now() - INTERVAL 120 MINUTE) AS last_seen")
        );
        assert!(sql.contains("GROUP BY pod_namespace, signature"));
        assert!(sql.contains("'[0-9a-fA-F-]{16,}'"));
        assert!(sql.contains("LIMIT 10"));
    }

    #[test]
    fn build_error_groups_sql_unscoped_clamps_limit() {
        let sql = build_error_groups_sql(&ErrorGroupsParams::default()).sql;
        assert!(sql.contains(&format!("INTERVAL {} MINUTE", DEFAULT_MINUTES)));
        assert!(!sql.contains("pod_namespace = {"));
        assert!(sql.contains(&format!("LIMIT {}", DEFAULT_ERROR_GROUPS)));
        assert_eq!(clamped_error_groups(Some(0)), 1);
        assert_eq!(clamped_error_groups(Some(9_999)), MAX_ERROR_GROUPS);
    }

    #[test]
    fn hostile_text_never_reaches_the_sql() {
        let hostile = "kbve' OR 1=1 --";
        let some = || Some(hostile.to_string());
        let logs = build_query_sql_window(&LogsQueryWindow {
            pod_namespace: some(),
            pod_name: some(),
            service: some(),
            level: some(),
            search: some(),
            ..Default::default()
        });
        let errors = build_error_groups_sql(&ErrorGroupsParams {
            pod_namespace: some(),
            ..Default::default()
        });
        let volume = build_volume_sql(&LogsVolumeParams {
            pod_namespace: some(),
            ..Default::default()
        });
        for q in [&logs, &errors, &volume] {
            assert!(!q.sql.contains("1=1"), "{}", q.sql);
            assert_eq!(bound(q, "pod_namespace"), hostile);
        }
        assert_eq!(bound(&logs, "level"), hostile.to_lowercase());
        assert_eq!(bound(&logs, "search"), format!("%{hostile}%"));
    }

    #[test]
    fn rows_request_rate_clamps_bucket() {
        assert_eq!(clamped_bucket_seconds(None), DEFAULT_BUCKET_SECONDS);
        assert_eq!(clamped_bucket_seconds(Some(0)), MIN_BUCKET_SECONDS);
        assert_eq!(clamped_bucket_seconds(Some(99_999)), MAX_BUCKET_SECONDS);
    }

    #[test]
    fn rows_request_rate_sql_shape() {
        let sql = build_rows_request_rate_sql(&RowsRequestRateParams {
            minutes: Some(15),
            bucket_seconds: Some(60),
        });
        assert!(sql.contains("INTERVAL 60 SECOND"));
        assert!(sql.contains("INTERVAL 15 MINUTE"));
        assert!(sql.contains("rows::trace"));
        assert!(sql.contains("request completed"));
        assert!(sql.contains("GROUP BY bucket"));
    }

    #[test]
    fn rows_queries_read_every_namespace_rows_runs_in() {
        for sql in [
            build_rows_request_rate_sql(&Default::default()),
            build_rows_status_histogram_sql(&Default::default()),
            build_rows_top_endpoints_sql(&Default::default()),
            build_rows_errors_sql(&Default::default()),
        ] {
            assert!(sql.contains("service = 'rows'"), "{sql}");
            assert!(!sql.contains("pod_namespace"), "{sql}");
        }
    }

    #[test]
    fn query_takes_an_exact_window_and_can_leave_heartbeats_out() {
        let sql = build_query_sql_window(&LogsQueryWindow {
            from_ts: Some(1_795_000_000),
            to_ts: Some(1_795_000_300),
            minutes: Some(60),
            hide_heartbeat: Some(true),
            ..Default::default()
        })
        .sql;
        assert!(sql.contains(
            "timestamp >= toDateTime(1795000000) AND timestamp < toDateTime(1795000300)"
        ));
        assert!(!sql.contains("INTERVAL 60 MINUTE"));
        assert!(sql.contains("lower(level) != 'heartbeat'"));

        let backwards = build_query_sql_window(&LogsQueryWindow {
            from_ts: Some(500),
            to_ts: Some(100),
            ..Default::default()
        })
        .sql;
        assert!(backwards.contains("toDateTime(500) AND timestamp < toDateTime(501)"));

        let huge = build_query_sql_window(&LogsQueryWindow {
            from_ts: Some(0),
            to_ts: Some(10_000_000),
            ..Default::default()
        })
        .sql;
        let floor = 10_000_000 - u64::from(MAX_MINUTES) * 60;
        assert!(huge.contains(&format!("toDateTime({floor})")));
    }

    #[test]
    fn query_keeps_exact_windows_nonempty_within_clickhouse_datetime_range() {
        let end = u64::from(u32::MAX);
        let week = u64::from(MAX_MINUTES) * 60;
        for (from, to, start) in [
            (u64::MAX, u64::MAX, end - 1),
            (u64::MAX, 0, end - 1),
            (end, end, end - 1),
            (end - 2, end, end - 2),
            (0, u64::MAX, end - week),
        ] {
            let query = build_query_sql_window(&LogsQueryWindow {
                from_ts: Some(from),
                to_ts: Some(to),
                ..Default::default()
            });
            assert!(query.sql.contains(&format!(
                "timestamp >= toDateTime({start}) AND timestamp < toDateTime({end})"
            )));
        }
    }

    #[test]
    fn stats_can_count_the_window_before() {
        let sql = build_stats_sql_window(&LogsStatsWindow {
            minutes: Some(360),
            offset_minutes: Some(360),
            hide_heartbeat: Some(true),
        });
        assert!(sql.contains("INTERVAL 720 MINUTE AND timestamp <= now() - INTERVAL 360 MINUTE"));
        assert!(sql.contains("lower(level) != 'heartbeat'"));
        let plain = build_stats_sql_window(&LogsStatsWindow {
            minutes: Some(360),
            ..Default::default()
        });
        assert!(plain.contains("timestamp > now() - INTERVAL 360 MINUTE"));
        assert!(!plain.contains("<="));
    }

    #[test]
    fn error_groups_carry_first_seen_and_a_twelve_slot_trend() {
        let sql = build_error_groups_sql(&ErrorGroupsParams {
            minutes: Some(60),
            ..Default::default()
        })
        .sql;
        assert!(sql.contains("min(timestamp) AS first_seen"));
        assert!(sql.contains("countIf(timestamp > now() - INTERVAL 60 MINUTE) AS cnt"));
        assert!(sql.contains("HAVING cnt > 0"));
        let where_part = sql.split(" WHERE ").nth(1).unwrap();
        assert!(
            !where_part.contains("timestamp"),
            "first_seen must see past the window"
        );
        assert_eq!(sql.matches("countIf(").count(), TREND_SLOTS as usize + 1);
        assert!(sql.contains("INTERVAL 3600 SECOND AND timestamp < now() - INTERVAL 3300 SECOND"));
        assert!(sql.contains("INTERVAL 300 SECOND AND timestamp < now() - INTERVAL 0 SECOND"));
        let all = build_error_groups_sql(&ErrorGroupsParams {
            minutes: Some(0),
            ..Default::default()
        })
        .sql;
        assert!(all.contains("CAST([] AS Array(UInt64)) AS trend"));
    }

    #[test]
    fn volume_sql_buckets_by_tone_within_the_window() {
        let sql = build_volume_sql(&LogsVolumeParams {
            pod_namespace: Some("talos".into()),
            minutes: Some(360),
            bucket_seconds: Some(300),
            ..Default::default()
        })
        .sql;
        assert!(sql.contains("INTERVAL 300 SECOND"));
        assert!(sql.contains("INTERVAL 360 MINUTE"));
        assert!(sql.contains("pod_namespace = {pod_namespace:String}"));
        assert!(sql.contains("GROUP BY bucket, tone"));
        assert!(sql.contains("'warning'"));

        let wide = build_volume_sql(&LogsVolumeParams {
            bucket_seconds: Some(86_400),
            ..Default::default()
        })
        .sql;
        assert!(wide.contains(&format!("INTERVAL {MAX_BUCKET_SECONDS} SECOND")));
        assert!(!wide.contains("pod_namespace"));
    }

    #[test]
    fn rows_status_histogram_sql_shape() {
        let sql = build_rows_status_histogram_sql(&RowsStatusHistogramParams { minutes: Some(30) });
        assert!(sql.contains("INTERVAL 30 MINUTE"));
        assert!(sql.contains("JSONExtractInt(message, 'span', 'status')"));
        assert!(sql.contains("GROUP BY status"));
    }

    #[test]
    fn rows_top_endpoints_sql_shape() {
        let sql = build_rows_top_endpoints_sql(&RowsTopEndpointsParams {
            minutes: Some(60),
            limit: Some(10),
        });
        assert!(sql.contains("JSONExtractString(message, 'span', 'path')"));
        assert!(sql.contains("quantile(0.5)"));
        assert!(sql.contains("quantile(0.95)"));
        assert!(sql.contains("quantile(0.99)"));
        assert!(sql.contains("LIMIT 10"));
    }

    #[test]
    fn rows_top_endpoints_clamps_limit() {
        assert_eq!(clamped_top_endpoints(None), DEFAULT_TOP_ENDPOINTS);
        assert_eq!(clamped_top_endpoints(Some(0)), 1);
        assert_eq!(clamped_top_endpoints(Some(999)), MAX_TOP_ENDPOINTS);
    }

    #[test]
    fn rows_errors_sql_filters_4xx_5xx() {
        let sql = build_rows_errors_sql(&RowsErrorsParams {
            minutes: Some(120),
            limit: Some(25),
        });
        assert!(sql.contains("INTERVAL 120 MINUTE"));
        assert!(sql.contains("JSONExtractInt(message, 'span', 'status') >= 400"));
        assert!(sql.contains("ORDER BY timestamp DESC"));
        assert!(sql.contains("LIMIT 25"));
    }

    #[test]
    fn rows_errors_clamps_limit() {
        assert_eq!(clamped_error_rows(None), DEFAULT_ERROR_ROWS);
        assert_eq!(clamped_error_rows(Some(0)), 1);
        assert_eq!(clamped_error_rows(Some(999)), MAX_ERROR_ROWS);
    }
    #[test]
    fn dashboard_requests_use_default_windows_and_keep_filters_bound() {
        let legacy = LogsQueryParams {
            search: Some("needle".into()),
            ..Default::default()
        };
        assert_eq!(
            build_query_sql(&legacy),
            build_query_sql_window(&LogsQueryWindow {
                search: Some("needle".into()),
                ..Default::default()
            })
        );
        assert_eq!(
            build_stats_sql(&LogsStatsParams { minutes: Some(9) }),
            build_stats_sql_window(&LogsStatsWindow {
                minutes: Some(9),
                ..Default::default()
            })
        );
    }
}
