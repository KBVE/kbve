import {
	baseline,
	colorForLanguage,
	type HistoryPoint,
	type ReportView,
} from './reportView';
import { esc } from './html';

export type ReportSlot =
	| 'stamp'
	| 'lede'
	| 'stat-projects'
	| 'stat-tasks'
	| 'stat-code'
	| 'stat-files'
	| 'trend'
	| 'languages'
	| 'projects'
	| 'toolchain';

const n = (v: number) => v.toLocaleString('en-US');
const day = (iso: string) => (iso ? iso.slice(0, 10) : '—');

function delta(now: number, then: number | undefined): string {
	if (then === undefined) return '';
	const d = now - then;
	const tone = d > 0 ? 'up' : d < 0 ? 'down' : 'flat';
	const sign = d > 0 ? '+' : d < 0 ? '−' : '±';
	return `<span class="rp-delta" data-tone="${tone}">${sign}${n(Math.abs(d))}</span>`;
}

function stats(v: ReportView) {
	const b = baseline(v.history);
	const cell = (value: number, label: string, then: number | undefined) =>
		`<span class="bento-stat__value">${n(value)}</span><span class="bento-stat__label">${esc(label)} ${delta(value, then)}</span>`;
	return {
		'stat-projects': cell(v.projects, 'Projects', b?.projects),
		'stat-tasks': cell(v.tasks, 'Tasks', b?.tasks),
		'stat-code': cell(v.totals.code, 'Lines of code', b?.code),
		'stat-files': cell(v.totals.files, 'Files', b?.files),
	};
}

function trend(history: HistoryPoint[]): string {
	if (history.length < 2)
		return `<p class="rp-muted">The trend starts once the graph has rebuilt more than once.</p>`;
	const W = 600;
	const H = 120;
	const codes = history.map((h) => h.code);
	const lo = Math.min(...codes);
	const hi = Math.max(...codes);
	const span = hi - lo || 1;
	const pts = history
		.map((h, i) => {
			const x = (i / (history.length - 1)) * W;
			const y = H - 8 - ((h.code - lo) / span) * (H - 16);
			return `${x.toFixed(1)},${y.toFixed(1)}`;
		})
		.join(' ');
	const first = history[0];
	const last = history[history.length - 1];
	return `<figure class="rp-trend"><svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none" role="img" aria-label="Lines of code from ${esc(day(first.date))} to ${esc(day(last.date))}: ${n(first.code)} to ${n(last.code)}"><polyline points="${pts}" /></svg><figcaption><span>${esc(day(first.date))} · ${n(first.code)}</span><span>${esc(day(last.date))} · ${n(last.code)}</span></figcaption></figure>`;
}

function languages(v: ReportView): string {
	const top = v.languages.slice(0, 15);
	if (!top.length) return `<p class="rp-muted">No line counts in this report.</p>`;
	const max = top[0].code || 1;
	return `<ol class="rp-bars">${top
		.map(
			(l) =>
				`<li class="rp-bar" title="${esc(l.language)}: ${n(l.code)} lines in ${n(l.files)} files"><span class="rp-bar__label">${esc(l.language)}</span><span class="rp-bar__track"><span class="rp-bar__fill" style="width:${((l.code / max) * 100).toFixed(2)}%;background:${esc(colorForLanguage(l.language))}"></span></span><span class="rp-bar__value">${n(l.code)}</span></li>`,
		)
		.join('')}</ol>`;
}

function projects(v: ReportView): string {
	if (!v.byProject.length) return `<p class="rp-muted">No per-project counts in this report.</p>`;
	const rows = v.byProject
		.map(
			(p) =>
				`<tr><th scope="row"><span class="rp-name">${esc(p.id)}</span><span class="rp-root">${esc(p.root)}</span></th><td>${p.language ? esc(p.language) : '<span class="rp-muted">—</span>'}</td><td class="rp-num">${n(p.files)}</td><td class="rp-num">${n(p.code)}</td></tr>`,
		)
		.join('');
	return `<div class="rp-table-wrap"><table class="rp-table"><thead><tr><th scope="col">Project</th><th scope="col">Mostly</th><th scope="col" class="rp-num">Files</th><th scope="col" class="rp-num">Code</th></tr></thead><tbody>${rows}</tbody></table></div>`;
}

function toolchain(v: ReportView): string {
	const chips = (items: [string, string][]) =>
		items
			.map(
				([k, val]) =>
					`<li class="rp-chip"><span>${esc(k)}</span><strong>${esc(val)}</strong></li>`,
			)
			.join('');
	return `<h3 class="rp-h3">Pinned toolchain</h3><ul class="rp-chips">${chips(v.toolchain.map((t) => [t.name, t.version]))}</ul><h3 class="rp-h3">Projects by language</h3><ul class="rp-chips">${chips(v.byLanguage.map(([k, c]) => [k, String(c)]))}</ul>`;
}

export function renderReport(v: ReportView): Record<ReportSlot, string> {
	const commit = v.commit
		? ` · <a href="https://github.com/KBVE/kbve/commit/${esc(v.commit)}">${esc(v.commit.slice(0, 8))}</a>`
		: '';
	return {
		stamp: `rebuilt daily with the graph · generated ${esc(day(v.generatedAt))}${commit}`,
		lede: `<strong>${n(v.projects)}</strong> moon projects and <strong>${n(v.tasks)}</strong> tasks over <strong>${n(v.totals.code)}</strong> lines of code.`,
		...stats(v),
		trend: trend(v.history),
		languages: languages(v),
		projects: projects(v),
		toolchain: toolchain(v),
	};
}
