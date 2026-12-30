import { $auth } from '@kbve/droid/state/auth';
import { initSupa } from '@/lib/supa';
import { listen, placeholder, scheduler, setRows, finder, setText, clock } from './binder';
import { openKasm } from './vmKasm';
import { kasmKey, vmKey, vmService as vs } from './vmService';
import { DASH, TILES, hostCardHtml, kasmCardHtml, tileValues, vmCardHtml } from './vmView';
import { sessionToken } from './sessionFetch';

type View = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';

const TOKEN_REFRESH_MS = 5 * 60_000;

interface Ask {
	key: string;
	name: string;
	verb: 'stop' | 'restart';
	kasm: boolean;
	/** undefined while asking, null when it could not be told. */
	viewers?: number | null;
}

/** What a stop or a restart would cut off, as far as this page can see. */
export function askText(a: Ask, mayHaveActiveJob: boolean): string {
	const n = a.viewers;
	const none = a.kasm
		? 'No browser has this workspace open, as far as this page can tell.'
		: 'Nobody has its screen open in a browser.';
	const some = `${n} browser ${n === 1 ? 'session has' : 'sessions have'} `;
	const who =
		n === undefined
			? 'Checking who is connected…'
			: n === null
				? 'Could not check who is connected.'
				: n === 0
					? none
					: a.kasm
						? `${some}this workspace open, as far as this page can tell.`
						: `${some}its screen open and will be cut off.`;
	if (a.kasm) return `Unsaved work in it is lost. ${who}`;
	const job = mayHaveActiveJob ? ' It is probably running a CI job.' : '';
	return `Unsaved work on it is lost. ${who}${job} Remote desktop sessions and CI jobs do not show here.`;
}

