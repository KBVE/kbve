import { DASH, ago, duration, resultText, type Tile } from './workflowsView';
import { esc } from './html';

export type StepKind = 'windmill' | 'edge' | 'firecracker';

export interface EngineInput {
	type: 'string' | 'number' | 'boolean' | 'json';
	default?: unknown;
	description?: string;
}

export interface EngineStep {
	id: string;
	after: string[];
	when?: string;
	timeout_ms: number;
	retries: number;
	action: Partial<Record<StepKind, Record<string, unknown>>>;
}

export interface EngineDef {
	slug: string;
	title: string;
	description?: string;
	trigger: { manual: boolean; cron?: string; webhook: boolean };
	input: Record<string, EngineInput>;
	steps: EngineStep[];
}

export type RunStatus = 'queued' | 'running' | 'succeeded' | 'failed' | 'canceled';
export type StepStatus =
	| 'pending'
	| 'running'
	| 'succeeded'
	| 'failed'
	| 'skipped'
	| 'blocked'
	| 'canceled';

export interface EngineRun {
	id: string;
	slug: string;
	status: RunStatus;
	error?: string | null;
	trigger: 'manual' | 'cron' | 'webhook';
	input?: Record<string, unknown>;
	definition?: EngineDef;
	created_at: string;
	started_at?: string | null;
	finished_at?: string | null;
}

export interface StepRun {
	step_id: string;
	status: StepStatus;
	attempt: number;
	output?: unknown;
	error?: string | null;
	started_at?: string | null;
	finished_at?: string | null;
}

export interface RunDetail extends EngineRun {
	steps: StepRun[];
}

export const finished = (s: RunStatus) =>
	s === 'succeeded' || s === 'failed' || s === 'canceled';

const TONE: Record<RunStatus | StepStatus, string> = {
	queued: 'muted',
	pending: 'muted',
	running: 'warn',
	succeeded: 'ok',
	failed: 'crit',
	skipped: 'muted',
	blocked: 'muted',
	canceled: 'muted',
};

export const stepKind = (s: EngineStep): StepKind =>
	(Object.keys(s.action)[0] as StepKind | undefined) ?? 'edge';

export function stepTarget(s: EngineStep): string {
	const a = s.action[stepKind(s)] ?? {};
	return String(a.path ?? a.function ?? a.rootfs ?? '');
}

const span = (a?: string | null, b?: string | null): number | undefined => {
	if (!a || !b) return undefined;
	const ms = new Date(b).getTime() - new Date(a).getTime();
	return Number.isFinite(ms) && ms >= 0 ? ms : undefined;
};

function fieldHtml(slug: string, name: string, f: EngineInput, busy: boolean): string {
	const id = `wfe-${slug}-${name}`;
	const dis = busy ? ' disabled' : '';
	const hint = f.description ? ` title="${esc(f.description)}"` : '';
	if (f.type === 'boolean') {
		return `<label class="wfe-field wfe-field--check"${hint}><input type="checkbox" name="${esc(name)}" value="true"${f.default === true ? ' checked' : ''}${dis} /> ${esc(name)}</label>`;
	}
	const ph = f.default == null ? '' : typeof f.default === 'string' ? f.default : JSON.stringify(f.default);
	return `<label class="wfe-field" for="${esc(id)}"${hint}><span class="wfe-field__name">${esc(name)}</span><input class="wf-run__arg" id="${esc(id)}" name="${esc(name)}" type="${f.type === 'number' ? 'number' : 'text'}" placeholder="${esc(ph)}" autocomplete="off"${f.default == null ? ' required' : ''}${dis} /></label>`;
}

export type StartState =
	| { state: 'idle' }
	| { state: 'starting' }
	| { state: 'err'; error: string };

export function defCardHtml(d: EngineDef, start: StartState, live: boolean): string {
	const busy = start.state === 'starting';
	const chips = d.steps
		.map(
			(s) =>
				`<li class="wfe-chip" data-kind="${stepKind(s)}" title="${esc(`${stepKind(s)} · ${stepTarget(s)}`)}"><span class="wfe-chip__kind">${stepKind(s)}</span><code>${esc(s.id)}</code></li>`,
		)
		.join('');
	const triggers = [
		d.trigger.cron ? `<span class="wfe-badge" title="UTC">cron ${esc(d.trigger.cron)}</span>` : '',
		d.trigger.webhook ? '<span class="wfe-badge">webhook</span>' : '',
	].join('');
	const fields = Object.entries(d.input)
		.map(([name, f]) => fieldHtml(d.slug, name, f, busy))
		.join('');
	const form = d.trigger.manual
		? `<form class="wfe-start" data-wfe-start>${fields}<button type="submit" class="wf-btn"${busy || !live ? ' disabled' : ''}>${busy ? 'Starting' : 'Run'}</button></form>`
		: '<p class="wf-note gf__muted">Started by its trigger only.</p>';
	const err = start.state === 'err' ? `<pre class="wf-out" data-tone="crit">${esc(start.error)}</pre>` : '';
	return `<li class="wf-script wfe-def" data-wfe-def="${esc(d.slug)}"><div class="wf-script__head"><a class="wfe-def__title" href="/workflowdb/${esc(d.slug)}/">${esc(d.title)}</a>${triggers}</div><p class="wf-script__summary">${esc(d.description ?? '')}</p><ol class="wfe-chips">${chips}</ol>${form}${err}</li>`;
}

