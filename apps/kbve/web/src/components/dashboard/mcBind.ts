import { McPlayerListSchema } from '@kbve/proto/mc_players-schema';
import { $auth } from '@kbve/droid/state/auth';
import { initSupa } from '@/lib/supa';
import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import { setRows, finder, setText } from './binder';
import { sessionToken } from './sessionFetch';
import {
	ACTIONS,
	aside,
	appendLog,
	buildRequest,
	logHtml,
	mapPlayerList,
	readResult,
	serverHtml,
	stats,
	type Action,
	type LogEntry,
	type RawMcPlayerList,
	type StatKey,
} from './mcView';

type View = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';

const TIMEOUT_MS = 10_000;
const POLL_MS = 15_000;
// axum-kbve serves the player list on kbve.com itself, not behind the
// dashboard proxy, and answers without a session.
const PLAYERS_URL = '/api/v1/mc/players';
const STAT_KEYS: StatKey[] = ['players', 'slots', 'up', 'age'];

export interface McDeps {
	token: () => Promise<string | null>;
	fetch: typeof fetch;
	now: () => number;
}

const liveDeps: McDeps = {
	token: sessionToken,
	fetch: (...a) => fetch(...a),
	now: () => Date.now(),
};

export function bindMc(root: HTMLElement, deps: McDeps = liveDeps, boot: () => Promise<void> = initSupa): () => void {
	const $ = finder(root);

	let view: View = 'loading';
	let uid: string | null = null;
	let raw: RawMcPlayerList | null = null;
	let at = 0;
	let busy = false;
	let error: string | null = null;
	let action: Action = 'broadcast';
	let running = false;
	let log: LogEntry[] = [];
	let disposed = false;

	const setView = (v: View) => {
		view = v;
		if (v === 'unauthenticated' || v === 'forbidden') document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['mcView'] = v;
	};

	const paintConsole = () => {
		for (const b of root.querySelectorAll<HTMLButtonElement>('[data-mc-action]'))
			b.setAttribute('aria-pressed', String(b.dataset['mcAction'] === action));
		for (const f of root.querySelectorAll<HTMLElement>('[data-mc-for]')) f.hidden = f.dataset['mcFor'] !== action;
		setText($('[data-mc-hint]'), ACTIONS.find((a) => a.id === action)?.hint ?? '');
		const run = $<HTMLButtonElement>('[data-mc-run]');
		if (run) {
			run.disabled = running;
			setText(run, running ? 'Running…' : 'Run');
		}
		const list = $('[data-mc-log]');
		if (list) setRows(list, log.map(logHtml).join(''));
		const empty = $<HTMLElement>('[data-mc-log-empty]');
		if (empty) empty.hidden = log.length > 0;
		const clear = $<HTMLButtonElement>('[data-mc-clear]');
		if (clear) clear.hidden = !log.length;
	};

	const paint = () => {
		const updated = $<HTMLElement>('[data-mc-updated]');
		if (updated) setText(updated, raw ? `Checked ${new Date(at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}` : error ? 'Check failed' : '…');
		const btn = $<HTMLButtonElement>('[data-mc-refresh]');
		if (btn) {
			btn.disabled = view !== 'ready' || busy;
			setText(btn, busy ? 'Checking…' : 'Refresh');
		}
		const failed = $<HTMLElement>('[data-mc-error]');
		if (failed) {
			failed.hidden = !error;
			setText($('[data-mc-error-text]'), error ? (raw ? `Showing the last answer; this check failed (${error}).` : `The player list is unavailable (${error}).`) : '');
		}
		paintConsole();
		if (!raw) return;

		const a = aside(raw);
		const pill = $<HTMLElement>('[data-mc-status]');
		if (pill) {
			pill.dataset['tone'] = a.tone;
			setText(pill, a.label);
		}
		setText($('[data-mc-aside-title]'), a.title);
		setText($('[data-mc-aside-text]'), a.text);

		const s = stats(raw, deps.now() / 1000);
		for (const k of STAT_KEYS) {
			const el = $<HTMLElement>(`[data-mc-stat="${k}"]`);
			if (el) {
				setText(el, s[k].value);
				if (s[k].tone) el.dataset['tone'] = s[k].tone;
				else delete el.dataset['tone'];
			}
			setText($(`[data-mc-stat-note="${k}"]`), s[k].note);
		}

		const list = $('[data-mc-servers]');
		const servers = mapPlayerList(raw);
		if (list) {
			list.removeAttribute('data-sk');
			setRows(list, servers.map(serverHtml).join(''));
		}
		const empty = $<HTMLElement>('[data-mc-servers-empty]');
		if (empty) empty.hidden = servers.length > 0;
	};

	const loadPlayers = async () => {
		if (busy || disposed) return;
		busy = true;
		paint();
		try {
			const res = await deps.fetch(PLAYERS_URL, { signal: AbortSignal.timeout(TIMEOUT_MS) });
			if (res.status === 503) throw new Error('RCON is not configured on the API');
			if (!res.ok) throw new Error(`HTTP ${res.status}`);
			const body = McPlayerListSchema.parse(await res.json());
			if (disposed) return;
			raw = body;
			at = deps.now();
			error = null;
		} catch (e) {
			error = e instanceof Error ? e.message : 'failed';
		} finally {
			busy = false;
			if (!disposed) paint();
		}
	};

	// The player list is public, so the staff check is its own call: the edge
	// proxy's health route takes the same dashboard permission the page does.
	const checkStaff = async (id: string) => {
		const token = await deps.token();
		if (disposed || uid !== id) return;
		if (!token) {
			setView('ready');
			await loadPlayers();
			if (disposed || uid !== id) return;
			error = 'could not read your session';
			return paint();
		}
		try {
			const res = await deps.fetch(`${DASH_PROXY_BASE}/dashboard/edge/proxy/health`, {
				headers: { Authorization: `Bearer ${token}` },
				signal: AbortSignal.timeout(TIMEOUT_MS),
			});
			if (disposed || uid !== id) return;
			if (res.status === 403) {
				raw = null;
				setView('forbidden');
				return paint();
			}
		} catch {
			/* an unreachable proxy still leaves the public list worth showing */
		}
		setView('ready');
		paint();
		void loadPlayers();
	};

	const run = async () => {
		if (running || view !== 'ready') return;
		const form = $<HTMLFormElement>('[data-mc-console]');
		if (!form) return;
		const data = new FormData(form);
		const server = String(data.get('server') ?? '');
		const built = buildRequest(action, server, {
			message: String(data.get('message') ?? ''),
			player: String(data.get('player') ?? ''),
			target: String(data.get('target') ?? ''),
		});
		const note = $<HTMLElement>('[data-mc-form-error]');
		if (!built.ok) {
			if (note) {
				note.hidden = false;
				setText(note, built.error);
			}
			return;
		}
		if (note) note.hidden = true;
		running = true;
		paintConsole();
		const started = deps.now();
		let result: { ok: boolean; output: string };
		try {
			const token = await deps.token();
			if (!token) throw new Error('Could not read your session.');
			const res = await deps.fetch(`${DASH_PROXY_BASE}/dashboard/edge/proxy/mc`, {
				method: 'POST',
				headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
				body: JSON.stringify(built.body),
				signal: AbortSignal.timeout(TIMEOUT_MS),
			});
			const body = await res.json().catch(() => null);
			result = readResult(res.status, body);
		} catch (e) {
			result = { ok: false, output: e instanceof Error ? e.message : 'Request failed.' };
		}
		if (disposed) return;
		log = appendLog(log, {
			ts: started,
			server,
			summary: built.summary,
			ok: result.ok,
			output: result.output,
			ms: Math.round(deps.now() - started),
		});
		running = false;
		paintConsole();
	};

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			raw = null;
			log = [];
			setView('unauthenticated');
			return paint();
		}
		if (uid === id) return;
		uid = id;
		void checkStaff(id);
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const pick = t.closest<HTMLElement>('[data-mc-action]');
		if (pick) {
			action = pick.dataset['mcAction'] as Action;
			$<HTMLElement>('[data-mc-form-error]')?.setAttribute('hidden', '');
			return paintConsole();
		}
		if (t.closest('[data-mc-refresh]') || t.closest('[data-mc-retry]')) return void loadPlayers();
		if (t.closest('[data-mc-clear]')) {
			log = [];
			paintConsole();
		}
	};
	// Only an explicit submit runs a command; nothing on the page calls run()
	// on its own.
	const onSubmit = (e: SubmitEvent) => {
		if (!(e.target as Element).matches('[data-mc-console]')) return;
		e.preventDefault();
		void run();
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
		if (document.visibilityState === 'visible' && view === 'ready') void loadPlayers();
	}, POLL_MS);

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		root.removeEventListener('submit', onSubmit);
		off?.();
		window.clearInterval(timer);
	};
}
