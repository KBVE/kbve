/**
 * ClickHouse schema types for dashboard consumers.
 *
 * Re-exports generated proto types with consumer-friendly aliases.
 * The proto-generated schema (clickhouse-schema.ts) is the source of truth.
 * Hand-written interfaces in clickhouseService.ts are replaced by these.
 */
import {
	LogEntrySchema,
	LogStatsBucketSchema,
	QueryLogsRequestSchema,
	QueryLogsResponseSchema,
	QueryLogStatsResponseSchema,
	SeverityLevelSchema,
	SeverityLevels,
	type LogEntry,
	type LogStatsBucket,
	type QueryLogsRequest,
	type QueryLogsResponse,
	type QueryLogStatsResponse,
	type SeverityLevelValue,
} from '@kbve/proto/clickhouse-schema';

// Re-export generated schemas
export {
	LogEntrySchema,
	LogStatsBucketSchema,
	QueryLogsRequestSchema,
	QueryLogsResponseSchema,
	QueryLogStatsResponseSchema,
	SeverityLevelSchema,
	SeverityLevels,
};

// Re-export generated types
export type {
	LogEntry,
	LogStatsBucket,
	QueryLogsRequest,
	QueryLogsResponse,
	QueryLogStatsResponse,
	SeverityLevelValue,
};

// ---------------------------------------------------------------------------
// Consumer-friendly aliases — map proto names to dashboard names.
// These are type aliases, not new interfaces. The proto is still the source.
// ---------------------------------------------------------------------------

/** A single log row from ClickHouse (alias for LogEntry) */
export type LogRow = LogEntry;
export const LogRowSchema = LogEntrySchema;

/**
 * A stats aggregation row as returned by the ClickHouse SQL query.
 * The SQL aliases count() as `cnt` (string), which differs from the proto
 * `LogStatsBucket.count` (number). This type reflects the actual wire format.
 */
export interface StatRow {
	pod_namespace: string;
	service: string;
	level: string;
	cnt: string;
}

// Re-export the proto version for consumers that need it
export { LogStatsBucketSchema as StatRowProtoSchema };

/** Log query response — rows are LogRow[] matching the SQL SELECT */
export interface QueryData {
	rows: LogRow[];
	count: number;
}

/** Stats query response (alias for QueryLogStatsResponse with rows alias) */
export interface StatsData {
	rows: StatRow[];
	count: number;
}

/**
 * An `error_groups` row — `level = 'error'` messages collapsed into a
 * normalized `signature` and aggregated by frequency. Wire format from the
 * ClickHouse SQL: `cnt` is a string, `last_seen` is a ClickHouse datetime
 * string, `sample` is a representative raw message for the group.
 */
export interface ErrorGroupRow {
	pod_namespace: string;
	service: string;
	signature: string;
	cnt: string;
	last_seen: string;
	sample: string;
}

/** Error-groups query response */
export interface ErrorGroupsData {
	rows: ErrorGroupRow[];
	count: number;
}

/** Query parameters sent to the logs edge function */
export type QueryParams = {
	pod_namespace?: string | null;
	service?: string | null;
	level?: string | null;
	search?: string | null;
	minutes?: number;
	limit?: number;
};
