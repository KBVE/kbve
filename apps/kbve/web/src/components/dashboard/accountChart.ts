import { formatDelta, ledgerLabel, type LedgerRow } from './accountView';
import { esc } from './html';

export type Currency = 'credits' | 'khash';

export interface ChartPoint {
	t: number;
	v: number;
	row: LedgerRow;
}

export function chartPoints(
	rows: readonly LedgerRow[],
	cur: Currency,
): ChartPoint[] {
	return rows
		.filter((r) => r.currency === cur && Number.isFinite(Date.parse(r.created_at)))
		.map((row) => ({ t: Date.parse(row.created_at), v: row.balance_after, row }))
		.sort((a, b) => a.t - b.t || a.row.ledger_id - b.row.ledger_id);
}

// Balances are whole units, so a step never drops below one.
export function niceTicks(min: number, max: number, count = 4): number[] {
	if (min === max) {
		const pad = Math.max(1, Math.abs(min) * 0.1);
		min -= pad;
		max += pad;
	}
	const raw = (max - min) / count;
	const mag = 10 ** Math.floor(Math.log10(raw));
	const step = Math.max(
		1,
		[1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw) ?? 10 * mag,
	);
	const lo = Math.floor(min / step) * step;
	const hi = Math.ceil(max / step) * step;
	const out: number[] = [];
	for (let v = lo; v <= hi + step / 2; v += step) out.push(Number(v.toFixed(6)));
	return out;
}

const compact = (n: number) =>
	n.toLocaleString(undefined, { notation: 'compact', maximumFractionDigits: 1 });

const day = (t: number) =>
	new Date(t).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });

const stamp = (t: number) =>
	new Date(t).toLocaleString(undefined, {
		month: 'short',
		day: 'numeric',
		year: 'numeric',
		hour: 'numeric',
		minute: '2-digit',
	});

const M = { top: 10, right: 12, bottom: 24 };
const H = 220;

export interface Layout {
	x: (t: number) => number;
	y: (v: number) => number;
	left: number;
	width: number;
	ticks: number[];
	t0: number;
	t1: number;
}

// The last entry's balance still holds today, so the line runs on to `now`.
export function layout(points: readonly ChartPoint[], width: number, now: number): Layout {
	const vs = points.map((p) => p.v);
	const ticks = niceTicks(Math.min(...vs), Math.max(...vs));
	const left = Math.max(...ticks.map((v) => compact(v).length)) * 7 + 10;
	const t0 = points[0]!.t;
	const t1 = Math.max(now, points[points.length - 1]!.t, t0 + 1);
	const lo = ticks[0]!;
	const hi = ticks[ticks.length - 1]!;
	const plotW = Math.max(1, width - left - M.right);
	const plotH = H - M.top - M.bottom;
	return {
		x: (t) => left + ((t - t0) / (t1 - t0)) * plotW,
		y: (v) => M.top + (1 - (v - lo) / (hi - lo || 1)) * plotH,
		left,
		width,
		ticks,
		t0,
		t1,
	};
}

export function chartSvg(points: readonly ChartPoint[], L: Layout, cur: Currency): string {
	const f = (n: number) => n.toFixed(1);
	const base = H - M.bottom;
	const right = L.width - M.right;
	let line = `M${f(L.x(points[0]!.t))} ${f(L.y(points[0]!.v))}`;
	for (const p of points.slice(1)) line += `H${f(L.x(p.t))}V${f(L.y(p.v))}`;
	line += `H${f(right)}`;
	const area = `${line}V${base}H${f(L.x(points[0]!.t))}Z`;
	const grid = L.ticks
		.map(
			(v) =>
				`<line class="ac-chart__grid" x1="${L.left}" x2="${f(right)}" y1="${f(L.y(v))}" y2="${f(L.y(v))}"/><text class="ac-chart__tick" x="${L.left - 8}" y="${f(L.y(v))}" dy="0.32em" text-anchor="end">${esc(compact(v))}</text>`,
		)
		.join('');
	const dates = [
		[L.t0, 'start', L.left],
		[(L.t0 + L.t1) / 2, 'middle', (L.left + right) / 2],
		[L.t1, 'end', right],
	] as const;
	const xAxis = dates
		.map(
			([t, anchor, x]) =>
				`<text class="ac-chart__tick" x="${f(x)}" y="${H - 6}" text-anchor="${anchor}">${esc(day(t))}</text>`,
		)
		.join('');
	const last = points[points.length - 1]!;
	return `<svg class="ac-chart__svg" width="${L.width}" height="${H}" viewBox="0 0 ${L.width} ${H}" role="img" aria-label="${esc(`${cur} balance over ${points.length} entries, now ${last.v.toLocaleString()}`)}">${grid}<path class="ac-chart__area" d="${area}"/><path class="ac-chart__line" d="${line}"/><circle class="ac-chart__end" cx="${f(right)}" cy="${f(L.y(last.v))}" r="4"/><line class="ac-chart__cross" y1="${M.top}" y2="${base}" hidden/><circle class="ac-chart__dot" r="5" hidden/>${xAxis}</svg>`;
}

