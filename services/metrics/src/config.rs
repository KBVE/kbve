use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub errors_table: String,
    pub perf_table: String,
    pub events_table: String,
    pub groups_view: String,
    pub perf_view: String,
    pub events_view: String,
    pub allowed_origins: Vec<String>,
    pub max_body_bytes: usize,
    pub max_batch: usize,
    pub channel_capacity: usize,
    pub queue_max_bytes: usize,
    pub flush_rows: usize,
    pub flush_interval_ms: u64,
    pub insert_timeout_ms: u64,
    pub insert_max_retries: u32,
    pub rate_limit_per_min: u32,
    pub project_rate_limit_per_min: u32,
    pub global_rate_limit_per_min: u32,
    pub schema_recheck_ms: u64,
    pub outage_grace_ms: u64,
    pub final_flush_ms: u64,
    pub ingest_token: Option<String>,
    /// Projects whose events are taken only from a signed-in user or a
    /// service: a game whose players sign in has no use for anonymous
    /// reports, and anybody could post those.
    pub auth_projects: Vec<String>,
    /// What a trusted service -- a game server -- presents to post to an
    /// [`Config::auth_projects`] project, as nobody's user.
    pub service_token: Option<String>,
    pub metrics_port: u16,
}

fn get(key: &str, default: &str) -> String {
    env::var(key).unwrap_or_else(|_| default.to_string())
}

/// What `met triage` needs on top of [`Config`]. No `Debug`: it holds the
/// GitLab token, and a derived one would print it the first time somebody
/// logs the struct.
pub struct TriageConfig {
    pub gitlab_token: String,
    pub gitlab_api: String,
    pub project: String,
    pub since_hours: u32,
    pub min_events: u64,
    pub min_sessions: u64,
    pub max_new: usize,
    pub dry_run: bool,
    pub logs: LogsMode,
    pub log_min_lines: u64,
    pub log_min_days: u64,
    pub log_max_new: usize,
}

/// Whether pod-log error groups are triaged too: not at all, printed only, or written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogsMode {
    Off,
    DryRun,
    On,
}

/// Whether error groups become issues of the public repository: no, printed beside GitLab's,
/// or written there instead of on GitLab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicMode {
    Off,
    DryRun,
    On,
}

/// What the public tickets need. No `Debug`, for the token's sake.
pub struct PublicConfig {
    pub mode: PublicMode,
    pub token: Option<String>,
    pub api: String,
    pub repo: String,
    pub max_new: usize,
    pub max_open: usize,
    /// Events a day for a ticket. A visitor's own browser extension stays under it.
    pub min_events: u64,
    /// The same for the lines of a pod.
    pub min_lines: u64,
}

impl PublicConfig {
    pub fn from_env() -> Self {
        Self {
            mode: match get("TRIAGE_GITHUB", "off").trim() {
                "on" => PublicMode::On,
                "dry" | "dry-run" => PublicMode::DryRun,
                _ => PublicMode::Off,
            },
            token: env::var("GITHUB_TOKEN")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            api: get("GITHUB_API", "https://api.github.com")
                .trim_end_matches('/')
                .to_string(),
            repo: get("TRIAGE_GITHUB_REPO", "KBVE/kbve"),
            max_new: get("TRIAGE_GITHUB_MAX_NEW", "2").parse().unwrap_or(2),
            max_open: get("TRIAGE_GITHUB_MAX_OPEN", "20").parse().unwrap_or(20),
            min_events: get("TRIAGE_GITHUB_MIN_EVENTS", "10").parse().unwrap_or(10),
            min_lines: get("TRIAGE_GITHUB_MIN_LINES", "100").parse().unwrap_or(100),
        }
    }
}

impl LogsMode {
    fn parse(raw: &str) -> Self {
        match raw.trim() {
            "on" | "1" | "true" => Self::On,
            "dry" | "dry-run" => Self::DryRun,
            _ => Self::Off,
        }
    }
}

