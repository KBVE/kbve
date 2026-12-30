import { niceTicks } from './accountChart';
import { bucketLabel, fmtInt, type Granularity, type Stack } from './cubeView';
import { esc } from './html';

const M = { top: 10, right: 12, bottom: 24 };
export const H = 220;

export interface ColumnLayout {
	left: number;
	width: number;
	band: number;
	bar: number;
	ticks: number[];
	x: (i: number) => number;
	y: (v: number) => number;
}

export function columnLayout(stack: Stack, width: number): ColumnLayout {
	const ticks = niceTicks(0, Math.max(1, ...stack.buckets.map((b) => b.total)));
	const left = Math.max(...ticks.map((v) => fmtInt(v).length)) * 7 + 10;
	const plotW = Math.max(1, width - left - M.right);
	const plotH = H - M.top - M.bottom;
	const band = plotW / Math.max(1, stack.buckets.length);
	const hi = ticks[ticks.length - 1]!;
	return {
		left,
		width,
		band,
		// Thin bands keep a hairline gap only while there is room for one.
		bar: band >= 4 ? Math.min(48, band * 0.72) : band,
		ticks,
		x: (i) => left + i * band + band / 2,
		y: (v) => M.top + (1 - v / (hi || 1)) * plotH,
	};
}

export function columnsSvg(stack: Stack, L: ColumnLayout, gran: Granularity, label: string): string {
	const f = (n: number) => n.toFixed(1);
	const right = L.width - M.right;
	const base = H - M.bottom;
	const grid = L.ticks
		.map(
			(v) =>
				`<line class="cb-chart__grid" x1="${L.left}" x2="${f(right)}" y1="${f(L.y(v))}" y2="${f(L.y(v))}"/><text class="cb-chart__tick" x="${L.left - 8}" y="${f(L.y(v))}" dy="0.32em" text-anchor="end">${esc(fmtInt(v))}</text>`,
		)
		.join('');
	let cols = '';
	stack.buckets.forEach((b, i) => {
		const x = L.x(i) - L.bar / 2;
		let acc = 0;
		for (const k of stack.keys) {
			const v = b.values[k] ?? 0;
			if (!v) continue;
			const y0 = L.y(acc);
			acc += v;
			const y1 = L.y(acc);
			cols += `<rect class="cb-chart__seg" data-level="${esc(k)}" x="${f(x)}" y="${f(y1)}" width="${f(L.bar)}" height="${f(Math.max(0.5, y0 - y1))}"/>`;
		}
	});
	const n = stack.buckets.length;
	const marks: [number, 'start' | 'middle' | 'end'][] =
		n === 1 ? [[0, 'middle']] : n === 2 ? [[0, 'start'], [1, 'end']] : [[0, 'start'], [Math.floor((n - 1) / 2), 'middle'], [n - 1, 'end']];
	const xAxis = marks
		.map(([i, anchor]) => {
			const x = anchor === 'start' ? L.x(i) - L.bar / 2 : anchor === 'end' ? L.x(i) + L.bar / 2 : L.x(i);
			return `<text class="cb-chart__tick" x="${f(x)}" y="${H - 6}" text-anchor="${anchor}">${esc(bucketLabel(stack.buckets[i]!.t, gran))}</text>`;
		})
		.join('');
	return `<svg class="cb-chart__svg" width="${L.width}" height="${H}" viewBox="0 0 ${L.width} ${H}" role="img" aria-label="${esc(label)}">${grid}<rect class="cb-chart__hi" y="${M.top}" height="${base - M.top}" width="${f(L.band)}" hidden/>${cols}<line class="cb-chart__base" x1="${L.left}" x2="${f(right)}" y1="${base}" y2="${base}"/>${xAxis}</svg>`;
}

export function tipHtml(stack: Stack, i: number, gran: Granularity): string {
	const b = stack.buckets[i]!;
	const rows =
		stack.keys.length > 1
			? `<ul class="cb-chart__tip-rows">${stack.keys
					.map(
						(k) =>
							`<li data-level="${esc(k)}"><span class="cb-legend__swatch" aria-hidden="true"></span>${esc(k)}<span>${esc((b.values[k] ?? 0).toLocaleString('en-US'))}</span></li>`,
					)
					.join('')}</ul>`
			: '';
	return `<span class="cb-chart__tip-when">${esc(bucketLabel(b.t, gran, true))}</span><strong>${esc(b.total.toLocaleString('en-US'))}</strong>${rows}`;
}

// Drawn from rows the binder already holds; a resize redraws at the new
// width, and the module itself is only fetched once there is something to draw.
export function mountColumns(host: HTMLElement, stack: Stack, gran: Granularity, label: string): () => void {
	let L: ColumnLayout;
	let width = 0;
	let at = -1;

	const show = (i: number) => {
		const svg = host.querySelector('svg');
		const tip = host.querySelector<HTMLElement>('.cb-chart__tip');
		if (!svg || !tip) return;
		const hi = svg.querySelector<SVGRectElement>('.cb-chart__hi')!;
		at = i;
		if (i < 0) {
			hi.setAttribute('hidden', '');
			tip.hidden = true;
			return;
		}
		const x = L.x(i);
		hi.setAttribute('x', String(x - L.band / 2));
		hi.removeAttribute('hidden');
		tip.innerHTML = tipHtml(stack, i, gran);
		tip.hidden = false;
		const tw = tip.offsetWidth;
		const top = L.y(stack.buckets[i]!.total);
		const ty = top - tip.offsetHeight - 10 >= 0 ? top - tip.offsetHeight - 10 : 4;
		tip.style.transform = `translate(${Math.min(Math.max(0, x - tw / 2), Math.max(0, width - tw))}px, ${ty}px)`;
	};

	const pick = (px: number) =>
		Math.min(stack.buckets.length - 1, Math.max(0, Math.floor((px - L.left) / L.band)));

	const draw = () => {
		const w = Math.round(host.clientWidth);
		if (!w || w === width) return;
		width = w;
		L = columnLayout(stack, w);
		host.innerHTML = `<div class="cb-chart__plot">${columnsSvg(stack, L, gran, label)}<div class="cb-chart__tip" hidden></div></div>`;
		const svg = host.querySelector('svg')!;
		svg.setAttribute('tabindex', '0');
		svg.addEventListener('pointermove', (e) => show(pick(e.offsetX)));
		svg.addEventListener('pointerleave', () => show(-1));
		svg.addEventListener('blur', () => show(-1));
		svg.addEventListener('keydown', (e) => {
			const last = stack.buckets.length - 1;
			if (e.key === 'Home' || e.key === 'End') {
				e.preventDefault();
				return show(e.key === 'Home' ? 0 : last);
			}
			const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
			if (!step) return;
			e.preventDefault();
			show(Math.min(last, Math.max(0, (at < 0 ? last + 1 : at) + step)));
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
