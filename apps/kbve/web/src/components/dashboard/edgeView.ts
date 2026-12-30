import { esc } from './html';
export const DASH = '—';

export type Check = {
	status: 'ok' | 'error' | 'pending';
	ms?: number;
	error?: string;
};

export interface EdgeFn {
	name: string;
	label: string;
	description: string;
	proxy: Check;
	direct: Check;
}

export type Health = 'up' | 'degraded' | 'down' | 'pending';

export function fnHealth(f: EdgeFn): Health {
	const s = [f.proxy.status, f.direct.status];
	if (s.includes('pending')) return 'pending';
	if (s.every((x) => x === 'ok')) return 'up';
	if (s.every((x) => x === 'error')) return 'down';
	return 'degraded';
}

const TONE: Record<Health, string> = {
	up: 'ok',
	degraded: 'warn',
	down: 'crit',
	pending: 'muted',
};

export const TILES = [
	{ id: 'total', label: 'Functions' },
	{ id: 'up', label: 'Up' },
	{ id: 'degraded', label: 'Degraded' },
	{ id: 'down', label: 'Down' },
	{ id: 'latency', label: 'Median latency' },
	{ id: 'version', label: 'Runtime' },
] as const;

export type TileId = (typeof TILES)[number]['id'];

export function median(values: readonly number[]): number | null {
	if (!values.length) return null;
	const s = [...values].sort((a, b) => a - b);
	const m = s.length >> 1;
	return s.length % 2 ? s[m] : Math.round((s[m - 1] + s[m]) / 2);
}

export function tileValues(
	fns: readonly EdgeFn[] | null,
	version: string | null,
): Record<TileId, { value: string; tone: string }> {
	const t = (value: string, tone = 'muted') => ({ value, tone });
	if (!fns)
		return Object.fromEntries(TILES.map((x) => [x.id, t(DASH)])) as Record<
			TileId,
			{ value: string; tone: string }
		>;
	const by = (h: Health) => fns.filter((f) => fnHealth(f) === h).length;
	const up = by('up');
	const degraded = by('degraded');
	const down = by('down');
	const lat = median(
		fns.flatMap((f) => (f.proxy.ms != null ? [f.proxy.ms] : [])),
	);
	return {
		total: t(String(fns.length)),
		up: t(`${up}/${fns.length}`, up === fns.length && up > 0 ? 'ok' : 'muted'),
		degraded: t(String(degraded), degraded ? 'warn' : 'muted'),
		down: t(String(down), down ? 'crit' : 'muted'),
		latency: t(lat == null ? DASH : `${lat} ms`),
		version: t(version ? `v${version}` : DASH),
	};
}

function pill(label: string, c: Check): string {
	const tone =
		c.status === 'ok' ? 'ok' : c.status === 'error' ? 'crit' : 'muted';
	const value =
		c.status === 'pending'
			? DASH
			: c.status === 'error'
				? (c.error ?? 'error')
				: `${c.ms ?? '?'} ms`;
	return `<span class="ed-pill" data-tone="${tone}" title="${esc(c.error ?? '')}"><span class="ed-pill__k">${label}</span>${esc(value)}</span>`;
}

export function sortFns(fns: readonly EdgeFn[]): EdgeFn[] {
	const rank: Record<Health, number> = {
		down: 0,
		degraded: 1,
		pending: 2,
		up: 3,
	};
	return [...fns].sort(
		(a, b) =>
			rank[fnHealth(a)] - rank[fnHealth(b)] || a.name.localeCompare(b.name),
	);
}

export function fnRowHtml(f: EdgeFn): string {
	return `<li class="ed-fn" data-tone="${TONE[fnHealth(f)]}"><span class="st-dot"></span><span class="ed-fn__body"><span class="ed-fn__head"><span class="ed-fn__label">${esc(f.label || f.name)}</span><code class="ed-fn__name">${esc(f.name)}</code></span><span class="ed-fn__desc">${esc(f.description)}</span></span><span class="ed-fn__checks">${pill('Proxy', f.proxy)}${pill('Direct', f.direct)}</span></li>`;
}