impl TriageConfig {
    pub fn from_env() -> anyhow::Result<Self> {
        let gitlab_token = env::var("GITLAB_TOKEN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow::anyhow!("GITLAB_TOKEN is required for triage"))?;
        Ok(Self {
            gitlab_token,
            gitlab_api: get("GITLAB_API", "https://gitlab.com/api/v4")
                .trim_end_matches('/')
                .to_string(),
            project: get("TRIAGE_PROJECT", "kbve/workspace"),
            since_hours: get("TRIAGE_SINCE_HOURS", "24").parse().unwrap_or(24),
            min_events: get("TRIAGE_MIN_EVENTS", "5").parse().unwrap_or(5),
            min_sessions: get("TRIAGE_MIN_SESSIONS", "2").parse().unwrap_or(2),
            max_new: get("TRIAGE_MAX_NEW", "5").parse().unwrap_or(5),
            dry_run: matches!(get("TRIAGE_DRY_RUN", "").trim(), "1" | "true"),
            logs: LogsMode::parse(&get("TRIAGE_LOGS", "off")),
            log_min_lines: get("TRIAGE_LOG_MIN_LINES", "100").parse().unwrap_or(100),
            log_min_days: get("TRIAGE_LOG_MIN_DAYS", "3").parse().unwrap_or(3),
            log_max_new: get("TRIAGE_LOG_MAX_NEW", "3").parse().unwrap_or(3),
        })
    }
}

/// What `met advisor` needs on top of [`TriageConfig`].
pub struct AdvisorConfig {
    pub baseline_hours: u32,
    pub stale_hours: u32,
}

impl AdvisorConfig {
    pub fn from_env() -> Self {
        Self {
            baseline_hours: get("ADVISOR_BASELINE_HOURS", "20").parse().unwrap_or(20),
            stale_hours: get("ADVISOR_STALE_HOURS", "12").parse().unwrap_or(12),
        }
    }
}

impl Config {
    pub fn from_env() -> Self {
        let allowed_origins = get("METRICS_ALLOWED_ORIGINS", "")
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        Self {
            host: get("HTTP_HOST", "0.0.0.0"),
            port: get("HTTP_PORT", "5500").parse().unwrap_or(5500),
            errors_table: get("METRICS_ERRORS_TABLE", "errors_distributed"),
            perf_table: get("METRICS_PERF_TABLE", "perf_distributed"),
            events_table: get("METRICS_EVENTS_TABLE", "events_distributed"),
            // Configurable alongside the table it aggregates: the read path used
            // to hardcode both names while ingest and the readiness probe honoured
            // METRICS_ERRORS_TABLE, so pointing ingest elsewhere left reads
            // querying a table nothing was being written to, with readiness green.
            groups_view: get("METRICS_GROUPS_VIEW", "error_groups"),
            perf_view: get("METRICS_PERF_VIEW", "perf_summary"),
            events_view: get("METRICS_EVENTS_VIEW", "event_counts"),
            allowed_origins,
            max_body_bytes: get("METRICS_MAX_BODY_BYTES", "262144")
                .parse()
                .unwrap_or(262144),
            max_batch: get("METRICS_MAX_BATCH", "50").parse().unwrap_or(50),
            channel_capacity: get("METRICS_CHANNEL_CAPACITY", "8192")
                .parse()
                .unwrap_or(8192),
            // Per table. Three full queues have to fit the pod's 256Mi limit with room to insert.
            queue_max_bytes: get("METRICS_QUEUE_MAX_BYTES", "25165824")
                .parse()
                .unwrap_or(25165824),
            flush_rows: get("METRICS_FLUSH_ROWS", "200").parse().unwrap_or(200),
            flush_interval_ms: get("METRICS_FLUSH_INTERVAL_MS", "2000")
                .parse()
                .unwrap_or(2000),
            insert_timeout_ms: get("METRICS_INSERT_TIMEOUT_MS", "5000")
                .parse()
                .unwrap_or(5000),
            insert_max_retries: get("METRICS_INSERT_MAX_RETRIES", "2").parse().unwrap_or(2),
            rate_limit_per_min: get("METRICS_RATE_LIMIT_PER_MIN", "120")
                .parse()
                .unwrap_or(120),
            project_rate_limit_per_min: get("METRICS_PROJECT_RATE_LIMIT_PER_MIN", "6000")
                .parse()
                .unwrap_or(6000),
            global_rate_limit_per_min: get("METRICS_GLOBAL_RATE_LIMIT_PER_MIN", "60000")
                .parse()
                .unwrap_or(60000),
            // How long a successful schema check is trusted. 0 re-verifies on
            // every probe, which is what the e2e wipe drill wants and what an
            // operator can reach for if a cluster is being rebuilt underneath.
            schema_recheck_ms: get("METRICS_SCHEMA_RECHECK_MS", "30000")
                .parse()
                .unwrap_or(30000),
            // Longer than a ClickHouse pod takes to restart (about 70s on 2026-12-22).
            outage_grace_ms: get("METRICS_OUTAGE_GRACE_MS", "180000")
                .parse()
                .unwrap_or(180000),
            // With an insert already under way (about 16s at worst), draining has to end inside the
            // pod's 30s termination grace.
            final_flush_ms: get("METRICS_FINAL_FLUSH_MS", "10000")
                .parse()
                .unwrap_or(10000),
            ingest_token: env::var("METRICS_INGEST_TOKEN")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            auth_projects: get("METRICS_AUTH_PROJECTS", "")
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            service_token: env::var("METRICS_SERVICE_TOKEN")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            metrics_port: get("METRICS_PROMETHEUS_PORT", "9090")
                .parse()
                .unwrap_or(9090),
        }
    }
}
