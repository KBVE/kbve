import { $auth } from '@kbve/droid/state/auth';
import { initSupa, getSupa } from '@/lib/supa';
import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import { clock, finder, placeholder, setRows, setText } from './binder';
import { counts, machineRowHtml, taskBody, taskRowHtml, tags, usd, type MachineRow, type Spend, type Task } from './agentQueueView';

const PROXY = `${DASH_PROXY_BASE}/dashboard/agent/proxy/v1`;
const POLL_MS = 20_000;
const TIMEOUT_MS = 15_000;
const LIMIT = 50;

type View = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';

export class HttpError extends Error {
	constructor(
		public status: number,
		public reason = `HTTP ${status}`,
	) {
		super(reason);
	}
}

export interface QueueDeps {
	token: () => Promise<string | null>;
	call: (token: string, path: string, body?: unknown) => Promise<unknown>;
}

const liveDeps: QueueDeps = {
	token: async () => {
		const res = await Promise.race([
			getSupa().getSession(),
			new Promise<null>((r) => setTimeout(() => r(null), TIMEOUT_MS)),
		]).catch(() => null);
		return (res?.session?.access_token as string | undefined) ?? null;
	},
	call: async (token, path, body) => {
		const res = await fetch(`${PROXY}/${path}`, {
			method: body === undefined ? 'GET' : 'POST',
			headers: { Authorization: `Bearer ${token}`, ...(body === undefined ? {} : { 'Content-Type': 'application/json' }) },
			body: body === undefined ? undefined : JSON.stringify(body),
			signal: AbortSignal.timeout(TIMEOUT_MS),
		});
		const json = await res.json().catch(() => null);
		if (!res.ok) throw new HttpError(res.status, (json as { error?: string } | null)?.error ?? `HTTP ${res.status}`);
		return json;
	},
};

function why(e: unknown): string {
	if (e instanceof HttpError) {
		if (e.status === 401) return 'Session rejected, sign in again';
		if (e.status === 502 || e.status === 503 || e.status === 504) return 'The agent service is not reachable';
		return e.reason;
	}
	return e instanceof Error ? e.message : 'Request failed';
}

