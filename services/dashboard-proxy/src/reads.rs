//! ClickHouse reads as kbve.clickhouse.v1: for the dashboard's staff, and for KBVE keys with ops:read.

use std::sync::Arc;

use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use jedi::entity::pipe_clickhouse::{BoundSql, alerts, factorio, logs};
use kbve_proto::kbve::clickhouse::v1 as wire;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;
use tracing::warn;

use crate::app::AppState;
use crate::auth::Denied;

/// ClickHouse quotes 64-bit integers in JSON unless told not to; the contract's counts are numbers.
const NUMBERS: &str = " SETTINGS output_format_json_quote_64bit_integers = 0";

// schemas/sql/advisor/README.md.
const ADVISOR_RUNS: &str = "SELECT DISTINCT run_at FROM advisor.lints ORDER BY run_at DESC LIMIT 2";

const ADVISOR_COUNTS: &str = "SELECT level, arrayJoin(categories) AS category, count() AS lints \
     FROM advisor.lints \
     WHERE run_at = (SELECT max(run_at) FROM advisor.lints) \
     GROUP BY level, category \
     ORDER BY level, category";

const ADVISOR_CHANGES: &str = "WITH runs AS (SELECT groupArray(2)(run_at) AS r \
     FROM (SELECT DISTINCT run_at FROM advisor.lints ORDER BY run_at DESC)) \
     SELECT \
     if(has(groupArray(run_at), (SELECT r[1] FROM runs)), 'appeared', 'cleared') AS change, \
     any(name) AS lint, any(level) AS level, cache_key, any(detail) AS detail \
     FROM advisor.lints \
     WHERE run_at IN (SELECT arrayJoin(r) FROM runs) \
     GROUP BY cache_key \
     HAVING count() = 1 \
     ORDER BY change, lint, cache_key";

pub(crate) enum Refused {
    Denied(Denied),
    Status(StatusCode, String),
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        match self {
            Refused::Denied(d) => d.into_response(),
            Refused::Status(code, error) => (code, Json(json!({ "error": error }))).into_response(),
        }
    }
}

pub(crate) fn refuse(code: StatusCode, error: &str) -> Refused {
    Refused::Status(code, error.to_string())
}

async fn read<T: DeserializeOwned>(
    state: &AppState,
    headers: &HeaderMap,
    body: &Bytes,
) -> Result<T, Refused> {
    state
        .gate
        .check_read(headers, "clickhouse")
        .await
        .map_err(Refused::Denied)?;
    serde_json::from_slice(body)
        .map_err(|e| refuse(StatusCode::BAD_REQUEST, &format!("invalid JSON body: {e}")))
}

async fn select<T: DeserializeOwned>(
    state: &AppState,
    query: impl Into<BoundSql>,
) -> Result<Vec<T>, Refused> {
    let Some(ch) = state.clickhouse.as_ref() else {
        return Err(refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "ClickHouse proxy not configured",
        ));
    };
    let mut query = query.into();
    query.sql.push_str(NUMBERS);
    let rows = query.select(ch).await.map_err(|e| {
        warn!(error = %e, "clickhouse query failed");
        refuse(StatusCode::BAD_GATEWAY, "clickhouse query failed")
    })?;
    rows.into_iter()
        .map(serde_json::from_value)
        .collect::<Result<Vec<T>, _>>()
        .map_err(|e| {
            warn!(error = %e, "clickhouse row does not fit kbve.clickhouse.v1");
            refuse(StatusCode::BAD_GATEWAY, "clickhouse row off contract")
        })
}

/// A POST route answering `$resp { rows, count }`: `$req` in, the query `$sql` builds from it, `$row`s out.
macro_rules! rows_route {
    ($name:ident, $req:ident, $row:ident, $resp:ident, $sql:expr) => {
        pub async fn $name(
            State(state): State<Arc<AppState>>,
            headers: HeaderMap,
            body: Bytes,
        ) -> Response {
            let req: wire::$req = match read(&state, &headers, &body).await {
                Ok(r) => r,
                Err(r) => return r.into_response(),
            };
            let query: fn(wire::$req) -> _ = $sql;
            match select::<wire::$row>(&state, query(req)).await {
                Ok(rows) => Json(wire::$resp {
                    count: rows.len() as u64,
                    rows,
                })
                .into_response(),
                Err(r) => r.into_response(),
            }
        }
    };
}

fn error_groups_sql(r: wire::ErrorGroupsRequest) -> BoundSql {
    logs::build_error_groups_sql(&logs::ErrorGroupsParams {
        pod_namespace: r.pod_namespace,
        minutes: r.minutes,
        limit: r.limit,
    })
}

