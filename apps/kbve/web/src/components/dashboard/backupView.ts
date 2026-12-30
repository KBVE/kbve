import { ago } from './clickhouseView';
import { esc } from './html';
import { DASH, formatBytesBin, type DiskTone } from './storageView';

export interface Backups {
	/** Unix seconds; 0 when no backup exists, null where Prometheus has no such series. */
	last: number | null;
	from: number | null;
	failed: number | null;
	walAge: number | null;
	walWaiting: number | null;
	dbBytes: number | null;
}

const NS = '{namespace="kilobase"}';

export const BACKUP_QUERIES: Record<keyof Backups, string> = {
	last: `max(barman_cloud_cloudnative_pg_io_last_available_backup_timestamp${NS})`,
	from: `max(barman_cloud_cloudnative_pg_io_first_recoverability_point${NS})`,
	failed: `max(barman_cloud_cloudnative_pg_io_last_failed_backup_timestamp${NS})`,
	walAge: `min(cnpg_pg_stat_archiver_seconds_since_last_archival${NS})`,
	walWaiting: 'max(cnpg_collector_pg_wal_archive_status{namespace="kilobase",value="ready"})',
	dbBytes: `max(sum by (pod) (cnpg_pg_database_size_bytes${NS}))`,
};

export const BACKUP_TILES = [
	{ id: 'last', label: 'Last backup' },
	{ id: 'window', label: 'Restores back to' },
	{ id: 'wal', label: 'WAL archived' },
	{ id: 'failed', label: 'Last failure' },
	{ id: 'size', label: 'Database size' },
] as const;

export type BackupTileId = (typeof BACKUP_TILES)[number]['id'];
type Cell = { value: string; tone: DiskTone };

const HOUR = 3600;
const day = (s: number) =>
	new Date(s * 1000).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', timeZone: 'UTC' });

export function backupValues(
	b: Backups | null,
	now: number,
): Record<BackupTileId, Cell> {
	const none: Cell = { value: DASH, tone: 'muted' };
	if (!b) return { last: none, window: none, wal: none, failed: none, size: none };
	const age = b.last ? now / 1000 - b.last : null;
	const failing = !!b.failed && b.failed > (b.last ?? 0);
	return {
		// Base backups run nightly; one missed is late, two is a fault.
		last:
			b.last === 0
				? { value: 'None', tone: 'crit' }
				: b.last && age !== null
				? {
						value: ago(b.last * 1000, now),
						tone: age > 50 * HOUR ? 'crit' : age > 26 * HOUR ? 'warn' : 'ok',
					}
				: none,
		window: b.from ? { value: day(b.from), tone: 'muted' } : none,
		wal:
			b.walAge === null
				? none
				: {
						value: b.walWaiting ? `${b.walWaiting} waiting` : ago(now - b.walAge * 1000, now),
						tone: b.walAge > HOUR ? 'crit' : b.walAge > HOUR / 4 ? 'warn' : 'ok',
					},
		failed:
			b.failed === null
				? none
				: b.failed === 0
					? { value: 'None', tone: 'ok' }
					: { value: day(b.failed), tone: failing ? 'crit' : 'muted' },
		size: b.dbBytes === null ? none : { value: formatBytesBin(b.dbBytes), tone: 'muted' },
	};
}

/** One target backup reported, from the Pushgateway's series. */
export interface HostTarget {
	target: string;
	destination: string;
	lastGood: number | null;
	lastRun: number | null;
	outcome: string | null;
	copies: number;
	bytes: number;
	readable: boolean;
}

export interface HostReport {
	/** Unix seconds of the newest report from any host; null when none. */
	reportedAt: number | null;
	targets: HostTarget[];
}

export const HOST_QUERIES = {
	lastGood: 'backup_last_success_timestamp_seconds',
	lastRun: 'backup_last_run_timestamp_seconds',
	outcome: 'backup_last_outcome == 1',
	copies: 'backup_copies',
	bytes: 'backup_bytes',
	readable: 'backup_target_readable',
	reportedAt: 'max(backup_report_timestamp_seconds)',
} as const;

type Row = { metric: Record<string, string>; value: number };