export function bindVM(
	root: HTMLElement,
	boot: () => Promise<void> = initSupa,
	token: () => Promise<string | null> = sessionToken,
): () => void {
	const $ = finder(root);

	let uid: string | null = null;
	let disposed = false;

	const view = (): View => {
		const s = vs.$authState.get();
		return s === 'authenticated' ? 'ready' : s;
	};

	const paint = () => {
		const v = view();
		if (v === 'unauthenticated' || v === 'forbidden')
			document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['vmView'] = v;
		const at = vs.$lastUpdated.get();
		const err = vs.$error.get();
		const label = $<HTMLElement>('[data-vm-updated]');
		if (label) {
			label.style.color = err ? 'var(--kbve-status-critical)' : '';
			label.title = err ?? '';
			setText(label, err ? 'Fetch failed' : at ? `Updated ${clock(at)}` : DASH);
		}
		const btn = $<HTMLButtonElement>('[data-vm-refresh]');
		if (btn) {
			btn.disabled = v !== 'ready';
			btn.toggleAttribute('data-busy', vs.$refreshing.get());
		}
		const infos = at ? vs.$vmInfos.get() : null;
		const kasm = at ? vs.$kasmInfos.get() : [];
		const vals = tileValues(infos);
		for (const t of TILES) {
			const el = $<HTMLElement>(`[data-vm-tile="${t.id}"]`);
			if (!el) continue;
			el.dataset['tone'] = vals[t.id].tone;
			setText(el.querySelector('[data-v]'), vals[t.id].value);
		}
		const actions = vs.$actions.get();
		// With no token a press would do nothing, so no button offers one.
		const busy = (key: string) =>
			vs.$accessToken.get() ? (actions[key] ?? null) : 'signing-in';
		const list = $('[data-vm-list]');
		// The placeholder cards are build-time markup; they stay until an answer.
		if (list && (infos || err))
			setRows(
				list,
				(infos ?? [])
					.map((i) => vmCardHtml(i, busy(vmKey(i.vm.metadata.name))))
					.join('') +
					kasm.map((k) => kasmCardHtml(k, busy(kasmKey(k.name)))).join(''),
			);
		placeholder(
			null,
			$<HTMLElement>('[data-vm-empty]'),
			!infos && !err,
			(infos?.length ?? 0) + kasm.length,
			!infos ? 'No answer from the cluster' : 'No virtual machines',
		);
		const problems = vs.$problems.get();
		const box = $<HTMLElement>('[data-vm-problems]');
		if (box) box.hidden = !problems.length;
		setText($('[data-vm-problems-text]'), problems.join('\n'));
		paintHost();
		paintAsk();
	};

	const paintHost = () => {
		const h = vs.$host.get();
		const [label, tone] =
			h === undefined
				? ['Checking', 'muted']
				: h === null
					? ['Unknown', 'muted']
					: h.reachable
						? ['Online', 'ok']
						: ['Offline', 'crit'];
		const hosts = vs.$hosts.get();
		const box = $<HTMLElement>('[data-vm-hosts-box]');
		if (box) box.hidden = !!hosts && !hosts.length;
		const list = $('[data-vm-hosts]');
		if (list && (hosts || vs.$hostsError.get()))
			setRows(list, (hosts ?? []).map((m) => hostCardHtml(m, label, tone)).join(''));
	};

	let ask: Ask | null = null;

	const button = (name: string, verb: string, kasm: boolean) =>
		Array.from(
			root.querySelectorAll<HTMLButtonElement>(
				`[data-${kasm ? 'kasm' : 'vm'}-action="${verb}"]`,
			),
		).find((b) => b.dataset['vmName'] === name);

	const paintAsk = () => {
		const box = $<HTMLElement>('[data-vm-ask]');
		if (!box) return;
		// Someone else stopped it first, or its state no longer allows it.
		const b = ask && button(ask.name, ask.verb, ask.kasm);
		if (ask && (!b || b.disabled)) ask = null;
		box.hidden = !ask;
		if (!ask) return;
		const { name, verb, kasm } = ask;
		const info =
			!kasm && vs.$vmInfos.get().find((i) => i.vm.metadata.name === name);
		const does = verb === 'stop' ? 'Stop' : 'Restart';
		setText($('[data-vm-ask-title]'), `${does} ${name}?`);
		setText($('[data-vm-ask-text]'), askText(ask, !!info && info.mayHaveActiveJob));
		setText($('[data-vm-ask-yes]'), `${does} ${name}`);
	};

	const openAsk = (name: string, verb: Ask['verb'], kasm: boolean) => {
		const mine: Ask = { key: kasm ? kasmKey(name) : vmKey(name), name, verb, kasm };
		ask = mine;
		paintAsk();
		$<HTMLElement>('[data-vm-ask-no]')?.focus();
		void vs.viewersOf(mine.key).then((n) => {
			mine.viewers = n;
			if (ask === mine) paintAsk();
		});
	};

	const closeAsk = () => {
		const was = ask;
		ask = null;
		paintAsk();
		if (was) button(was.name, was.verb, was.kasm)?.focus();
	};

	const confirmAsk = () => {
		paintAsk();
		const was = ask;
		closeAsk();
		if (!was) return;
		if (was.kasm) void vs.scaleKasm(was.name, 0);
		else if (was.verb === 'stop') void vs.stopVM(was.name);
		else void vs.restartVM(was.name);
	};

	const reload = async () => {
		if (!started) return start();
		if (await syncToken()) vs.refresh();
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		if (t.closest('[data-vm-refresh]'))
			return void reload();
		if (t.closest('[data-vm-ask-no]')) return closeAsk();
		if (t.closest('[data-vm-ask-yes]')) return confirmAsk();
		const k = t.closest<HTMLButtonElement>('[data-kasm-action]');
		if (k && !k.disabled) {
			const name = k.dataset['vmName']!;
			const action = k.dataset['kasmAction'];
			if (action === 'open') void openKasm(name, token);
			else if (action === 'start') void vs.scaleKasm(name, 1);
			else openAsk(name, 'stop', true);
			return;
		}
		const b = t.closest<HTMLButtonElement>('[data-vm-action]');
		if (!b || b.disabled) return;
		const name = b.dataset['vmName']!;
		const action = b.dataset['vmAction'];
		if (action === 'start') void vs.startVM(name);
		else if (action === 'stop' || action === 'restart')
			openAsk(name, action, false);
	};
	root.addEventListener('click', onClick);

	const onKey = (e: KeyboardEvent) => {
		if (e.key === 'Escape' && ask) closeAsk();
	};
	root.addEventListener('keydown', onKey);

	// The poll rests while the tab is hidden, and a long sleep outlives the token.
	const onVisible = () => {
		if (document.visibilityState === 'visible' && started) void reload();
	};
	document.addEventListener('visibilitychange', onVisible);

	const syncToken = async (): Promise<boolean> => {
		const t = await token();
		if (disposed) return false;
		if (!t) {
			vs.$error.set('Could not read your session');
			return false;
		}
		vs.$accessToken.set(t);
		return true;
	};

	// A first token that could not be read is asked for again on the timer.
	let started = false;
	const start = async () => {
		if (started || !uid || !(await syncToken()) || started || !uid) return;
		started = true;
		vs.loadCacheAndFetch();
	};

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			started = false;
			ask = null;
			vs.stopAutoRefresh();
			vs.$accessToken.set(null);
			vs.$authState.set('unauthenticated');
			return;
		}
		if (uid === id) return;
		uid = id;
		if (vs.$authState.get() !== 'forbidden') vs.$authState.set('authenticated');
		started = false;
		void start();
	};

	const unsubs = [
		listen(
			[
				vs.$authState,
				vs.$vmInfos,
				vs.$kasmInfos,
				vs.$lastUpdated,
				vs.$error,
				vs.$refreshing,
				vs.$actions,
				vs.$problems,
				vs.$host,
				vs.$hosts,
				vs.$hostsError,
				vs.$accessToken,
			],
			scheduler(paint),
		),
	];
	// The service reads its cache only once it holds a token; a returning
	// staff visitor should see the last machines before the session answers.
	if ($auth.get().tone === 'auth' && !vs.$lastUpdated.get()) {
		try {
			const c = JSON.parse(
				localStorage.getItem('cache:kubevirt:vms') || 'null',
			);
			if (c && Array.isArray(c.vms) && Array.isArray(c.vmis)) {
				vs.$vms.set(c.vms);
				vs.$vmis.set(c.vmis);
				vs.$lastUpdated.set(new Date(c.ts));
				vs.$loading.set(false);
			}
		} catch {
			/* ignore */
		}
	}
	paint();

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	const tokenTimer = window.setInterval(() => {
		if (uid) void (started ? syncToken() : start());
	}, TOKEN_REFRESH_MS);

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		root.removeEventListener('keydown', onKey);
		document.removeEventListener('visibilitychange', onVisible);
		unsubs.forEach((u) => u());
		off?.();
		window.clearInterval(tokenTimer);
		vs.stopAutoRefresh();
	};
}
