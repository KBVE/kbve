// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import { getSupa } from '@/lib/supa';
import { askText, bindVM } from './vmBind';
import { vmKey, vmService as vs } from './vmService';

const NAME = 'windows-builder';
const flush = async () => {
	for (let i = 0; i < 6; i++) await new Promise((r) => setTimeout(r, 0));
};

function page(): HTMLElement {
	document.body.innerHTML = `
	<section data-vm data-vm-view="loading">
		<span data-vm-updated></span><button data-vm-refresh disabled></button>
		<div data-vm-problems hidden><p data-vm-problems-text></p></div>
		<div data-vm-ask hidden><p data-vm-ask-title></p><p data-vm-ask-text></p>
			<button data-vm-ask-no></button><button data-vm-ask-yes></button></div>
		<ul data-vm-list></ul><p data-vm-empty hidden></p>
		<div data-vm-hosts-box><ul data-vm-hosts></ul></div>
	</section>`;
	return document.querySelector('[data-vm]')!;
}

const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });

const machine = (printableStatus: string) => ({
	metadata: { name: NAME, namespace: 'angelscript', creationTimestamp: '' },
	spec: { template: { spec: { domain: {} } } },
	status: { printableStatus },
});

let status: string;
let host: unknown;
let inventory: unknown;
let puts: string[];
let off: () => void;
let root: HTMLElement;

const q = <T extends HTMLElement = HTMLElement>(sel: string) => root.querySelector<T>(sel)!;
const btn = (action: string) => q<HTMLButtonElement>(`[data-vm-action="${action}"]`);

const open = async (token: () => Promise<string | null> = async () => 't') => {
	root = page();
	off = bindVM(root, async () => {}, token);
	$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
	await flush();
};

beforeEach(() => {
	localStorage.clear();
	status = 'Running';
	host = { reachable: true };
	inventory = {
		machines: [
			{
				slug: 'win-2-gmktec',
				name: 'win-2-gmktec',
				kind: 'vibeshine_host',
				status: 'active',
				seats: 4,
				region: null,
				detail: 'Windows · GMKtec M6 · Vibeshine',
			},
			{
				slug: 'kasm-vpn',
				name: 'kasm-vpn',
				kind: 'kasm_workspace',
				status: 'active',
				seats: 1,
				region: null,
				detail: null,
			},
		],
	};
	vi.mocked(getSupa).mockReturnValue({
		rpc: async (fn: string) => {
			if (fn !== 'kbve_machine_list') throw new Error(fn);
			if (inventory instanceof Error) throw inventory;
			return inventory;
		},
	} as unknown as ReturnType<typeof getSupa>);
	puts = [];
	vi.stubGlobal('fetch', async (url: string, init?: RequestInit) => {
		if (init?.method === 'PUT') {
			puts.push(url);
			return new Response('');
		}
		if (url.endsWith('/virtualmachines')) return json({ items: [machine(status)] });
		if (url.includes('vnc-sessions'))
			return json({
				sessions: [
					{
						vm_key: `angelscript/${NAME}`,
						viewers: 2,
						controller_viewer_id: null,
						has_primary: false,
						viewers_list: [],
						pending: null,
					},
				],
			});
		if (url.includes('vibeshine')) return json(host);
		return json({ items: [] });
	});
	$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	vs.$authState.set('loading');
	vs.$accessToken.set(null);
	vs.$vms.set([]);
	vs.$vmis.set([]);
	vs.$kasm.set([]);
	vs.$lastUpdated.set(null);
	vs.$error.set(null);
	vs.$actions.set({});
	vs.$notices.set({});
	vs.$host.set(undefined);
	vs.$hosts.set(null);
	vs.$hostsError.set(null);
});

afterEach(() => {
	off();
	vs.$accessToken.set(null);
	vi.unstubAllGlobals();
});