export function chartSummary(points: readonly ChartPoint[], cur: Currency): string {
	const first = points[0]!;
	const last = points[points.length - 1]!;
	const net = last.v - (first.v - first.row.delta);
	const n = points.length;
	return `${last.v.toLocaleString()} ${cur} now, ${formatDelta(net)} across ${n} ${n === 1 ? 'entry' : 'entries'} since ${day(first.t)}`;
}

const nearest = (points: readonly ChartPoint[], L: Layout, px: number) => {
	let best = 0;
	for (let i = 1; i < points.length; i++)
		if (Math.abs(L.x(points[i]!.t) - px) < Math.abs(L.x(points[best]!.t) - px)) best = i;
	return best;
};

// Drawn on demand from the rows the page already holds: nothing loads until
// a chart tab is opened, and a resize redraws at the new width.
export function mountBalanceChart(
	host: HTMLElement,
	rows: readonly LedgerRow[],
	cur: Currency,
): () => void {
	const points = chartPoints(rows, cur);
	if (!points.length) {
		host.innerHTML = `<p class="ac-chart__none">No ${cur} entries yet</p>`;
		return () => {};
	}
	let L: Layout;
	let at = -1;
	let width = 0;

	const show = (i: number) => {
		const svg = host.querySelector('svg');
		const tip = host.querySelector<HTMLElement>('.ac-chart__tip');
		if (!svg || !tip) return;
		const cross = svg.querySelector<SVGLineElement>('.ac-chart__cross')!;
		const dot = svg.querySelector<SVGCircleElement>('.ac-chart__dot')!;
		at = i;
		if (i < 0) {
			cross.setAttribute('hidden', '');
			dot.setAttribute('hidden', '');
			tip.hidden = true;
			return;
		}
		const p = points[i]!;
		const x = L.x(p.t);
		const y = L.y(p.v);
		cross.setAttribute('x1', String(x));
		cross.setAttribute('x2', String(x));
		dot.setAttribute('cx', String(x));
		dot.setAttribute('cy', String(y));
		cross.removeAttribute('hidden');
		dot.removeAttribute('hidden');
		const { text, ref } = ledgerLabel(p.row);
		tip.innerHTML = `<span class="ac-chart__tip-when">${esc(stamp(p.t))}</span><strong>${esc(p.v.toLocaleString())} ${cur}</strong><span class="ac-chart__tip-what"><span data-tone="${p.row.delta >= 0 ? 'ok' : 'crit'}">${esc(formatDelta(p.row.delta))}</span> ${esc(text)}${ref ? ` <code>${esc(ref)}</code>` : ''}</span>`;
		tip.hidden = false;
		const tw = tip.offsetWidth;
		const th = tip.offsetHeight;
		// Above the point when it fits, else below, so the card never sits on
		// the step it describes.
		const ty = y - th - 12 >= 0 ? y - th - 12 : y + 12;
		tip.style.transform = `translate(${Math.min(Math.max(0, x - tw / 2), width - tw)}px, ${ty}px)`;
	};

	const draw = () => {
		const w = Math.round(host.clientWidth);
		if (!w || w === width) return;
		width = w;
		L = layout(points, w, Date.now());
		host.innerHTML = `<p class="ac-chart__sum">${esc(chartSummary(points, cur))}</p><div class="ac-chart__plot">${chartSvg(points, L, cur)}<div class="ac-chart__tip" hidden></div></div>`;
		const svg = host.querySelector('svg')!;
		svg.setAttribute('tabindex', '0');
		svg.addEventListener('pointermove', (e) => show(nearest(points, L, e.offsetX)));
		svg.addEventListener('pointerleave', () => show(-1));
		svg.addEventListener('blur', () => show(-1));
		svg.addEventListener('keydown', (e) => {
			const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
			if (e.key === 'Home' || e.key === 'End') {
				e.preventDefault();
				return show(e.key === 'Home' ? 0 : points.length - 1);
			}
			if (!step) return;
			e.preventDefault();
			show(Math.min(points.length - 1, Math.max(0, (at < 0 ? points.length : at) + step)));
		});
	};

	draw();
	const ro = new ResizeObserver(draw);
	ro.observe(host);
	return () => {
		ro.disconnect();
		host.replaceChildren();
	};
}