export function bindAgentQueue(root: HTMLElement, deps: QueueDeps = liveDeps, boot: () => Promise<void> = initSupa): () => void {
	const $ = finder(root);
	let view: View = 'loading';
	let tasks: Task[] | null = null;
	let spend: Spend | null = null;
	let machines: MachineRow[] | null = null;
	let at = 0;
	let error: string | null = null;
	let busy = false;
	let uid: string | null = null;
	let disposed = false;

	const setView = (v: View) => {
		view = v;
		if (v === 'unauthenticated' || v === 'forbidden') document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['aqView'] = v;
	};

	const note = (sel: string, text: string, failed = false) => {
		const el = $<HTMLElement>(sel);
		if (!el) return;
		el.hidden = !text;
		el.toggleAttribute('data-failed', failed);
		setText(el, text);
	};

	const paint = () => {
		const c = counts(tasks ?? []);
		for (const k of ['queued', 'held', 'asking', 'lost'] as const) setText($(`[data-aq-stat="${k}"]`), tasks ? String(c[k]) : '…');
		setText($('[data-aq-stat="spend"]'), spend ? usd(spend.spent) : '…');
		setText($('[data-aq-stat-note="spend"]'), spend ? `of ${usd(spend.cap)}, ${usd(spend.held)} held` : 'Spent of the cap');
		setText($('[data-aq-updated]'), error ? 'Could not refresh' : at ? `Updated ${clock(at)}` : '…');
		const btn = $<HTMLButtonElement>('[data-aq-refresh]');
		if (btn) btn.disabled = view !== 'ready' || busy;
		note('[data-aq-error]', error ?? '', true);
		const list = $('[data-aq-tasks]');
		const now = Date.now();
		if (list) setRows(list, (tasks ?? []).map((t) => taskRowHtml(t, now)).join(''));
		placeholder(list, $<HTMLElement>('[data-aq-empty]'), !tasks && !error, tasks?.length ?? 0, tasks ? 'Nothing queued yet.' : '');
		const fleet = $('[data-aq-machines]');
		if (fleet) setRows(fleet, (machines ?? []).map((m) => machineRowHtml(m, now)).join(''));
		placeholder(fleet, $<HTMLElement>('[data-aq-machines-empty]'), !machines && !error, machines?.length ?? 0, machines ? 'No machine has a key yet.' : '');
	};

	const call = async (path: string, body?: unknown) => {
		const token = await deps.token();
		if (!token) throw new Error('Could not read your session');
		return deps.call(token, path, body);
	};

	const load = async () => {
		if (busy || !uid || disposed) return;
		busy = true;
		paint();
		try {
			const [list, s, fleet] = await Promise.all([call(`tasks?limit=${LIMIT}`), call('spend'), call('machines')]);
			if (disposed) return;
			tasks = ((list as { tasks?: Task[] })?.tasks ?? []).filter(Boolean);
			spend = s as Spend;
			machines = ((fleet as { machines?: MachineRow[] })?.machines ?? []).filter(Boolean);
			at = Date.now();
			error = null;
		} catch (e) {
			if (disposed) return;
			if (e instanceof HttpError && e.status === 403) {
				tasks = null;
				setView('forbidden');
			} else error = why(e);
		} finally {
			busy = false;
			if (!disposed) paint();
		}
	};

	const act = async (path: string, body: unknown, done?: (out: unknown) => void) => {
		try {
			const out = await call(path, body);
			error = null;
			done?.(out);
		} catch (e) {
			error = why(e);
		}
		await load();
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		if (t.closest('[data-aq-refresh]')) return void load();
		const b = t.closest<HTMLElement>('[data-aq-act]');
		if (!b) return;
		const task = Number(b.dataset['aqTask']);
		if (b.dataset['aqAct'] === 'requeue') void act('tasks/requeue', { task });
		if (b.dataset['aqAct'] === 'cancel' && window.confirm('Cancel this task? Its worker stops at its next check-in.'))
			void act('tasks/cancel', { task, why: 'cancelled from the dashboard' });
	};

	const field = (f: HTMLFormElement, name: string) => (f.elements.namedItem(name) as HTMLInputElement | null)?.value ?? '';
	const checked = (f: HTMLFormElement, name: string) => !!(f.elements.namedItem(name) as HTMLInputElement | null)?.checked;

	const onSubmit = (e: SubmitEvent) => {
		const f = e.target as HTMLFormElement;
		if (f.matches('[data-aq-say]')) {
			e.preventDefault();
			void act('tasks/say', { task: Number(f.dataset['aqSay']), body: field(f, 'body') });
		} else if (f.matches('[data-aq-add]')) {
			e.preventDefault();
			const made = taskBody(
				{ slug: field(f, 'slug'), prompt: field(f, 'prompt'), check: field(f, 'check'), needs: field(f, 'needs'), heavy: checked(f, 'heavy'), trial: checked(f, 'trial') },
				field(f, 'engine') || 'claude',
			);
			if ('error' in made) return note('[data-aq-add-note]', made.error, true);
			void act('tasks/add', made.body, (out) => {
				const id = (out as { id?: number | null })?.id;
				note('[data-aq-add-note]', id ? `Queued as task ${id}.` : 'A task with that slug is already open.', !id);
				if (id) f.reset();
			});
		} else if (f.matches('[data-aq-machine]')) {
			e.preventDefault();
			const name = field(f, 'name').trim();
			void act('machines/add', { name, tags: tags(field(f, 'tags')) }, (out) => {
				const key = (out as { key?: string | null })?.key;
				const shown = $<HTMLElement>('[data-aq-key]');
				if (shown) {
					shown.hidden = !key;
					setText(shown.querySelector('code'), key ?? '');
				}
				note('[data-aq-machine-note]', key ? `Key for ${name}, shown once: put it in .env.machine on that machine.` : 'That name is taken.', !key);
			});
		} else if (f.matches('[data-aq-revoke]')) {
			e.preventDefault();
			const name = field(f, 'name').trim();
			if (!window.confirm(`Revoke ${name}? Its key stops working and what it holds is lost.`)) return;
			void act('machines/revoke', { name }, (out) => {
				const revoked = (out as { revoked?: boolean })?.revoked;
				note('[data-aq-machine-note]', revoked ? `${name} is revoked.` : `No live machine is called ${name}.`, !revoked);
			});
		}
	};

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			tasks = null;
			setView('unauthenticated');
			return paint();
		}
		if (uid === id) return;
		uid = id;
		if (view !== 'forbidden') setView('ready');
		paint();
		void load();
	};

	root.addEventListener('click', onClick);
	root.addEventListener('submit', onSubmit);
	paint();

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	const timer = window.setInterval(() => {
		const typing = root.contains(document.activeElement) && document.activeElement?.matches('input, textarea');
		if (document.visibilityState === 'visible' && view === 'ready' && !typing) void load();
	}, POLL_MS);

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		root.removeEventListener('submit', onSubmit);
		off?.();
		window.clearInterval(timer);
	};
}