export function toHostReport(rows: Record<Exclude<keyof typeof HOST_QUERIES, 'reportedAt'>, Row[]>, reportedAt: number | null): HostReport {
	const by = new Map<string, HostTarget>();
	const get = (m: Record<string, string>) => {
		const key = `${m['destination'] ?? ''}/${m['target'] ?? ''}`;
		let t = by.get(key);
		if (!t) {
			t = {
				target: m['target'] ?? '?',
				destination: m['destination'] ?? '?',
				lastGood: null,
				lastRun: null,
				outcome: null,
				copies: 0,
				bytes: 0,
				readable: true,
			};
			by.set(key, t);
		}
		return t;
	};
	for (const r of rows.lastGood) get(r.metric).lastGood = r.value;
	for (const r of rows.lastRun) get(r.metric).lastRun = r.value;
	for (const r of rows.outcome) get(r.metric).outcome = r.metric['outcome'] ?? null;
	for (const r of rows.copies) get(r.metric).copies = r.value;
	for (const r of rows.bytes) get(r.metric).bytes = r.value;
	for (const r of rows.readable) get(r.metric).readable = r.value === 1;
	return {
		reportedAt: reportedAt && Number.isFinite(reportedAt) ? reportedAt : null,
		targets: [...by.values()].sort((a, b) => a.target.localeCompare(b.target)),
	};
}

/** Daily copies: a missed night is late, two is a fault, like the S3 base backups. */
export function hostTone(t: HostTarget, now: number): DiskTone {
	if (!t.readable || t.lastGood === null) return 'crit';
	const age = now / 1000 - t.lastGood;
	if (age > 50 * HOUR) return 'crit';
	if (age > 26 * HOUR || (t.outcome !== null && t.outcome !== 'succeeded')) return 'warn';
	return 'ok';
}

export function hostRowHtml(t: HostTarget, now: number): string {
	const tone = hostTone(t, now);
	const badge = !t.readable
		? 'unreadable'
		: t.lastGood === null
			? 'no good copy'
			: ago(t.lastGood * 1000, now);
	const meta = [
		`${t.copies} ${t.copies === 1 ? 'copy' : 'copies'} on ${t.destination}`,
		formatBytesBin(t.bytes),
		t.outcome && t.outcome !== 'succeeded' && t.lastRun ? `last run ${t.outcome} ${ago(t.lastRun * 1000, now)}` : null,
	]
		.filter(Boolean)
		.join(' · ');
	return `<li class="st-vol" data-tone="${tone}"><span class="st-dot"></span><div class="st-vol__body"><div class="st-vol__head"><span class="st-vol__name">${esc(t.target)}</span><span class="gf-badge" data-tone="${tone}">${esc(badge)}</span></div><p class="st-vol__meta">${esc(meta)}</p></div></li>`;
}

/** The newest copy of one target from one member on a drive, from `backup drive-report`. */
export interface DriveCopy {
	drive: string;
	target: string;
	member: string;
	/** Unix seconds; null when the member has no copy on the drive. */
	at: number | null;
	outcome: string | null;
	bytes: number;
	kept: number;
	/** Unix seconds of the first cron fire after the newest good copy; null when none succeeded. */
	due: number | null;
}

export interface DriveSeen {
	drive: string;
	/** The member it was plugged into when it was last reported. */
	member: string;
	at: number;
	free: number | null;
	total: number | null;
}

export interface DriveReport {
	drives: DriveSeen[];
	copies: DriveCopy[];
}

export const DRIVE_QUERIES = {
	at: 'backup_drive_copy_timestamp_seconds',
	outcome: 'backup_drive_copy_outcome == 1',
	bytes: 'backup_drive_copy_bytes',
	kept: 'backup_drive_copies_kept',
	due: 'backup_drive_copy_due_timestamp_seconds',
	free: 'backup_drive_free_bytes',
	total: 'backup_drive_total_bytes',
	seen: 'backup_drive_report_timestamp_seconds',
} as const;

