export {
	type KanbanBreakdown,
	type ServiceStatus,
	failureStatus,
	feedStatus,
	kanbanBreakdown,
	statusLabel,
} from '@kbve/dash';
import { loadTone, type ServiceStatus } from '@kbve/dash';

export function statusColor(status: ServiceStatus): string {
	switch (status) {
		case 'ok':
			return 'var(--kbve-status-healthy)';
		case 'error':
			return 'var(--kbve-status-critical)';
		case 'loading':
			return 'var(--kbve-status-neutral)';
		case 'unavailable':
		case 'degraded':
		case 'stale':
			return 'var(--kbve-status-warning)';
	}
}

export function edgeStatus(operational: number, total: number): ServiceStatus {
	return operational < total ? 'degraded' : 'ok';
}

// No checks at all is a health endpoint saying nothing, not one saying fine.
export function gameOpsStatus(s: { up: number; games: number }): ServiceStatus {
	if (s.games === 0) return 'unavailable';
	return s.up === s.games ? 'ok' : 'degraded';
}

const LOAD_COLOR = {
	ok: 'var(--kbve-status-healthy)',
	warn: '#eab308',
	bad: 'var(--kbve-status-critical)',
} as const;

export function getThresholdColor(value: number): string {
	return LOAD_COLOR[loadTone(value)];
}

export const FORGEJO_PAGE_LIMIT = 50;

/**
 * Forgejo pages repo search, so the page length is a ceiling rather than a
 * count. X-Total-Count is the real total when the proxy (and CORS) let it
 * through; without it a full page can only be reported as a lower bound.
 */
export function forgejoRepoTotal(
	header: string | null,
	fetched: number,
	limit: number = FORGEJO_PAGE_LIMIT,
): { total: number; exact: boolean } {
	const parsed = header === null || header.trim() === '' ? NaN : Number(header);
	if (Number.isInteger(parsed) && parsed >= fetched)
		return { total: parsed, exact: true };
	return { total: fetched, exact: fetched < limit };
}

// A stale count outlives the reason it was right, so an errored fetch shows
// no number rather than the last good one.
export function alertsStripView(
	firingCount: number | null,
	state: 'idle' | 'loading' | 'ok' | 'error',
): { total: string; count: number | null; message: string | null } {
	if (state === 'error')
		return { total: '—', count: null, message: 'Alerts unavailable' };
	// The count's slot starts at zero and climbs once the alerts arrive.
	const count = firingCount ?? 0;
	return { total: String(count), count, message: null };
}

// Cards poll slower than the 2-minute cache so a tick is a real fetch, and the
// edge sweep (one request per function) runs at most twice an hour.
export const AUTO_REFRESH_MS = 5 * 60 * 1000;

export function shouldAutoRefresh(s: {
	lastUpdated: number | null;
	now: number;
	visible: boolean;
	loading: boolean;
	intervalMs?: number;
}): boolean {
	if (!s.visible || s.loading) return false;
	if (s.lastUpdated === null) return false;
	return s.now - s.lastUpdated >= (s.intervalMs ?? AUTO_REFRESH_MS);
}

const pad = (n: number) => String(n).padStart(2, '0');
const clock = (d: Date) => `${pad(d.getHours())}:${pad(d.getMinutes())}`;
const sameDay = (a: Date, b: Date) =>
	a.getFullYear() === b.getFullYear() &&
	a.getMonth() === b.getMonth() &&
	a.getDate() === b.getDate();
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

function stamp(d: Date, now: Date): string {
	return sameDay(d, now)
		? clock(d)
		: `${MONTHS[d.getMonth()]} ${d.getDate()} ${clock(d)}`;
}

/**
 * A bare HH:MM read as "everything was checked then" even when part of it was
 * served from the local cache; the oldest cached figure is named instead.
 */
export function updatedLabel(
	updated: Date,
	cachedAt: number | null,
	now: Date,
): string {
	const base = stamp(updated, now);
	return cachedAt === null
		? base
		: `${base} · cached ${stamp(new Date(cachedAt), now)}`;
}