function stepRowHtml(s: StepRun, def: EngineStep | undefined, now: number): string {
	const kind = def ? stepKind(def) : '';
	const took = span(s.started_at, s.finished_at ?? (s.status === 'running' ? new Date(now).toISOString() : null));
	const tries = s.attempt > 1 ? `<span class="wf-row__meta">try ${s.attempt}</span>` : '';
	const body =
		s.error != null && s.error !== ''
			? `<pre class="wf-out" data-tone="crit">${esc(s.error)}</pre>`
			: s.output != null
				? `<pre class="wf-out" data-tone="ok">${esc(resultText(s.output))}</pre>`
				: '';
	return `<li class="wf-row wf-row--stack" data-tone="${TONE[s.status]}"><div class="wf-row__line"><span class="st-dot"></span><code class="wf-row__main">${esc(s.step_id)}</code><span class="wf-row__meta">${esc(kind)}${def ? ` · ${esc(stepTarget(def))}` : ''}</span><span class="wf-row__meta">${s.status}</span>${tries}<span class="wf-row__meta">${duration(took)}</span></div>${body}</li>`;
}

export function runRowHtml(
	r: EngineRun,
	now: number,
	open: RunDetail | 'loading' | null,
	canCancel: boolean,
	refused: string | null = null,
): string {
	const took = span(r.started_at ?? r.created_at, r.finished_at ?? (finished(r.status) ? null : new Date(now).toISOString()));
	const cancel =
		canCancel && !finished(r.status)
			? '<button type="button" class="wf-btn wf-btn--ghost" data-wfe-cancel>Cancel</button>'
			: '';
	let detail = '';
	if (open === 'loading') detail = '<pre class="wf-out" data-tone="muted">Loading…</pre>';
	else if (open) {
		const defs = new Map((open.definition?.steps ?? []).map((s) => [s.id, s]));
		const order = (open.definition?.steps ?? []).map((s) => s.id);
		const steps = [...open.steps].sort(
			(a, b) => order.indexOf(a.step_id) - order.indexOf(b.step_id),
		);
		detail = `${open.error ? `<p class="wfe-err">${esc(open.error)}</p>` : ''}<ul class="wfe-steps">${steps
			.map((s) => stepRowHtml(s, defs.get(s.step_id), now))
			.join('')}</ul>`;
	}
	return `<li class="wf-row wf-row--stack" data-tone="${TONE[r.status]}" data-wfe-run="${esc(r.id)}"><div class="wf-row__line"><span class="st-dot"></span><code class="wf-row__main">${esc(r.slug)}</code><span class="wf-row__meta">${r.status}</span><span class="wf-row__meta">${r.trigger}</span><span class="wf-row__meta">${duration(took)}</span><span class="wf-row__meta">${ago(r.created_at, now)}</span>${cancel}<button type="button" class="wf-btn wf-btn--ghost" data-wfe-open>${open ? 'Hide' : 'Steps'}</button></div>${refused ? `<p class="wfe-err" role="alert">${esc(refused)}</p>` : ''}${detail}</li>`;
}

/** A form's values typed by the definition; blanks are left to defaults. */
export function readInput(d: EngineDef, form: FormData): Record<string, unknown> {
	const out: Record<string, unknown> = {};
	for (const [name, f] of Object.entries(d.input)) {
		if (f.type === 'boolean') {
			out[name] = form.get(name) === 'true';
			continue;
		}
		const v = String(form.get(name) ?? '').trim();
		if (v !== '') out[name] = v;
	}
	return out;
}

export const runtimeNote = (rt: Record<string, boolean> | null): string =>
	rt == null
		? DASH
		: Object.entries(rt)
				.map(([k, ok]) => `${k} ${ok ? '✓' : '✕'}`)
				.join(' · ');

export function runsTile(runs: readonly EngineRun[] | null, now: number): Tile {
	if (runs == null) return { value: DASH, sub: DASH, tone: 'muted' };
	if (runs.length === 0) return { value: '0', sub: 'None in the last 30 days', tone: 'muted' };
	const live = runs.filter((r) => !finished(r.status)).length;
	const failed = runs.filter((r) => r.status === 'failed').length;
	const parts = [
		live ? `${live} running` : '',
		failed ? `${failed} failed` : '',
		`last ${ago(runs[0].created_at, now)}`,
	].filter(Boolean);
	return {
		value: String(runs.length),
		sub: parts.join(' · '),
		tone: failed ? 'crit' : live ? 'warn' : 'ok',
	};
}

export function runtimesTile(rt: Record<string, boolean> | null): Tile {
	if (rt == null) return { value: DASH, sub: DASH, tone: 'muted' };
	const all = Object.values(rt);
	const up = all.filter(Boolean).length;
	return {
		value: `${up}/${all.length} up`,
		sub: runtimeNote(rt),
		tone: up === all.length ? 'ok' : up === 0 ? 'crit' : 'warn',
	};
}
