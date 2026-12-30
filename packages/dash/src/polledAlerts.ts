import type { FiringAlert } from '@kbve/proto/clickhouse-schema';

// Rows from the alerts-poll job, removed 2026-12-23. They age out of the 7 day
// range on 2026-12-31; then delete this file, polledAlerts.test.ts and the one
// call in alerts.ts (#467).

// The job keyed its rows by a sha256, Alertmanager by 16 hex.
const isPolled = (a: FiringAlert) => a.fingerprint.length === 64;

const identity = (a: FiringAlert) =>
	JSON.stringify([a.alertname, a.severity, a.namespace, a.pod, a.service, a.summary]);

/**
 * Prometheus alerts reached the table twice, by webhook and by poll, under
 * different fingerprints. The webhook row stands for both; a poll wrote no
 * "resolved", so a polled row is current only if the latest poll wrote it.
 */
export function dropPolledCopies(rows: FiringAlert[]): FiringAlert[] {
	const polled = rows.filter(isPolled);
	const lastPoll = polled.reduce((t, a) => (a.timestamp > t ? a.timestamp : t), '');
	const gone = new Set(polled.filter((a) => a.timestamp < lastPoll));
	const sent = rows
		.filter((a) => !isPolled(a))
		.sort((a, b) => a.starts_at.localeCompare(b.starts_at));
	for (const w of sent) {
		// A poll dates an alert from pending, so its twin starts no later.
		const twin = polled
			.filter((p) => !gone.has(p) && identity(p) === identity(w) && p.starts_at <= w.starts_at)
			.sort((a, b) => b.starts_at.localeCompare(a.starts_at))[0];
		if (twin) gone.add(twin);
	}
	return rows.filter((a) => !gone.has(a));
}