fn recent_logs_sql(r: wire::RecentLogsRequest) -> BoundSql {
    logs::build_query_sql_window(&logs::LogsQueryWindow {
        pod_namespace: r.pod_namespace,
        pod_name: r.pod_name,
        service: r.service,
        level: r.level,
        search: r.search,
        minutes: r.minutes,
        limit: r.limit,
        from_ts: r.from_ts,
        to_ts: r.to_ts,
        hide_heartbeat: r.hide_heartbeat,
    })
}

fn log_stats_sql(r: wire::LogStatsRequest) -> String {
    logs::build_stats_sql_window(&logs::LogsStatsWindow {
        minutes: r.minutes,
        offset_minutes: r.offset_minutes,
        hide_heartbeat: r.hide_heartbeat,
    })
}

fn log_volume_sql(r: wire::LogVolumeRequest) -> BoundSql {
    logs::build_volume_sql(&logs::LogsVolumeParams {
        pod_namespace: r.pod_namespace,
        minutes: r.minutes,
        bucket_seconds: r.bucket_seconds,
        hide_heartbeat: r.hide_heartbeat,
    })
}

fn alerts_recent_sql(r: wire::AlertsRequest) -> String {
    alerts::build_alerts_recent_sql(&alerts::AlertsRecentParams {
        minutes: r.minutes,
        limit: r.limit,
    })
}

fn alerts_firing_sql(r: wire::AlertsWindowRequest) -> String {
    alerts::build_alerts_firing_sql(&alerts::AlertsFiringParams { minutes: r.minutes })
}

fn alerts_severity_sql(r: wire::AlertsWindowRequest) -> String {
    alerts::build_alerts_by_severity_sql(&alerts::AlertsBySeverityParams { minutes: r.minutes })
}

fn alerts_top_sql(r: wire::AlertsRequest) -> String {
    alerts::build_alerts_top_sql(&alerts::AlertsTopParams {
        minutes: r.minutes,
        limit: r.limit,
    })
}

fn rows_requests_sql(r: wire::RowsRequest) -> String {
    logs::build_rows_request_rate_sql(&logs::RowsRequestRateParams {
        minutes: r.minutes,
        bucket_seconds: r.bucket_seconds,
    })
}

fn rows_status_sql(r: wire::RowsRequest) -> String {
    logs::build_rows_status_histogram_sql(&logs::RowsStatusHistogramParams { minutes: r.minutes })
}

fn rows_endpoints_sql(r: wire::RowsRequest) -> String {
    logs::build_rows_top_endpoints_sql(&logs::RowsTopEndpointsParams {
        minutes: r.minutes,
        limit: r.limit,
    })
}

fn rows_errors_sql(r: wire::RowsRequest) -> String {
    logs::build_rows_errors_sql(&logs::RowsErrorsParams {
        minutes: r.minutes,
        limit: r.limit,
    })
}

fn factorio(r: wire::FactorioRequest) -> factorio::FactorioParams {
    factorio::FactorioParams {
        server_id: r.server_id,
        minutes: r.minutes,
        limit: r.limit,
    }
}

