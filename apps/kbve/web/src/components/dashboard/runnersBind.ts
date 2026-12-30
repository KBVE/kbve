import { $auth } from '@kbve/droid/state/auth';
import type { ListRunnersResponse } from '@kbve/proto/ci_registry-schema';
import { initSupa } from '@/lib/supa';
import { clock, finder, placeholder, setRows, setText } from './binder';
import { listRunners } from './runnersService';
import { DASH, TILES, jobRows, runnerRowHtml, tileValues } from './runnersView';
import { RequestError, sessionToken } from './sessionFetch';

type View = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';

export const POLL_MS = 15_000;

export interface RunnersDeps {
	token: () => Promise<string | null>;
	list: (token: string) => Promise<ListRunnersResponse>;
}

export function bindRunners(
	root: HTMLElement,
	deps: RunnersDeps = { token: sessionToken, list: listRunners },
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);
	let view: View = 'loading';
	let uid: string | null = null;
	let data: ListRunnersResponse | null = null;
	let at = 0;
	let error: string | null = null;
	let busy = false;
	let disposed = false;

	const setView = (v: View) => {
		view = v;
		if (v === 'unauthenticated' || v === 'forbidden') document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['rnView'] = v;
	};

	const list = (name: string, html: string, rows: number, none: string) => {
		const el = $(`[data-rn-${name}]`);
		if (el) setRows(el, html);
		placeholder(
			el,
			$<HTMLElement>(`[data-rn-${name}-empty]`),
			!data && !error,
			rows,
			error && !data ? error : none,
		);
	};

	const paint = () => {
		const label = $<HTMLElement>('[data-rn-updated]');
		if (label) {
			label.title = error ?? '';
			label.style.color = error ? 'var(--kbve-status-critical)' : '';
			setText(label, error ? 'Update failed' : data ? `Updated ${clock(at)}` : DASH);
		}
		const btn = $<HTMLButtonElement>('[data-rn-refresh]');
		if (btn) {
			btn.disabled = view !== 'ready' || busy;
			btn.toggleAttribute('data-busy', busy);
		}
		const now = Date.now();
		const tiles = tileValues(data, now);
		for (const t of TILES) {
			const el = $<HTMLElement>(`[data-rn-tile="${t.id}"]`);
			if (!el) continue;
			el.dataset['tone'] = tiles[t.id].tone;
			setText(el.querySelector('[data-v]'), tiles[t.id].value);
		}
		const runners = data?.runners ?? [];
		const running = data?.running ?? [];
		const waiting = data?.waiting ?? [];
		const jobsOn = (id: number) => running.filter((j) => j.runner_id === id).length;
		list('list', runners.map((r) => runnerRowHtml(r, jobsOn(r.id), now)).join(''), runners.length, 'No runners');
		list('running', jobRows(running, runners, now), running.length, 'No jobs running');
		list('waiting', jobRows(waiting, runners, now), waiting.length, 'No jobs waiting');
	};

	const load = async () => {
		if (busy || !uid || disposed) return;
		const id = uid;
		busy = true;
		paint();
		try {
			const token = await deps.token();
			if (!token) throw new Error('Could not read your session');
			const got = await deps.list(token);
			if (disposed || uid !== id) return;
			data = got;
			at = Date.now();
			error = null;
		} catch (e) {
			if (e instanceof RequestError && e.status === 403) setView('forbidden');
			error = e instanceof RequestError || !(e instanceof Error) ? 'Could not read the runners' : e.message;
		} finally {
			busy = false;
			if (!disposed) paint();
		}
	};

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			data = null;
			setView('unauthenticated');
			return paint();
		}
		if (uid === id) return;
		uid = id;
		data = null;
		setView('ready');
		void load();
	};

	const onClick = (e: MouseEvent) => {
		if ((e.target as Element).closest('[data-rn-refresh]')) void load();
	};
	root.addEventListener('click', onClick);
	paint();

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});
	const timer = window.setInterval(() => {
		if (document.visibilityState === 'visible' && view === 'ready') void load();
	}, POLL_MS);

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		off?.();
		window.clearInterval(timer);
	};
}