export function toDriveReport(rows: Record<keyof typeof DRIVE_QUERIES, Row[]>): DriveReport {
	const copies = new Map<string, DriveCopy>();
	const copy = (m: Record<string, string>) => {
		const key = `${m['drive'] ?? ''}/${m['target'] ?? ''}/${m['member'] ?? ''}`;
		let c = copies.get(key);
		if (!c) {
			c = {
				drive: m['drive'] ?? '?',
				target: m['target'] ?? '?',
				member: m['member'] ?? '?',
				at: null,
				outcome: null,
				bytes: 0,
				kept: 0,
				due: null,
			};
			copies.set(key, c);
		}
		return c;
	};
	// Every member the row names has a kept count, 0 when it has no copy.
	for (const r of rows.kept) copy(r.metric).kept = r.value;
	for (const r of rows.at) copy(r.metric).at = r.value;
	for (const r of rows.outcome) copy(r.metric).outcome = r.metric['outcome'] ?? null;
	for (const r of rows.bytes) copy(r.metric).bytes = r.value;
	for (const r of rows.due) copy(r.metric).due = r.value;

	const drives = new Map<string, DriveSeen>();
	for (const r of rows.seen) {
		const d = r.metric['drive'] ?? '?';
		drives.set(d, { drive: d, member: r.metric['member'] ?? '?', at: r.value, free: null, total: null });
	}
	for (const r of rows.free) {
		const d = drives.get(r.metric['drive'] ?? '?');
		if (d) d.free = r.value;
	}
	for (const r of rows.total) {
		const d = drives.get(r.metric['drive'] ?? '?');
		if (d) d.total = r.value;
	}
	return {
		drives: [...drives.values()].sort((a, b) => a.drive.localeCompare(b.drive)),
		copies: [...copies.values()].sort(
			(a, b) =>
				a.drive.localeCompare(b.drive) ||
				a.target.localeCompare(b.target) ||
				a.member.localeCompare(b.member),
		),
	};
}

const WEEK = 7 * 24 * HOUR;

/** Late once past its due time, a fault a week past it; no good copy at all is a fault. */
export function driveTone(c: DriveCopy, now: number): DiskTone {
	if (c.due === null) return 'crit';
	const late = now / 1000 - c.due;
	if (late > WEEK) return 'crit';
	if (late > 0 || (c.outcome !== null && c.outcome !== 'succeeded')) return 'warn';
	return 'ok';
}

export function driveRowHtml(c: DriveCopy, now: number): string {
	const tone = driveTone(c, now);
	const late = c.due !== null && now / 1000 > c.due;
	const badge =
		c.at === null ? 'no copy' : c.due === null ? 'no good copy' : late ? 'overdue' : ago(c.at * 1000, now);
	const meta = [
		`on ${c.drive}`,
		c.at === null ? null : formatBytesBin(c.bytes),
		`${c.kept} kept`,
		c.due === null ? null : late ? `due ${day(c.due)}, ${ago(c.due * 1000, now)}` : `next due ${day(c.due)}`,
		c.outcome && c.outcome !== 'succeeded' && c.at ? `newest ${c.outcome} ${ago(c.at * 1000, now)}` : null,
	]
		.filter(Boolean)
		.join(' · ');
	return `<li class="st-vol" data-tone="${tone}"><span class="st-dot"></span><div class="st-vol__body"><div class="st-vol__head"><span class="st-vol__name">${esc(`${c.target} · ${c.member}`)}</span><span class="gf-badge" data-tone="${tone}">${esc(badge)}</span></div><p class="st-vol__meta">${esc(meta)}</p></div></li>`;
}

/** Where each drive was last seen, and its space then. Drives sit unplugged, so an old report is not a fault. */
export function driveSeenLine(r: DriveReport | null, now: number): { text: string; tone: DiskTone } {
	if (!r || r.drives.length === 0) return { text: 'No drive reported yet', tone: 'muted' };
	const text = r.drives
		.map((d) => {
			const space =
				d.free !== null && d.total !== null ? `, ${formatBytesBin(d.free)} free of ${formatBytesBin(d.total)}` : '';
			return `${d.drive} on ${d.member} ${ago(d.at * 1000, now)}${space}`;
		})
		.join('; ');
	return { text, tone: 'muted' };
}

/** The hourly report itself: stale means no host has checked in. */
export function hostReportLine(r: HostReport | null, now: number): { text: string; tone: DiskTone } {
	if (!r || r.reportedAt === null) return { text: 'No report from a backup host yet', tone: 'muted' };
	const age = now / 1000 - r.reportedAt;
	return {
		text: `A host reported ${ago(r.reportedAt * 1000, now)}`,
		tone: age > 6 * HOUR ? 'crit' : age > 2 * HOUR ? 'warn' : 'ok',
	};
}