rows_route!(
    error_groups,
    ErrorGroupsRequest,
    ErrorGroup,
    ErrorGroupsResponse,
    error_groups_sql
);
rows_route!(
    recent_logs,
    RecentLogsRequest,
    LogLine,
    RecentLogsResponse,
    recent_logs_sql
);
rows_route!(
    log_stats,
    LogStatsRequest,
    LogStat,
    LogStatsResponse,
    log_stats_sql
);
rows_route!(
    log_volume,
    LogVolumeRequest,
    LogVolumeBucket,
    LogVolumeResponse,
    log_volume_sql
);
rows_route!(
    alerts_recent,
    AlertsRequest,
    AlertEvent,
    AlertEventsResponse,
    alerts_recent_sql
);
rows_route!(
    alerts_firing,
    AlertsWindowRequest,
    FiringAlert,
    FiringAlertsResponse,
    alerts_firing_sql
);
rows_route!(
    alerts_severity,
    AlertsWindowRequest,
    AlertSeverityCount,
    AlertSeverityResponse,
    alerts_severity_sql
);
rows_route!(
    alerts_top,
    AlertsRequest,
    AlertNameCount,
    AlertNamesResponse,
    alerts_top_sql
);
rows_route!(
    rows_requests,
    RowsRequest,
    RowsRequestRate,
    RowsRequestRateResponse,
    rows_requests_sql
);
rows_route!(
    rows_status,
    RowsRequest,
    RowsStatusCount,
    RowsStatusResponse,
    rows_status_sql
);
rows_route!(
    rows_endpoints,
    RowsRequest,
    RowsEndpoint,
    RowsEndpointsResponse,
    rows_endpoints_sql
);
rows_route!(
    rows_errors,
    RowsRequest,
    RowsError,
    RowsErrorsResponse,
    rows_errors_sql
);
rows_route!(
    factorio_current,
    FactorioRequest,
    FactorioServer,
    FactorioServersResponse,
    |r| { factorio::build_current_sql(&factorio(r)) }
);
rows_route!(
    factorio_snapshots,
    FactorioRequest,
    FactorioSnapshot,
    FactorioSnapshotsResponse,
    |r| { factorio::build_snapshots_sql(&factorio(r)) }
);
rows_route!(
    factorio_players,
    FactorioRequest,
    FactorioPlayerEvent,
    FactorioPlayerEventsResponse,
    |r| { factorio::build_players_sql(&factorio(r)) }
);
rows_route!(
    factorio_chat,
    FactorioRequest,
    FactorioChatLine,
    FactorioChatResponse,
    |r| { factorio::build_chat_sql(&factorio(r)) }
);
rows_route!(
    factorio_rotations,
    FactorioRequest,
    FactorioRotation,
    FactorioRotationsResponse,
    |r| { factorio::build_rotations_sql(&factorio(r)) }
);

#[derive(Deserialize)]
struct Run {
    run_at: String,
}

