import { esc } from './html';
export const DASH = '—';

export interface WindmillScript {
	path: string;
	summary?: string;
	description?: string;
	language?: string;
}

export interface WindmillJob {
	id: string;
	script_path?: string;
	job_kind?: string;
	type?: string;
	success?: boolean;
	running?: boolean;
	canceled?: boolean;
	created_at?: string;
	started_at?: string;
	duration_ms?: number;
	created_by?: string;
}

export interface EdgeFunction {
	name: string;
	label?: string;
	description?: string;
}

export interface FcVm {
	vm_id: string;
	status: string;
	rootfs: string;
	vcpu_count: number;
	mem_size_mib: number;
	created_at: string;
}

export interface FcEndpoint {
	name: string;
	rootfs: string;
	status: string;
	uptime_secs: number;
	vcpu_count: number;
	mem_size_mib: number;
}

export type RunState =
	| { state: 'idle' }
	| { state: 'running' }
	| { state: 'ok'; result: unknown }
	| { state: 'err'; error: string };

// The proxy lets any staff viewer run f/web/*; everything else needs
// DASHBOARD_MANAGE, which it checks on the run itself.
export const OPEN_PREFIX = 'f/web/';
export const isOpen = (path: string) => path.startsWith(OPEN_PREFIX);

export const folderOf = (path: string): string => {
	const parts = path.split('/');
	return parts[0] === 'f' && parts.length > 2 ? parts[1] : 'other';
};

/** Scripts by folder, f/web first since every viewer can run it. */
export function groupScripts(
	scripts: readonly WindmillScript[],
): [string, WindmillScript[]][] {
	const groups = new Map<string, WindmillScript[]>();
	for (const s of scripts) {
		const key = folderOf(s.path);
		groups.set(key, [...(groups.get(key) ?? []), s]);
	}
	return [...groups.entries()]
		.map(([k, v]): [string, WindmillScript[]] => [
			k,
			[...v].sort((a, b) => a.path.localeCompare(b.path)),
		])
		.sort(([a], [b]) => (a === 'web' ? -1 : b === 'web' ? 1 : a.localeCompare(b)));
}

export type JobState = 'canceled' | 'running' | 'success' | 'failure';

export function jobState(j: WindmillJob): JobState {
	if (j.canceled) return 'canceled';
	if (j.running || j.type === 'QueuedJob') return 'running';
	return j.success ? 'success' : 'failure';
}

const JOB_TONE: Record<JobState, string> = {
	canceled: 'muted',
	running: 'warn',
	success: 'ok',
	failure: 'crit',
};

export function ago(iso: string | undefined, now: number): string {
	if (!iso) return DASH;
	const delta = now - new Date(iso).getTime();
	if (!Number.isFinite(delta)) return DASH;
	const mins = Math.round(delta / 60_000);
	if (mins < 1) return 'just now';
	if (mins < 60) return `${mins}m ago`;
	const hours = Math.round(mins / 60);
	if (hours < 48) return `${hours}h ago`;
	return `${Math.round(hours / 24)}d ago`;
}

export function duration(ms: number | undefined): string {
	if (ms == null) return DASH;
	if (ms < 1000) return `${ms} ms`;
	if (ms < 120_000) return `${(ms / 1000).toFixed(1)} s`;
	return `${Math.round(ms / 60_000)} min`;
}

export function uptime(secs: number): string {
	if (secs < 60) return `${secs} s`;
	if (secs < 3600) return `${Math.floor(secs / 60)} min`;
	if (secs < 172_800) return `${Math.floor(secs / 3600)} h`;
	return `${Math.floor(secs / 86_400)} d`;
}

/** A run's result as text: a string as itself, poem lines joined, else JSON. */
export function resultText(result: unknown): string {
	if (typeof result === 'string') return result;
	if (result && typeof result === 'object') {
		const r = result as Record<string, unknown>;
		if (Array.isArray(r.lines)) {
			const head = [r.title, r.author].filter(Boolean).join(' — ');
			return [head, '', ...(r.lines as string[])].join('\n').trim();
		}
		if (typeof r.text === 'string' && Object.keys(r).length <= 3) return r.text;
	}
	return JSON.stringify(result, null, 2);
}

function runOutput(run: RunState): string {
	switch (run.state) {
		case 'idle':
			return '';
		case 'running':
			return '<pre class="wf-out" data-tone="muted">Running…</pre>';
		case 'ok':
			return `<pre class="wf-out" data-tone="ok">${esc(resultText(run.result))}</pre>`;
		case 'err':
			return `<pre class="wf-out" data-tone="crit">${esc(run.error)}</pre>`;
	}
}

