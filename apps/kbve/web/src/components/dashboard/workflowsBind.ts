import { $auth } from '@kbve/droid/state/auth';
import { initSupa } from '@/lib/supa';
import { placeholder, setRows, setText, finder, clock } from './binder';
import {
	DASH,
	ago,
	edgeRowHtml,
	endpointRowHtml,
	jobRowHtml,
	jobsTile,
	scriptGroupsHtml,
	vmRowHtml,
	type EdgeFunction,
	type FcEndpoint,
	type FcVm,
	type RunState,
	type Tile,
	type WindmillJob,
	type WindmillScript,
} from './workflowsView';
import {
	HttpError,
	client,
	type EngineOverview,
	type WorkflowsDeps,
} from './workflowsService';
import {
	defCardHtml,
	finished,
	readInput,
	runRowHtml,
	runsTile,
	runtimesTile,
	type EngineRun,
	type RunDetail,
	type StartState,
} from './workflowEngineView';
import { sessionToken } from './sessionFetch';

type View = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';

interface Panel<T> {
	data: T[] | null;
	error: string | null;
	/** When `data` was read; it outlives a failed reload. */
	at?: number;
}

const liveDeps: WorkflowsDeps = {
	token: sessionToken,
	fetch: (...a) => fetch(...a),
	sleep: (ms) => new Promise((r) => setTimeout(r, ms)),
};

const message = (e: unknown) =>
	e instanceof Error ? e.message : 'Request failed';

