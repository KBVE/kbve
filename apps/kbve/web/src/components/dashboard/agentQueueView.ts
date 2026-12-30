import { esc } from './html';

export interface Task {
	id: number;
	slug: string;
	state: string;
	attempt: number;
	machine?: string | null;
	lease_until?: number | null;
	question?: string | null;
	summary?: string | null;
	updated_at: number;
}

export interface Spend {
	cap: number;
	spent: number;
	held: number;
}

export interface MachineRow {
	name: string;
	tags?: string[];
	status?: string | null;
	seen_at?: number | null;
	revoked?: boolean;
}

export interface NewTask {
	slug: string;
	prompt: string;
	check: string;
	needs: string;
	heavy: boolean;
	trial: boolean;
}

export const ENGINES = ['claude', 'agy', 'codex', 'openrouter'] as const;

const NAME = /^[a-z0-9][a-z0-9-]*$/;
const OPEN = new Set(['queued', 'held', 'lost']);

const TONE: Record<string, string> = { queued: 'info', held: 'ok', done: 'ok', lost: 'warn', failed: 'crit' };

export function counts(tasks: Task[]) {
	return {
		queued: tasks.filter((t) => t.state === 'queued').length,
		held: tasks.filter((t) => t.state === 'held').length,
		asking: tasks.filter((t) => t.question && OPEN.has(t.state)).length,
		lost: tasks.filter((t) => t.state === 'lost').length,
	};
}

export const usd = (micro: number) => `$${(micro / 1_000_000).toFixed(2)}`;

export function ago(secs: number, nowMs: number): string {
	const d = Math.max(0, Math.round(nowMs / 1000 - secs));
	if (d < 60) return 'just now';
	if (d < 3600) return `${Math.floor(d / 60)} min ago`;
	if (d < 86_400) return `${Math.floor(d / 3600)} h ago`;
	return `${Math.floor(d / 86_400)} d ago`;
}

export function tags(text: string): string[] {
	return [...new Set(text.split(/[\s,]+/).filter(Boolean))];
}

/** The request body for `v1/tasks/add`, or why the form cannot be sent. */
export function taskBody(f: NewTask, engine: string): { body: Record<string, unknown> } | { error: string } {
	const slug = f.slug.trim();
	if (!NAME.test(slug) || slug.length > 64) return { error: 'A slug is lowercase letters, digits and dashes, at most 64.' };
	if (!f.prompt.trim()) return { error: 'A task needs a prompt.' };
	const needs = tags(f.needs);
	const bad = needs.find((t) => !NAME.test(t) || t.length > 32);
	if (bad) return { error: `“${bad}” is not a tag: lowercase letters, digits and dashes.` };
	const spec: Record<string, unknown> = { engine, prompt: f.prompt.trim() };
	if (f.check.trim()) spec['check'] = f.check.trim();
	if (f.trial) spec['mr'] = false;
	return { body: { slug, spec: JSON.stringify(spec), needs, heavy: f.heavy } };
}

export function taskRowHtml(t: Task, nowMs: number): string {
	const open = OPEN.has(t.state);
	const meta = [
		t.machine ? `on ${esc(t.machine)}` : '',
		t.attempt > 1 ? `attempt ${t.attempt}` : '',
		ago(t.updated_at, nowMs),
	]
		.filter(Boolean)
		.join(' · ');
	const asking = t.question && open;
	const actions = [
		t.state === 'lost' || t.state === 'failed'
			? `<button type="button" class="bd-btn" data-aq-act="requeue" data-aq-task="${t.id}">Queue again</button>`
			: '',
		open ? `<button type="button" class="bd-btn" data-aq-act="cancel" data-aq-task="${t.id}">Cancel</button>` : '',
	].join('');
	return `<li class="aq-task" data-aq-row="${t.id}"${asking ? ' data-asking' : ''}>
<div class="aq-task__head"><span class="aq-task__slug">${esc(t.slug)}</span><span class="bd-pill" data-tone="${TONE[t.state] ?? 'info'}">${esc(t.state)}</span><span class="aq-task__meta">${meta}</span><span class="aq-task__acts">${actions}</span></div>
${asking ? `<p class="aq-task__q">${esc(t.question)}</p>` : ''}${t.summary ? `<p class="aq-task__sum">${esc(t.summary)}</p>` : ''}${
		open
			? `<form class="aq-say" data-aq-say="${t.id}"><input name="body" maxlength="4000" placeholder="${asking ? 'Answer' : 'Message the worker'}" aria-label="Message for ${esc(t.slug)}" required /><button type="submit" class="bd-btn">Send</button></form>`
			: ''
	}</li>`;
}

/** A runner looks every 5 minutes when idle, so three missed looks is gone. */
export const ONLINE_SECS = 900;

export function machineState(m: MachineRow, nowMs: number): 'revoked' | 'online' | 'offline' | 'never' {
	if (m.revoked) return 'revoked';
	if (!m.seen_at) return 'never';
	return nowMs / 1000 - m.seen_at <= ONLINE_SECS ? 'online' : 'offline';
}

const MACHINE_TONE = { online: 'ok', offline: 'warn', revoked: 'crit', never: 'info' } as const;
const MACHINE_WORD = { online: 'online', offline: 'offline', revoked: 'revoked', never: 'not seen yet' } as const;

export function machineRowHtml(m: MachineRow, nowMs: number): string {
	const state = machineState(m, nowMs);
	const tags = (m.tags ?? []).map((t) => `<span class="aq-tag">${esc(t)}</span>`).join('');
	const seen = m.seen_at ? ago(m.seen_at, nowMs) : '';
	const status = state === 'online' || state === 'offline' ? (m.status ?? '') : '';
	return `<li class="aq-machine" data-aq-machine-row="${esc(m.name)}">
<div class="aq-task__head"><span class="aq-task__slug">${esc(m.name)}</span><span class="bd-pill" data-tone="${MACHINE_TONE[state]}">${MACHINE_WORD[state]}</span>${tags}<span class="aq-task__meta">${seen}</span></div>${
		status ? `<p class="aq-task__sum">${esc(status)}</p>` : ''
	}</li>`;
}