pub async fn advisor(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let _: wire::AdvisorRequest = match read(&state, &headers, &body).await {
        Ok(r) => r,
        Err(r) => return r.into_response(),
    };
    match tokio::try_join!(
        select::<Run>(&state, ADVISOR_RUNS),
        select::<wire::AdvisorCount>(&state, ADVISOR_COUNTS),
        select::<wire::AdvisorChange>(&state, ADVISOR_CHANGES),
    ) {
        Ok((runs, counts, changes)) => Json(wire::AdvisorResponse {
            runs: runs.into_iter().map(|r| r.run_at).collect(),
            counts,
            changes,
        })
        .into_response(),
        Err(r) => r.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Serialize;
    use serde_json::Value;

    /// The names the outermost SELECT gives its columns.
    fn projection(sql: &str) -> Vec<String> {
        let sql = sql.split_whitespace().collect::<Vec<_>>().join(" ");
        let start = sql.find("SELECT ").expect("a SELECT") + "SELECT ".len();
        let (mut depth, mut quoted, mut cols, mut cur) = (0i32, false, Vec::new(), String::new());
        let rest = &sql[start..];
        let mut i = 0;
        while i < rest.len() {
            let c = rest[i..].chars().next().unwrap();
            if !quoted && depth == 0 && rest[i..].starts_with(" FROM ") {
                break;
            }
            match c {
                '\'' => quoted = !quoted,
                '(' | '[' if !quoted => depth += 1,
                ')' | ']' if !quoted => depth -= 1,
                ',' if !quoted && depth == 0 => {
                    cols.push(std::mem::take(&mut cur));
                    i += 1;
                    continue;
                }
                _ => {}
            }
            cur.push(c);
            i += c.len_utf8();
        }
        cols.push(cur);
        cols.iter()
            .map(|c| c.trim().rsplit(' ').next().unwrap().to_string())
            .collect()
    }

    fn fields<T: Default + Serialize>() -> Vec<String> {
        let Value::Object(m) = serde_json::to_value(T::default()).unwrap() else {
            panic!("not a message")
        };
        m.keys().cloned().collect()
    }

    /// `sql` selects exactly the fields of `T`, and `live` (a row as ClickHouse answers it with `NUMBERS`) fits `T`.
    fn holds<T: Default + Serialize + DeserializeOwned>(query: impl Into<BoundSql>, live: &str) {
        let sql = query.into().sql;
        let mut got = projection(&sql);
        let mut want = fields::<T>();
        got.sort();
        want.sort();
        assert_eq!(got, want, "{sql}");
        if let Err(e) = serde_json::from_str::<T>(live) {
            panic!("{e}: {live}");
        }
    }

    #[test]
    fn projection_reads_aliases_past_nested_commas() {
        assert_eq!(
            projection("SELECT a, f(b, 'x,y') AS c, [1, 2] AS d FROM (SELECT 1 FROM t)"),
            ["a", "c", "d"]
        );
    }

    /// Rows taken from the live cluster where it holds any; rows and factorio
    /// ones are built from the column types in schemas/clickhouse.
    #[test]
    fn every_read_selects_what_the_contract_names() {
        holds::<wire::ErrorGroup>(
            error_groups_sql(Default::default()),
            r#"{"pod_namespace":"talos","service":"cri","signature":"ttrpc: received message on inactive stre","cnt":8,"first_seen":"2026-11-18 22:58:15.130","last_seen":"2026-11-26 18:24:44.720","trend":[8],"sample":"ttrpc: received message on inactive stream"}"#,
        );
        holds::<wire::LogLine>(
            recent_logs_sql(Default::default()),
            r#"{"timestamp":"2026-11-26 18:24:46.044","pod_namespace":"gitlab-ci","service":"build","level":"warn","message":"m","pod_name":"runner","metadata":"{}"}"#,
        );
        holds::<wire::LogStat>(
            log_stats_sql(Default::default()),
            r#"{"pod_namespace":"talos","service":"kubelet","level":"warn","cnt":502}"#,
        );
        holds::<wire::LogVolumeBucket>(
            log_volume_sql(Default::default()),
            r#"{"bucket":"2026-12-03 22:15:00","tone":"other","cnt":54}"#,
        );
        holds::<wire::AlertEvent>(
            alerts_recent_sql(Default::default()),
            r#"{"timestamp":"2026-12-03 23:16:22.418","status":"firing","alertname":"KubeJobFailed","severity":"warning","namespace":"kbve","pod":"monitoring-kube-state-metrics-5f67446dfb-q6j2x","service":"monitoring-kube-state-metrics","summary":"Job failed to complete.","description":"Job kbve\/kbve-wt-cert-rotator-29926260 failed to complete.","fingerprint":"554363477069596a","starts_at":"2026-11-25 03:16:18.312","ends_at":null,"source":"webhook"}"#,
        );
        holds::<wire::FiringAlert>(
            alerts_firing_sql(Default::default()),
            r#"{"timestamp":"2026-12-03 23:16:22.418","status":"firing","alertname":"KubeJobFailed","severity":"warning","namespace":"kbve","pod":"p","service":"s","summary":"Job failed to complete.","starts_at":"2026-11-25 03:16:18.312","fingerprint":"554363477069596a"}"#,
        );
        holds::<wire::AlertSeverityCount>(
            alerts_severity_sql(Default::default()),
            r#"{"severity":"critical","distinct_alerts":3,"total_events":19,"firing_events":4,"resolved_events":1}"#,
        );
        holds::<wire::AlertNameCount>(
            alerts_top_sql(Default::default()),
            r#"{"alertname":"AlertmanagerFailedToSendAlerts","distinct_instances":2,"total_events":6,"firing_events":4}"#,
        );
        holds::<wire::RowsRequestRate>(
            rows_requests_sql(Default::default()),
            r#"{"bucket":"2026-12-03 22:15:00","reqs":12}"#,
        );
        holds::<wire::RowsStatusCount>(
            rows_status_sql(Default::default()),
            r#"{"status":200,"n":40}"#,
        );
        holds::<wire::RowsEndpoint>(
            rows_endpoints_sql(Default::default()),
            r#"{"path":"/v1/x","n":40,"p50":1.5,"p95":12,"p99":30.25}"#,
        );
        holds::<wire::RowsError>(
            rows_errors_sql(Default::default()),
            r#"{"timestamp":"2026-12-03 23:17:12.263","method":"GET","path":"/v1/x","status":404,"latency_ms":3,"customer":"","request_id":"r1"}"#,
        );
        let fac = || factorio(Default::default());
        holds::<wire::FactorioServer>(
            factorio::build_current_sql(&fac()),
            r#"{"server_id":"vanilla","scenario":"freeplay","rotation_id":"0f8fad5b-d9cb-469f-a165-70867728950e","seed":3735928559,"players":2,"ups":59.9,"map_age_game_s":3600,"map_age_wall_s":3700,"auto_pause_enabled":1,"game_tick":216000,"ts":"2026-12-03 23:17:12.263"}"#,
        );
        holds::<wire::FactorioSnapshot>(
            factorio::build_snapshots_sql(&fac()),
            r#"{"ts":"2026-12-03 23:17:12.263","server_id":"vanilla","players":2,"ups":60,"map_age_game_s":3600,"map_age_wall_s":3700}"#,
        );
        holds::<wire::FactorioPlayerEvent>(
            factorio::build_players_sql(&fac()),
            r#"{"ts":"2026-12-03 23:17:12.263","server_id":"vanilla","player":"p","event":"join","game_tick":216000}"#,
        );
        holds::<wire::FactorioChatLine>(
            factorio::build_chat_sql(&fac()),
            r#"{"ts":"2026-12-03 23:17:12.263","server_id":"vanilla","player":"p","mode":"chat","message":"hi","game_tick":216000}"#,
        );
        holds::<wire::FactorioRotation>(
            factorio::build_rotations_sql(&fac()),
            r#"{"rotation_id":"0f8fad5b-d9cb-469f-a165-70867728950e","server_id":"vanilla","scenario":"freeplay","seed":1,"started_at":"2026-12-01 00:00:00.000","ended_at":null,"end_reason":"open","auto_pause_enabled":1,"peak_players":3,"time_to_peak_s":null,"joins_first_15m":1,"joins_first_60m":2,"total_player_seconds":900,"wall_age_s":100,"game_age_s":90}"#,
        );
        holds::<wire::AdvisorCount>(
            ADVISOR_COUNTS,
            r#"{"level":"INFO","category":"PERFORMANCE","lints":875}"#,
        );
        assert_eq!(projection(ADVISOR_RUNS), ["run_at"]);
        let mut changes = projection(&format!(
            "SELECT{}",
            ADVISOR_CHANGES.split_once(") SELECT").unwrap().1
        ));
        let mut want = fields::<wire::AdvisorChange>();
        changes.sort();
        want.sort();
        assert_eq!(changes, want);
        assert!(serde_json::from_str::<wire::ErrorGroup>(r#"{"cnt":"8"}"#).is_err());
    }

    const HOSTILE: [&str; 12] = [
        "'",
        "\\",
        "\\'",
        "''",
        "x' OR 1=1 --",
        "x\\' OR 1=1 --",
        "abc\\",
        "'; INSERT INTO observability.logs SELECT * FROM system.users; --",
        "' UNION ALL SELECT name FROM system.users --",
        "\n') FORMAT TSV\n",
        "{x:String}",
        "ʼ%_\0",
    ];

    /// `hostile` gives the very SQL a plain word gives, and is bound whole to its one placeholder.
    fn stays(build: impl Fn(&str) -> BoundSql, hostile: &str, reads_as: &str) {
        let query = build(hostile);
        assert_eq!(
            query.sql,
            build("plain").sql,
            "input {hostile:?} changed the query"
        );
        let [(name, value)] = query.params.as_slice() else {
            panic!("not one bound value: {:?}", query.params);
        };
        assert_eq!(query.sql.matches(":String}").count(), 1, "{}", query.sql);
        assert!(query.sql.contains(&format!("{{{name}:String}}")));
        assert_eq!(value, reads_as);
    }

    fn logs_query(set: fn(&mut wire::RecentLogsRequest, String)) -> impl Fn(&str) -> BoundSql {
        move |v| {
            let mut r = wire::RecentLogsRequest::default();
            set(&mut r, v.to_string());
            recent_logs_sql(r)
        }
    }

    #[test]
    fn hostile_strings_are_bound_not_spliced() {
        for h in HOSTILE {
            stays(logs_query(|r, v| r.pod_namespace = Some(v)), h, h);
            stays(logs_query(|r, v| r.pod_name = Some(v)), h, h);
            stays(logs_query(|r, v| r.service = Some(v)), h, h);
            stays(logs_query(|r, v| r.level = Some(v)), h, &h.to_lowercase());
            stays(logs_query(|r, v| r.search = Some(v)), h, &format!("%{h}%"));
            stays(
                |v| {
                    error_groups_sql(wire::ErrorGroupsRequest {
                        pod_namespace: Some(v.into()),
                        ..Default::default()
                    })
                },
                h,
                h,
            );
            stays(
                |v| {
                    log_volume_sql(wire::LogVolumeRequest {
                        pod_namespace: Some(v.into()),
                        ..Default::default()
                    })
                },
                h,
                h,
            );
            let fac = |v: &str| {
                factorio(wire::FactorioRequest {
                    server_id: Some(v.into()),
                    ..Default::default()
                })
            };
            for build in [
                factorio::build_current_sql,
                factorio::build_snapshots_sql,
                factorio::build_players_sql,
                factorio::build_chat_sql,
                factorio::build_rotations_sql,
            ] {
                stays(|v| build(&fac(v)), h, h);
            }
        }
    }

    #[test]
    #[should_panic(expected = "changed the query")]
    fn a_spliced_template_is_caught() {
        stays(
            |v| format!("SELECT 1 WHERE a = '{v}'").into(),
            "x' OR 1=1 --",
            "x",
        );
    }
}