export function scriptCardHtml(s: WindmillScript, run: RunState): string {
	const open = isOpen(s.path);
	const busy = run.state === 'running';
	const cut = s.path.lastIndexOf('/') + 1;
	return `<li class="wf-script" data-wf-script="${esc(s.path)}" data-open="${open}"><div class="wf-script__line"><div class="wf-script__id"><code class="wf-script__path" title="${esc(s.path)}"><span class="wf-script__dir">${esc(s.path.slice(0, cut))}</span>${esc(s.path.slice(cut))}</code>${open ? '' : '<span class="wf-lock" title="Running this needs DASHBOARD_MANAGE">manage</span>'}</div><p class="wf-script__summary">${esc(s.summary || s.description || '')}</p><form class="wf-run" data-wf-run><input class="wf-run__arg" name="arg" type="text" placeholder="Argument (optional)" autocomplete="off" aria-label="Argument for ${esc(s.path)}"${busy ? ' disabled' : ''} /><button type="submit" class="wf-btn"${busy ? ' disabled' : ''}>${busy ? 'Running' : 'Run'}</button></form></div>${runOutput(run)}</li>`;
}

export function scriptGroupsHtml(
	scripts: readonly WindmillScript[],
	runs: ReadonlyMap<string, RunState>,
): string {
	return groupScripts(scripts)
		.map(
			([folder, list]) =>
				`<li class="wf-group"><h3 class="wf-group__title">${esc(folder)} <span class="wf-group__count">${list.length}</span></h3><ul class="wf-scripts">${list
					.map((s) => scriptCardHtml(s, runs.get(s.path) ?? { state: 'idle' }))
					.join('')}</ul></li>`,
		)
		.join('');
}

export function jobRowHtml(j: WindmillJob, now: number): string {
	const state = jobState(j);
	const by = j.created_by ? ` title="by ${esc(j.created_by)}"` : '';
	return `<li class="wf-row" data-tone="${JOB_TONE[state]}"${by}><span class="st-dot" aria-label="${state}"></span><code class="wf-row__main">${esc(j.script_path || j.job_kind || j.id)}</code><span class="wf-row__meta" data-state="${state}">${state}</span><span class="wf-row__meta">${duration(j.duration_ms)}</span><span class="wf-row__meta wf-row__when">${ago(j.started_at ?? j.created_at, now)}</span></li>`;
}

export function edgeRowHtml(f: EdgeFunction): string {
	const label = f.label || f.name;
	const slug = label.toLowerCase() === f.name.toLowerCase() ? '' : ` <code class="wf-row__slug">${esc(f.name)}</code>`;
	return `<li class="wf-row wf-row--stack" data-tone="muted"><div class="wf-row__line"><span class="st-dot"></span><span class="wf-row__main"><span class="wf-row__name">${esc(label)}</span>${slug}</span></div>${f.description ? `<span class="wf-row__desc">${esc(f.description)}</span>` : ''}</li>`;
}

export interface Tile {
	value: string;
	sub: string;
	tone: 'ok' | 'warn' | 'crit' | 'muted';
}

/** The headline of the Windmill panel: how many of the recent jobs succeeded. */
export function jobsTile(jobs: readonly WindmillJob[] | null, now: number): Tile {
	if (jobs == null) return { value: DASH, sub: DASH, tone: 'muted' };
	const done = jobs.filter((j) => {
		const s = jobState(j);
		return s === 'success' || s === 'failure';
	});
	if (done.length === 0) return { value: DASH, sub: 'No finished jobs', tone: 'muted' };
	const failed = done.filter((j) => jobState(j) === 'failure');
	const pct = Math.round(((done.length - failed.length) / done.length) * 100);
	const last = failed[0];
	return {
		value: `${pct}%`,
		sub: last
			? `last failure ${ago(last.started_at ?? last.created_at, now)}`
			: `of the last ${done.length}`,
		tone: pct === 100 ? 'ok' : pct >= 80 ? 'warn' : 'crit',
	};
}

const VM_TONE: Record<string, string> = {
	creating: 'warn',
	running: 'warn',
	completed: 'ok',
	failed: 'crit',
	timeout: 'crit',
	destroyed: 'muted',
};

export function vmRowHtml(v: FcVm, now: number): string {
	return `<li class="wf-row" data-tone="${VM_TONE[v.status] ?? 'muted'}"><span class="st-dot"></span><code class="wf-row__main">${esc(v.vm_id)}</code><span class="wf-row__meta">${esc(v.status)}</span><span class="wf-row__meta">${esc(v.rootfs)}</span><span class="wf-row__meta">${v.vcpu_count} vCPU · ${v.mem_size_mib} MiB</span><span class="wf-row__meta">${ago(v.created_at, now)}</span></li>`;
}

export function endpointRowHtml(e: FcEndpoint, logs: string | null): string {
	const tone = e.status === 'running' ? 'ok' : e.status === 'failed' ? 'crit' : 'muted';
	return `<li class="wf-row wf-row--stack" data-tone="${tone}" data-wf-endpoint="${esc(e.name)}"><div class="wf-row__line"><span class="st-dot"></span><code class="wf-row__main">${esc(e.name)}</code><span class="wf-row__meta">${esc(e.status)}</span><span class="wf-row__meta">${esc(e.rootfs)}</span><span class="wf-row__meta">up ${uptime(e.uptime_secs)}</span><button type="button" class="wf-btn wf-btn--ghost" data-wf-logs>${logs == null ? 'Logs' : 'Hide logs'}</button></div>${logs == null ? '' : `<pre class="wf-out" data-tone="muted">${esc(logs || '(no output yet)')}</pre>`}</li>`;
}