describe('bindVM', () => {
	it('asks before stopping, naming who is connected', async () => {
		await open();
		btn('stop').click();
		expect(puts).toEqual([]);
		expect(q('[data-vm-ask]').hidden).toBe(false);
		expect(document.activeElement).toBe(q('[data-vm-ask-no]'));
		expect(q('[data-vm-ask-text]').textContent).toContain('Checking who is connected');
		await flush();
		expect(q('[data-vm-ask-title]').textContent).toBe(`Stop ${NAME}?`);
		expect(q('[data-vm-ask-text]').textContent).toContain('2 browser sessions');

		q('[data-vm-ask-yes]').click();
		await flush();
		expect(puts).toHaveLength(1);
		expect(puts[0]).toMatch(/\/stop$/);
		expect(q('[data-vm-ask]').hidden).toBe(true);
		expect(vs.$actions.get()[vmKey(NAME)]).toBe(`stop:${NAME}`);
	});

	it('leaves it running on Escape and gives focus back', async () => {
		await open();
		btn('restart').click();
		q('[data-vm-ask-no]').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
		expect(q('[data-vm-ask]').hidden).toBe(true);
		expect(document.activeElement).toBe(btn('restart'));
		expect(puts).toEqual([]);
	});

	it('drops the question when the machine stops by itself', async () => {
		await open();
		btn('stop').click();
		status = 'Stopped';
		await vs.fetchData();
		await flush();
		expect(q('[data-vm-ask]').hidden).toBe(true);
	});

	it('starts without asking', async () => {
		status = 'Stopped';
		await open();
		btn('start').click();
		await flush();
		expect(puts[0]).toMatch(/\/start$/);
	});

	it('offers no dead buttons over cached machines', async () => {
		localStorage.setItem(
			'cache:kubevirt:vms',
			JSON.stringify({ ts: Date.now(), vms: [machine('Running')], vmis: [] }),
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await open(async () => null);
		expect(q('.vm-card__name').textContent).toBe(NAME);
		expect(btn('stop').disabled).toBe(true);
	});

	it('reads again with a fresh token when the tab comes back', async () => {
		let n = 0;
		await open(async () => `t${++n}`);
		status = 'Stopped';
		document.dispatchEvent(new Event('visibilitychange'));
		await flush();
		expect(vs.$accessToken.get()).toBe('t2');
		expect(q('.vm-card').textContent).toContain('Stopped');
	});

	it('lists the inventory\'s physical hosts and whether they answer', async () => {
		await open();
		const cards = root.querySelectorAll('[data-vm-hosts] .vm-card');
		expect(cards).toHaveLength(1);
		expect(cards[0].querySelector('.vm-card__name')!.textContent).toBe('win-2-gmktec');
		expect(cards[0].querySelector('a')!.getAttribute('href')).toBe('/dashboard/vm/win-2-gmktec/');
		expect(q('[data-vm-host-state]').textContent).toBe('Online');
		expect(q('[data-vm-host-state]').dataset['tone']).toBe('ok');
		host = { reachable: false };
		await vs.fetchHost();
		await flush();
		expect(q('[data-vm-host-state]').textContent).toBe('Offline');
	});

	it('says so when the inventory cannot be read', async () => {
		inventory = new Error('permission denied');
		await open();
		expect(root.querySelectorAll('[data-vm-hosts] .vm-card')).toHaveLength(0);
		expect(q('[data-vm-problems]').hidden).toBe(false);
		expect(q('[data-vm-problems-text]').textContent).toContain(
			'Could not read the machine inventory: permission denied.',
		);
	});
});

describe('opening a Kasm workspace', () => {
	const kasm = {
		metadata: { name: 'kasm-vpn' },
		spec: { replicas: 1, template: { spec: { containers: [] } } },
		status: { readyReplicas: 1 },
	};
	let tab: any;
	let answer: () => Promise<Response>;
	let minted: RequestInit[];
	let opened: ReturnType<typeof vi.fn>;

	const launch = async () => {
		await open(async () => 'session-token');
		vs.$kasm.set([kasm]);
		await flush();
		q('[data-kasm-action="open"]').click();
		// Still inside the click, or a popup blocker stops it.
		expect(opened).toHaveBeenCalledOnce();
	};

	beforeEach(() => {
		const doc = document.implementation.createHTMLDocument();
		tab = { opener: window, closed: false, document: doc, location: { replace: vi.fn() } };
		opened = vi.fn(() => tab);
		minted = [];
		answer = async () => json({ ticket: 'k1', expires_in: 30 });
		const rest = fetch;
		vi.stubGlobal('open', opened);
		vi.stubGlobal('fetch', (url: string, init?: RequestInit) => {
			if (url !== '/dashboard/tickets') return rest(url, init);
			minted.push(init!);
			return answer();
		});
	});

	it('opens the tab on the click, cuts its opener, then sends it on a ticket', async () => {
		await launch();
		expect(opened).toHaveBeenCalledWith('', '_blank');
		expect(tab.opener).toBeNull();
		expect(tab.location.replace).not.toHaveBeenCalled();
		expect(tab.document.body.textContent).toBe('Opening kasm-vpn…');
		await flush();
		expect(JSON.parse(String(minted[0].body))).toEqual({ path: '/dashboard/kasm/launch' });
		expect(minted[0].headers).toMatchObject({ Authorization: 'Bearer session-token' });
		const url = new URL(tab.location.replace.mock.calls[0][0]);
		expect(url.pathname + url.search).toBe('/dashboard/kasm/launch?ticket=k1');
	});

	it('buys a ticket for each attempt', async () => {
		await launch();
		q('[data-kasm-action="open"]').click();
		await flush();
		expect(minted).toHaveLength(2);
	});

	it('says in the tab why it could not be opened', async () => {
		answer = async () => json({ error: 'Too many live tickets' }, 503);
		await launch();
		await flush();
		expect(tab.document.body.textContent).toContain('Too many live tickets');
		expect(tab.location.replace).not.toHaveBeenCalled();
	});

	it('leaves a tab closed meanwhile alone', async () => {
		await launch();
		tab.closed = true;
		await flush();
		expect(tab.location.replace).not.toHaveBeenCalled();
	});

	it('leaves a tab taken to another page meanwhile alone', async () => {
		await launch();
		tab.document = document.implementation.createHTMLDocument();
		await flush();
		expect(tab.location.replace).not.toHaveBeenCalled();
	});

	it('leaves a tab taken to another origin meanwhile alone', async () => {
		await launch();
		Object.defineProperty(tab, 'document', {
			get: () => {
				throw new DOMException('Blocked a frame', 'SecurityError');
			},
		});
		await flush();
		expect(tab.location.replace).not.toHaveBeenCalled();
	});

	it('spends no ticket when the browser blocks the tab', async () => {
		tab = null;
		await launch();
		await flush();
		expect(minted).toEqual([]);
	});
});

describe('askText', () => {
	const ask = { key: 'k', name: 'n', verb: 'stop' as const, kasm: false };

	it('admits what it cannot see', () => {
		expect(askText({ ...ask, viewers: null }, false)).toContain('Could not check');
		expect(askText({ ...ask, viewers: 1 }, true)).toContain('1 browser session has');
		expect(askText({ ...ask, viewers: 0 }, false)).toContain('do not show here');
		expect(askText({ ...ask, viewers: 0, kasm: true }, false)).not.toContain('CI');
	});

	it('counts a Kasm workspace only as far as its sessions can be matched to it', () => {
		const kasm = { ...ask, kasm: true };
		expect(askText({ ...kasm, viewers: 2 }, false)).toContain(
			'2 browser sessions have this workspace open, as far as this page can tell.',
		);
		expect(askText({ ...kasm, viewers: 0 }, false)).toContain(
			'No browser has this workspace open, as far as this page can tell.',
		);
		expect(askText({ ...kasm, viewers: 0 }, false)).not.toContain('Nobody');
	});
});
