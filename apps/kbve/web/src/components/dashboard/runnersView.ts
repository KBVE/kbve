import type { CiRunner, CiRunnerJob, ListRunnersResponse } from '@kbve/proto/ci_registry-schema';
import { esc } from './html';

export const DASH = '—';

export const TILES = [
	{ id: 'online', label: 'Runners online' },
	{ id: 'running', label: 'Jobs running' },
	{ id: 'waiting', label: 'Jobs waiting' },
	{ id: 'longest', label: 'Longest wait' },
] as const;

export type TileId = (typeof TILES)[number]['id'];
type Tile = { value: string; tone: string };

const LONG_WAIT_MIN = 15;
/** Beyond this the rows say how many more there are. */
export const JOBS_SHOWN = 30;

const minutesSince = (iso: string, now: number): number | null => {
	const t = Date.parse(iso);
	return Number.isNaN(t) ? null : Math.max(0, Math.floor((now - t) / 60_000));
};

/** How long since `iso`, as "4 min" or "2 h 5 min". */
export function since(iso: string, now: number): string {
	const m = minutesSince(iso, now);
	if (m === null) return DASH;
	if (m < 1) return 'under 1 min';
	if (m < 60) return `${m} min`;
	const h = Math.floor(m / 60);
	return h < 48 ? `${h} h ${m % 60} min` : `${Math.floor(h / 24)} days`;
}

export function refLabel(ref: string): string {
	const mr = /^refs\/merge-requests\/(\d+)\//.exec(ref);
	return mr ? `!${mr[1]}` : ref;
}

/** What to say of a runner; `jobs` is how many of ours it is running. */
export function runnerState(r: CiRunner, jobs: number): { label: string; tone: string } {
	if (r.status !== 'online') {
		const label = r.status === 'never_contacted' ? 'Never connected' : r.status === 'stale' ? 'Stale' : 'Offline';
		return { label, tone: r.paused ? 'muted' : 'warn' };
	}
	if (jobs) return { label: `${jobs} ${jobs === 1 ? 'job' : 'jobs'}${r.paused ? ', then paused' : ''}`, tone: 'ok' };
	return r.paused ? { label: 'Paused', tone: 'warn' } : { label: 'Idle', tone: 'ok' };
}

/** An unpaused, online runner carries every tag the job asks for; true when a runner's tags are unknown. */
export function hasRunner(job: CiRunnerJob, runners: readonly CiRunner[]): boolean {
	return runners.some(
		(r) =>
			r.status === 'online' &&
			!r.paused &&
			(!r.detail || (job.tags ?? []).every((t) => r.detail?.tags?.includes(t))),
	);
}

export function tileValues(d: ListRunnersResponse | null, now: number): Record<TileId, Tile> {
	if (!d) {
		const none = { value: DASH, tone: 'muted' };
		return { online: none, running: none, waiting: none, longest: none };
	}
	const runners = d.runners ?? [];
	const online = runners.filter((r) => r.status === 'online').length;
	const waiting = d.waiting ?? [];
	const oldest = waiting[0]?.since;
	const wait = oldest ? minutesSince(oldest, now) : null;
	const more = d.truncated ? '+' : '';
	return {
		online: { value: `${online}/${runners.length}`, tone: online === runners.length && online ? 'ok' : 'warn' },
		running: { value: `${d.running?.length ?? 0}${more}`, tone: 'muted' },
		waiting: { value: `${waiting.length}${more}`, tone: 'muted' },
		longest: {
			value: oldest ? since(oldest, now) : 'None',
			tone: wait !== null && wait >= LONG_WAIT_MIN ? 'warn' : 'muted',
		},
	};
}

const tagsHtml = (tags: readonly string[] | undefined) =>
	(tags ?? []).map((t) => `<code class="rn-tag">${esc(t)}</code>`).join('');

export function runnerRowHtml(r: CiRunner, jobs: number, now: number): string {
	const s = runnerState(r, jobs);
	const seen =
		r.status !== 'online' && r.detail?.contacted_at ? `Last seen ${since(r.detail.contacted_at, now)} ago` : '';
	return `<li class="rn-row" data-tone="${s.tone}"><span class="st-dot"></span><span class="rn-row__body"><span class="rn-row__name">${esc(r.name || `Runner ${r.id}`)}</span><span class="rn-row__meta">${tagsHtml(r.detail?.tags)}${esc(seen)}</span></span><span class="rn-row__end">${esc(s.label)}</span></li>`;
}

export function jobRowHtml(j: CiRunnerJob, runners: readonly CiRunner[], now: number): string {
	const on = j.runner_id === undefined ? undefined : runners.find((r) => r.id === j.runner_id);
	const stuck = j.runner_id === undefined && !hasRunner(j, runners);
	const tone = stuck ? 'warn' : j.runner_id === undefined ? 'muted' : 'ok';
	const where =
		j.runner_id === undefined
			? `${stuck ? 'No online runner takes this ' : ''}${tagsHtml(j.tags)}`
			: esc(on?.name ?? 'A shared runner');
	const href = /^https:\/\//.test(j.web_url) ? ` href="${esc(j.web_url)}" target="_blank" rel="noopener"` : '';
	return `<li class="rn-row" data-tone="${tone}"><span class="st-dot"></span><span class="rn-row__body"><a class="rn-row__name"${href}>${esc(j.name)}</a><span class="rn-row__meta">${esc(refLabel(j.ref))} · ${where}</span></span><span class="rn-row__end">${esc(since(j.since, now))}</span></li>`;
}

export function jobRows(jobs: readonly CiRunnerJob[], runners: readonly CiRunner[], now: number): string {
	const rows = jobs.slice(0, JOBS_SHOWN).map((j) => jobRowHtml(j, runners, now));
	const more = jobs.length - JOBS_SHOWN;
	if (more > 0) rows.push(`<li class="rn-row rn-row--more">and ${more} more</li>`);
	return rows.join('');
}
