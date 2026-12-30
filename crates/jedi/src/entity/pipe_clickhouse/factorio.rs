// Query builders for the gameops.factorio_* Distributed tables, named in full
// so a query does not depend on the connection's database.
// See schemas/clickhouse/schema/factorio.sql for the table definitions.

use serde::{Deserialize, Serialize};

use super::super::super::error::JediError;
use super::super::super::state::sidecar::ClickHouseConfig;
use super::bound::{BoundSql, Conditions};
use super::logs::{LogsResult, MAX_LIMIT, MAX_MINUTES};

const DEFAULT_MINUTES: u32 = 60;
const DEFAULT_LIMIT: u32 = 200;

fn clamped_minutes(raw: Option<u32>) -> u32 {
    raw.unwrap_or(DEFAULT_MINUTES).clamp(1, MAX_MINUTES)
}

fn clamped_limit(raw: Option<u32>) -> u32 {
    raw.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FactorioParams {
    #[serde(default)]
    pub server_id: Option<String>,
    #[serde(default)]
    pub minutes: Option<u32>,
    #[serde(default)]
    pub limit: Option<u32>,
}

fn recent(params: &FactorioParams) -> Conditions {
    let mut conditions = Conditions::default();
    conditions.push(format!(
        "ts > now() - INTERVAL {} MINUTE",
        clamped_minutes(params.minutes)
    ));
    conditions.eq("server_id", params.server_id.as_deref());
    conditions
}

/// Latest snapshot per server — the "current status" view.
pub fn build_current_sql(params: &FactorioParams) -> BoundSql {
    let conditions = recent(params);
    let sql = format!(
        "SELECT server_id, scenario, toString(rotation_id) AS rotation_id, \
		 seed, players, ups, map_age_game_s, map_age_wall_s, \
		 auto_pause_enabled, game_tick, ts \
		 FROM gameops.factorio_snapshots \
		 {filter}\
		 ORDER BY ts DESC \
		 LIMIT 1 BY server_id",
        filter = conditions.where_clause(),
    );
    conditions.into_bound(sql)
}

/// Raw snapshot time-series (player count / UPS / map age over time).
pub fn build_snapshots_sql(params: &FactorioParams) -> BoundSql {
    let conditions = recent(params);
    let limit = clamped_limit(params.limit);
    let sql = format!(
        "SELECT ts, server_id, players, ups, map_age_game_s, map_age_wall_s \
		 FROM gameops.factorio_snapshots \
		 {filter}\
		 ORDER BY ts DESC \
		 LIMIT {limit}",
        filter = conditions.where_clause(),
        limit = limit,
    );
    conditions.into_bound(sql)
}

/// Recent player join / leave / kick events.
pub fn build_players_sql(params: &FactorioParams) -> BoundSql {
    let conditions = recent(params);
    let limit = clamped_limit(params.limit);
    let sql = format!(
        "SELECT ts, server_id, player, event, game_tick \
		 FROM gameops.factorio_player_events \
		 {filter}\
		 ORDER BY ts DESC \
		 LIMIT {limit}",
        filter = conditions.where_clause(),
        limit = limit,
    );
    conditions.into_bound(sql)
}

/// Recent chat / command / system lines (moderation buffer).
pub fn build_chat_sql(params: &FactorioParams) -> BoundSql {
    let conditions = recent(params);
    let limit = clamped_limit(params.limit);
    let sql = format!(
        "SELECT ts, server_id, player, mode, message, game_tick \
		 FROM gameops.factorio_chat_log \
		 {filter}\
		 ORDER BY ts DESC \
		 LIMIT {limit}",
        filter = conditions.where_clause(),
        limit = limit,
    );
    conditions.into_bound(sql)
}

/// Map rotation history. `FINAL` collapses the ReplacingMergeTree so the
/// latest upsert of each rotation_id wins. No time window — bounded by limit.
pub fn build_rotations_sql(params: &FactorioParams) -> BoundSql {
    let limit = clamped_limit(params.limit);
    let mut conditions = Conditions::default();
    conditions.eq("server_id", params.server_id.as_deref());
    let sql = format!(
        "SELECT toString(rotation_id) AS rotation_id, server_id, scenario, seed, \
		 started_at, ended_at, end_reason, auto_pause_enabled, peak_players, \
		 time_to_peak_s, joins_first_15m, joins_first_60m, total_player_seconds, \
		 wall_age_s, game_age_s \
		 FROM gameops.factorio_rotations FINAL \
		 {filter}\
		 ORDER BY started_at DESC \
		 LIMIT {limit}",
        filter = conditions.where_clause(),
        limit = limit,
    );
    conditions.into_bound(sql)
}

async fn run(config: &ClickHouseConfig, query: BoundSql) -> Result<LogsResult, JediError> {
    let rows = query.select(config).await?;
    Ok(LogsResult {
        count: rows.len(),
        rows,
    })
}

pub async fn run_current(
    config: &ClickHouseConfig,
    params: &FactorioParams,
) -> Result<LogsResult, JediError> {
    run(config, build_current_sql(params)).await
}

pub async fn run_snapshots(
    config: &ClickHouseConfig,
    params: &FactorioParams,
) -> Result<LogsResult, JediError> {
    run(config, build_snapshots_sql(params)).await
}

pub async fn run_players(
    config: &ClickHouseConfig,
    params: &FactorioParams,
) -> Result<LogsResult, JediError> {
    run(config, build_players_sql(params)).await
}

pub async fn run_chat(
    config: &ClickHouseConfig,
    params: &FactorioParams,
) -> Result<LogsResult, JediError> {
    run(config, build_chat_sql(params)).await
}

pub async fn run_rotations(
    config: &ClickHouseConfig,
    params: &FactorioParams,
) -> Result<LogsResult, JediError> {
    run(config, build_rotations_sql(params)).await
}

#[cfg(test)]
mod tests {
    use super::super::bound::bound;
    use super::*;

    #[test]
    fn server_id_is_bound_or_left_out() {
        let hostile = "x' OR '1'='1";
        for build in [
            build_current_sql,
            build_snapshots_sql,
            build_players_sql,
            build_chat_sql,
            build_rotations_sql,
        ] {
            for none in [None, Some(String::new())] {
                let q = build(&FactorioParams {
                    server_id: none,
                    ..Default::default()
                });
                assert!(!q.sql.contains("server_id ="), "{}", q.sql);
                assert!(q.params.is_empty());
            }
            let q = build(&FactorioParams {
                server_id: Some(hostile.into()),
                ..Default::default()
            });
            assert!(!q.sql.contains('\''), "{}", q.sql);
            assert_eq!(bound(&q, "server_id"), hostile);
        }
    }

    #[test]
    fn rotations_filter_stands_alone() {
        let q = build_rotations_sql(&FactorioParams {
            server_id: Some("factorio-1".into()),
            limit: Some(3),
            ..Default::default()
        });
        assert!(q.sql.ends_with(
            "FROM gameops.factorio_rotations FINAL \
             WHERE server_id = {server_id:String} ORDER BY started_at DESC LIMIT 3"
        ));
    }

    #[test]
    fn clamps_bounds() {
        let p = FactorioParams {
            minutes: Some(999_999),
            limit: Some(999_999),
            ..Default::default()
        };
        let sql = build_snapshots_sql(&p).sql;
        assert!(sql.contains(&format!("INTERVAL {MAX_MINUTES} MINUTE")));
        assert!(sql.contains(&format!("LIMIT {MAX_LIMIT}")));
    }
}
