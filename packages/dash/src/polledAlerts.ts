import type { FiringAlert } from '@kbve/proto/clickhouse-schema';

const isPolled = (a: FiringAlert) => a.fingerprint.length === 64;

const identity = (a: FiringAlert) =>
	JSON.stringify([a.alertname, a.severity, a.namespace, a.pod, a.service, a.summary]);

export function dropPolledCopies(rows: FiringAlert[]): FiringAlert[] {
	const polled = rows.filter(isPolled);
	const lastPoll = polled.reduce((t, a) => (a.timestamp > t ? a.timestamp : t), '');
	const gone = new Set(polled.filter((a) => a.timestamp < lastPoll));
	const sent = rows
		.filter((a) => !isPolled(a))
		.sort((a, b) => a.starts_at.localeCompare(b.starts_at));
	for (const w of sent) {
		const twin = polled
			.filter((p) => !gone.has(p) && identity(p) === identity(w) && p.starts_at <= w.starts_at)
			.sort((a, b) => b.starts_at.localeCompare(a.starts_at))[0];
		if (twin) gone.add(twin);
	}
	return rows.filter((a) => !gone.has(a));
}