export function bindWorkflows(
	root: HTMLElement,
	deps: WorkflowsDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const api = client(deps);
	const $ = finder(root);

	let view: View = 'loading';
	let uid: string | null = null;
	let busy = false;
	let at: number | null = null;
	let disposed = false;

	const scripts: Panel<WindmillScript> = { data: null, error: null };
	const jobs: Panel<WindmillJob> = { data: null, error: null };
	const edge: Panel<EdgeFunction> = { data: null, error: null };
	const vms: Panel<FcVm> = { data: null, error: null };
	const endpoints: Panel<FcEndpoint> = { data: null, error: null };
	const runs = new Map<string, RunState>();
	const logs = new Map<string, string>();

	let engine: EngineOverview | null = null;
	let engineAt: number | undefined;
	let engineError: string | null = null;
	const refused = new Map<string, string>();
	const engineRuns: Panel<EngineRun> = { data: null, error: null };
	const starts = new Map<string, StartState>();
	const opened = new Map<string, RunDetail | 'loading'>();
	let watch: ReturnType<typeof setTimeout> | null = null;

	const setView = (v: View) => {
		view = v;
		if (v === 'unauthenticated' || v === 'forbidden')
			document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['wfView'] = v;
	};

	// Rows that outlive a failed reload keep a line saying so.
	const stale = (sel: string, error: string | null, rows: number, from?: number) => {
		const el = $<HTMLElement>(sel);
		if (!el || !error || !rows) return;
		el.hidden = false;
		setText(el, `Could not refresh: ${error}. Rows are from ${from ? ago(new Date(from).toISOString(), Date.now()) : DASH}.`);
	};

	const list = <T>(
		key: string,
		panel: Panel<T>,
		row: (item: T) => string,
		empty: string,
	) => {
		const el = $(`[data-wf-list="${key}"]`);
		if (el) setRows(el, (panel.data ?? []).map(row).join(''));
		placeholder(
			el,
			$<HTMLElement>(`[data-wf-empty="${key}"]`),
			panel.data == null && panel.error == null,
			panel.data?.length ?? 0,
			panel.error ?? empty,
		);
		stale(`[data-wf-empty="${key}"]`, panel.error, panel.data?.length ?? 0, panel.at);
	};

	const tile = (key: string, t: Tile) => {
		const box = $<HTMLElement>(`[data-wf-tile="${key}"]`);
		if (box && box.dataset['tone'] !== t.tone) box.dataset['tone'] = t.tone;
		const value = $<HTMLElement>(`[data-wf-stat="${key}"]`);
		if (value && value.textContent !== t.value) value.textContent = t.value;
		const sub = $<HTMLElement>(`[data-wf-stat-sub="${key}"]`);
		if (sub && sub.textContent !== t.sub) sub.textContent = t.sub;
	};

	const paint = () => {
		const now = Date.now();
		const label = $<HTMLElement>('[data-wf-updated]');
		if (label) {
			const failed = [scripts, engineRuns, jobs, edge, vms, endpoints].filter((p) => p.error).length + (engineError ? 1 : 0);
			label.style.color = !busy && failed ? 'var(--kbve-status-critical)' : '';
			label.textContent = busy
				? 'Loading…'
				: failed
					? `${failed} ${failed === 1 ? 'list' : 'lists'} failed to load`
					: at
						? `Loaded ${clock(at)}`
						: DASH;
		}
		const btn = $<HTMLButtonElement>('[data-wf-refresh]');
		if (btn) {
			btn.disabled = view !== 'ready' || busy;
			btn.toggleAttribute('data-busy', busy);
		}
		const groups = $('[data-wf-list="scripts"]');
		// Rebuilding the cards would drop a half-typed argument; only a change
		// in the scripts or a run's state repaints them.
		if (groups) setRows(groups, scriptGroupsHtml(scripts.data ?? [], runs));
		placeholder(
			groups,
			$<HTMLElement>('[data-wf-empty="scripts"]'),
			scripts.data == null && scripts.error == null,
			scripts.data?.length ?? 0,
			scripts.error ?? 'No scripts in the kbve workspace',
		);
		stale('[data-wf-empty="scripts"]', scripts.error, scripts.data?.length ?? 0, scripts.at);
		const defs = $('[data-wfe-list="defs"]');
		if (defs)
			setRows(
				defs,
				(engine?.definitions ?? [])
					.map((d) => defCardHtml(d, starts.get(d.slug) ?? { state: 'idle' }, true))
					.join(''),
			);
		placeholder(
			defs,
			$<HTMLElement>('[data-wfe-empty="defs"]'),
			engine == null && engineError == null,
			engine?.definitions.length ?? 0,
			engineError ??
				(engine?.errors.length
					? `Definitions that did not load: ${engine.errors.join('; ')}`
					: 'No workflows defined'),
		);
		stale('[data-wfe-empty="defs"]', engineError, engine?.definitions.length ?? 0, engineAt);
		const defCount = engine?.definitions.length;
		tile('defs', {
			value: defCount == null ? DASH : String(defCount),
			sub: engine?.errors.length
				? `${engine.errors.length} did not load`
				: engine
					? `${engine.definitions.filter((d) => d.trigger.manual).length} run by hand`
					: DASH,
			tone: engine?.errors.length ? 'crit' : 'muted',
		});
		tile('runs', runsTile(engineRuns.data, now));
		tile('jobs', jobsTile(jobs.data, now));
		const rt = runtimesTile(engine?.runtimes ?? null);
		tile('runtimes', rt);
		const rtNote = $<HTMLElement>('[data-wfe-runtimes]');
		if (rtNote && rtNote.textContent !== rt.sub) rtNote.textContent = rt.sub;
		list(
			'engine-runs',
			engineRuns,
			(r) => runRowHtml(r, now, opened.get(r.id) ?? null, true, refused.get(r.id) ?? null),
			'No runs yet',
		);
		list('jobs', jobs, (j) => jobRowHtml(j, now), 'No recent jobs');
		list('edge', edge, edgeRowHtml, 'No edge functions');
		list('vms', vms, (v) => vmRowHtml(v, now), 'No microVMs');
		list(
			'endpoints',
			endpoints,
			(e) => endpointRowHtml(e, logs.has(e.name) ? logs.get(e.name)! : null),
			'No persistent endpoints',
		);
	};

	const fill = async <T>(panel: Panel<T>, get: () => Promise<T[]>) => {
		try {
			panel.data = await get();
			panel.at = Date.now();
			panel.error = null;
		} catch (e) {
			if (e instanceof HttpError && e.status === 401) throw e;
			panel.error = message(e);
		}
	};

	const load = async () => {
		if (busy || !uid || disposed) return;
		busy = true;
		paint();
		try {
			// One call first: a 403 on Windmill means the account is not staff at
			// all, which every other panel would only repeat.
			try {
				scripts.data = await api.scripts();
				scripts.at = Date.now();
				scripts.error = null;
			} catch (e) {
				if (e instanceof HttpError && e.status === 403) {
					setView('forbidden');
					return;
				}
				if (e instanceof HttpError && e.status === 401) throw e;
				scripts.error = message(e);
			}
			await Promise.all([
				api.engine().then(
					(o) => {
						engine = o;
						engineAt = Date.now();
						engineError = null;
					},
					(e) => {
						if (e instanceof HttpError && e.status === 401) throw e;
						engineError = message(e);
					},
				),
				fill(engineRuns, api.engineRuns),
				fill(jobs, api.jobs),
				fill(edge, api.edge),
				fill(vms, api.vms),
				fill(endpoints, api.endpoints),
			]);
			at = Date.now();
			follow();
		} catch (e) {
			if (e instanceof HttpError && e.status === 401) setView('unauthenticated');
		} finally {
			busy = false;
			if (!disposed) paint();
		}
	};

	const run = async (path: string, arg: string) => {
		runs.set(path, { state: 'running' });
		paint();
		try {
			runs.set(path, { state: 'ok', result: await api.run(path, arg) });
		} catch (e) {
			runs.set(path, { state: 'err', error: message(e) });
		}
		if (disposed) return;
		paint();
		void fill(jobs, api.jobs).then(() => !disposed && paint());
	};

	// While a run is in flight its row, and any opened steps, refresh every
	// two seconds; nothing polls once every run has settled.
	const follow = () => {
		if (watch || disposed) return;
		const live = (engineRuns.data ?? []).some((r) => !finished(r.status));
		if (!live) return;
		watch = setTimeout(async () => {
			watch = null;
			if (disposed) return;
			if (document.visibilityState !== 'visible') return follow();
			await fill(engineRuns, api.engineRuns).catch(() => {});
			await Promise.all(
				[...opened.keys()].map((id) =>
					api.engineRun(id).then(
						(d) => void (opened.has(id) && opened.set(id, d)),
						() => {},
					),
				),
			);
			if (disposed) return;
			paint();
			follow();
		}, 2000);
	};

	const startRun = async (slug: string, input: Record<string, unknown>) => {
		starts.set(slug, { state: 'starting' });
		paint();
		try {
			const id = await api.engineStart(slug, input);
			starts.set(slug, { state: 'idle' });
			opened.set(id, 'loading');
			await fill(engineRuns, api.engineRuns);
			opened.set(id, await api.engineRun(id).catch(() => 'loading' as const));
		} catch (e) {
			starts.set(slug, { state: 'err', error: message(e) });
		}
		if (disposed) return;
		paint();
		follow();
	};

	const toggleRun = async (id: string) => {
		if (opened.has(id)) {
			opened.delete(id);
			return paint();
		}
		opened.set(id, 'loading');
		refused.delete(id);
		paint();
		try {
			opened.set(id, await api.engineRun(id));
		} catch (e) {
			opened.delete(id);
			refused.set(id, `Could not read the steps: ${message(e)}`);
		}
		if (!disposed) paint();
	};

	const cancelRun = async (id: string) => {
		refused.delete(id);
		try {
			await api.engineCancel(id);
		} catch (e) {
			refused.set(id, `Could not cancel: ${message(e)}`);
		}
		await fill(engineRuns, api.engineRuns).catch(() => {});
		if (!disposed) paint();
		follow();
	};

	const toggleLogs = async (name: string) => {
		if (logs.has(name)) {
			logs.delete(name);
			return paint();
		}
		logs.set(name, 'Loading…');
		paint();
		try {
			logs.set(name, await api.logs(name));
		} catch (e) {
			logs.set(name, message(e));
		}
		if (!disposed) paint();
	};

	const onSubmit = (e: SubmitEvent) => {
		const start = (e.target as Element).closest<HTMLFormElement>('[data-wfe-start]');
		if (start) {
			e.preventDefault();
			const slug = start.closest<HTMLElement>('[data-wfe-def]')?.dataset['wfeDef'];
			const def = engine?.definitions.find((d) => d.slug === slug);
			if (!def || starts.get(def.slug)?.state === 'starting') return;
			void startRun(def.slug, readInput(def, new FormData(start)));
			return;
		}
		const form = (e.target as Element).closest<HTMLFormElement>('[data-wf-run]');
		if (!form) return;
		e.preventDefault();
		const path = form.closest<HTMLElement>('[data-wf-script]')?.dataset['wfScript'];
		if (!path || runs.get(path)?.state === 'running') return;
		const arg = (new FormData(form).get('arg') as string | null)?.trim() ?? '';
		void run(path, arg);
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		if (t.closest('[data-wf-refresh]')) return void load();
		const runId = t.closest<HTMLElement>('[data-wfe-run]')?.dataset['wfeRun'];
		if (runId && t.closest('[data-wfe-open]')) return void toggleRun(runId);
		if (runId && t.closest('[data-wfe-cancel]')) return void cancelRun(runId);
		if (t.closest('[data-wf-logs]')) {
			const name = t.closest<HTMLElement>('[data-wf-endpoint]')?.dataset['wfEndpoint'];
			if (name) void toggleLogs(name);
		}
	};

	root.addEventListener('submit', onSubmit);
	root.addEventListener('click', onClick);

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			setView('unauthenticated');
			return paint();
		}
		if (uid === id) return;
		uid = id;
		if (view !== 'forbidden') setView('ready');
		paint();
		void load();
	};

	paint();
	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	return () => {
		disposed = true;
		if (watch) clearTimeout(watch);
		root.removeEventListener('submit', onSubmit);
		root.removeEventListener('click', onClick);
		off?.();
	};
}
