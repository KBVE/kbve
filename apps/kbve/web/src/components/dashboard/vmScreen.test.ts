// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

const rfbs = vi.hoisted(() => [] as any[]);
vi.mock('@novnc/novnc', () => ({
	default: class extends EventTarget {
		viewOnly = false;
		scaleViewport = false;
		/** viewOnly at each ungrab: noVNC sends the key-ups only while it is false. */
		ungrabs: boolean[] = [];
		grabs = 0;
		_keyboard = {
			ungrab: () => this.ungrabs.push(this.viewOnly),
			grab: () => this.grabs++,
		};
		_mouseButtonMask = 0;
		_mousePos = { x: 5, y: 7 };
		/** [x, y, mask, viewOnly] for each pointer message noVNC would send. */
		mice: [number, number, number, boolean][] = [];
		_sendMouse = (x: number, y: number, mask: number) =>
			this.mice.push([x, y, mask, this.viewOnly]);
		canvas = document.createElement('canvas');
		focus = vi.fn();
		sendCtrlAltDel = vi.fn();
		disconnect = vi.fn(() => this.canvas.remove());
		constructor(target: HTMLElement) {
			super();
			this.canvas.tabIndex = 0;
			this.canvas.width = 800;
			this.canvas.height = 600;
			target.append(this.canvas);
			rfbs.push(this);
		}
	},
}));

import { $auth } from '@kbve/droid/state/auth';
import { bindScreen, endText } from './vmScreen';
import { vmService as vs } from './vmService';

const NAME = 'windows-builder';

class FakeSocket extends EventTarget {
	static OPEN = 1;
	static all: FakeSocket[] = [];
	readyState = 1;
	sent: ArrayBuffer[] = [];
	url: URL;
	constructor(url: URL | string) {
		super();
		this.url = new URL(url);
		FakeSocket.all.push(this);
	}
	send(b: ArrayBuffer) {
		this.sent.push(b);
	}
	close() {}
	hangUp(reason = '') {
		this.dispatchEvent(Object.assign(new Event('close'), { reason }));
	}
}

interface Info {
	driver: 'me' | 'other' | null;
	pending?: 'me' | 'other' | 'gone';
}
let info: Info;
let tickets: number;
let ticketStatus: number;
let infoStatus: number;
let controlOk: boolean;
let controlStatus: number;
let controlGate: Promise<void>;
let calls: { url: string; init?: RequestInit }[];
let root: HTMLElement;
let off: () => void;

const socket = () => FakeSocket.all.at(-1)!;
const rfb = () => rfbs.at(-1)!;
const me = () => socket().url.searchParams.get('viewer_id');
const who = (w?: 'me' | 'other' | 'gone' | null) => (w === 'me' ? me() : (w ?? null));

const q = <T extends HTMLElement = HTMLElement>(sel: string) => root.querySelector<T>(sel)!;
const btn = (what: string) => q<HTMLButtonElement>(`[data-vm-screen-do="${what}"]`);
const text = () => q('[data-vm-screen-text]').textContent;
const panel = () => q('[data-vm-screen]');
const controls = () =>
	calls.filter((c) => c.url.includes('vnc-control')).map((c) => JSON.parse(String(c.init!.body)));

const tick = (ms = 0) => vi.advanceTimersByTimeAsync(ms);
const open = async () => {
	q('[data-vm-action="open"]').click();
	await tick();
};
const connect = async () => {
	await open();
	rfb().dispatchEvent(new CustomEvent('connect'));
	await tick();
};

beforeEach(() => {
	vi.useFakeTimers();
	info = { driver: 'me' };
	tickets = 0;
	ticketStatus = 200;
	infoStatus = 200;
	controlOk = true;
	controlStatus = 200;
	controlGate = Promise.resolve();
	calls = [];
	rfbs.length = 0;
	FakeSocket.all = [];
	vi.stubGlobal('WebSocket', FakeSocket);
	vi.stubGlobal('fetch', async (url: string, init?: RequestInit) => {
		calls.push({ url, init });
		const json = (body: unknown, status = 200) =>
			new Response(JSON.stringify(body), { status });
		if (url.endsWith('/dashboard/tickets'))
			return ticketStatus === 200
				? json({ ticket: `t${++tickets}`, expires_in: 30 })
				: json({ error: 'Too many live tickets' }, ticketStatus);
		if (url.includes('vnc-control')) {
			await controlGate;
			return controlStatus === 200
				? json({ ok: controlOk })
				: json({ error: 'Not allowed on this machine' }, controlStatus);
		}
		if (infoStatus !== 200) return json({ error: 'Too many requests' }, infoStatus);
		return json({
			vm_key: `angelscript/${NAME}`,
			viewers: 2,
			controller_viewer_id: who(info.driver),
			has_primary: !!info.driver,
			viewers_list: [me(), 'other'].map((v) => ({
				viewer_id: v,
				is_controller: v === who(info.driver),
			})),
			pending: info.pending
				? { requester_viewer_id: who(info.pending), seconds_remaining: 5 }
				: null,
		});
	});
	document.body.innerHTML = `<section>
		<div data-vm-screen tabindex="-1" hidden>
			<p data-vm-screen-title></p><p data-vm-screen-text></p>
			${['retry', 'keep', 'drive', 'cad', 'full', 'close'].map((d) => `<button data-vm-screen-do="${d}"></button>`).join('')}
			<div data-vm-screen-stage></div>
		</div>
		<button data-vm-action="open" data-vm-name="${NAME}"></button>
	</section>`;
	root = document.querySelector('section')!;
	vs.$accessToken.set('session-token');
	vs.$authState.set('authenticated');
	$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
	off = bindScreen(root, async () => 'session-token');
});

afterEach(() => {
	off();
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

describe('opening', () => {
	it('spends a ticket and never puts the session token in a URL', async () => {
		await connect();
		expect(JSON.parse(String(calls[0].init!.body))).toEqual({
			path: `/dashboard/vm/vnc/${NAME}`,
		});
		expect(socket().url.pathname).toBe(`/dashboard/vm/vnc/${NAME}`);
		expect(socket().url.protocol).toBe('ws:');
		expect(socket().url.searchParams.get('ticket')).toBe('t1');
		for (const u of [String(socket().url), ...calls.map((c) => c.url)])
			expect(u).not.toMatch(/session-token|access_token/);
	});

	it('escapes the machine name in the ticket and socket paths', async () => {
		q('[data-vm-action="open"]').dataset['vmName'] = 'a b/c?d';
		await connect();
		const path = '/dashboard/vm/vnc/a%20b%2Fc%3Fd';
		expect(JSON.parse(String(calls[0].init!.body))).toEqual({ path });
		expect(socket().url.pathname).toBe(path);
		expect(socket().url.searchParams.get('ticket')).toBe('t1');
	});

	it('says why a ticket was refused', async () => {
		ticketStatus = 503;
		await open();
		expect(text()).toBe('Could not open the screen: Too many live tickets.');
		expect(btn('retry').hidden).toBe(false);
		expect(FakeSocket.all).toHaveLength(0);
	});

	it('connects nothing when closed before the ticket came', async () => {
		q('[data-vm-action="open"]').click();
		btn('close').click();
		await tick();
		expect(FakeSocket.all).toHaveLength(0);
		expect(panel().hidden).toBe(true);
	});

	it('wakes noVNC to read what came behind the handshake', async () => {
		await open();
		const seen = vi.fn();
		socket().addEventListener('message', seen);
		rfb().dispatchEvent(new CustomEvent('connect'));
		await tick();
		expect(seen.mock.calls[0][0].data.byteLength).toBe(0);
	});
});

describe('ending', () => {
	it("shows the server's reason, and a retry buys a fresh ticket", async () => {
		await connect();
		const [first, id] = [socket(), me()];
		first.hangUp('The screen was closed');
		rfb().dispatchEvent(new CustomEvent('disconnect', { detail: { clean: true } }));
		expect(text()).toBe('The screen was closed');
		expect(btn('drive').hidden).toBe(true);

		btn('retry').click();
		await tick();
		expect(socket()).not.toBe(first);
		expect(socket().url.searchParams.get('ticket')).toBe('t2');
		expect(me()).not.toBe(id);
		first.hangUp('late');
		expect(text()).toBe('Connecting…');
	});

	it('tells a refusal from a drop when the server gave no reason', () => {
		expect(endText('', false)).toMatch(/could not be opened/);
		expect(endText('', true)).toMatch(/was lost/);
	});

	it("says the server's reason for refusing a screen, which the socket cannot carry", async () => {
		await open();
		infoStatus = 403;
		socket().hangUp();
		expect(text()).toMatch(/could not be opened: the server refused it/);
		await tick();
		expect(text()).toBe('The screen could not be opened: Too many requests.');
		expect(btn('retry').hidden).toBe(false);
	});

	it('keeps the plain refusal when the server gives no reason either', async () => {
		await open();
		socket().hangUp();
		await tick();
		expect(text()).toMatch(/could not be opened: the server refused it/);
	});

	it('asks for no reason when the server gave one or the screen had opened', async () => {
		await open();
		socket().hangUp('The screen is not running');
		await tick();
		expect(text()).toBe('The screen is not running');
		expect(calls.some((c) => c.url.includes('vnc-info'))).toBe(false);

		await connect();
		infoStatus = 403;
		socket().hangUp();
		await tick();
		expect(text()).toBe('The connection to the screen was lost.');
	});

	it('a late reason never lands on the screen opened after it', async () => {
		await open();
		infoStatus = 403;
		socket().hangUp();
		btn('retry').click();
		await tick();
		expect(text()).toBe('Connecting…');
	});

	it('stops polling', async () => {
		await connect();
		socket().hangUp();
		const n = calls.length;
		await tick(10_000);
		expect(calls).toHaveLength(n);
	});

	it.each([
		['Close', () => btn('close').click()],
		['leaving the page', () => off()],
		['signing out', () => vs.$authState.set('unauthenticated')],
		['signing in as someone else', () => $auth.set({ ...$auth.get(), tone: 'auth', id: 'u2' })],
	])('%s disconnects and stops polling', async (_, leave) => {
		await connect();
		leave();
		expect(rfb().disconnect).toHaveBeenCalledOnce();
		expect(panel().hidden).toBe(true);
		const n = calls.length;
		await tick(10_000);
		expect(calls).toHaveLength(n);
	});
});

describe('control', () => {
	it('sends input only with control, and asks for a frame on gaining it', async () => {
		info = { driver: 'other' };
		await connect();
		expect(rfb().viewOnly).toBe(true);
		expect(btn('cad').disabled).toBe(true);
		expect(text()).toBe('Watching. Someone else has control.');

		info = { driver: 'other', pending: 'me' };
		btn('drive').click();
		await tick();
		expect(controls()).toEqual([{ action: 'take', viewer_id: me() }]);
		expect(text()).toMatch(/^Asked for control/);
		// A second press would restart the wait.
		btn('drive').click();
		await tick();
		expect(controls()).toHaveLength(1);

		info = { driver: 'me' };
		await tick(2000);
		expect(rfb().viewOnly).toBe(false);
		expect([...new Uint8Array(socket().sent[0])]).toEqual([3, 0, 0, 0, 0, 0, 3, 32, 2, 88]);
		await tick(5000);
		expect(socket().sent.length).toBeGreaterThan(1);
		for (const m of socket().sent.slice(1)) expect([...new Uint8Array(m)][1]).toBe(1);

		info = { driver: 'other' };
		await tick(2000);
		expect(rfb().viewOnly).toBe(true);
	});

	it('says when an ask was refused', async () => {
		info = { driver: 'other', pending: 'me' };
		await connect();
		info = { driver: 'other' };
		await tick(2000);
		expect(text()).toBe('Control was refused. Watching. Someone else has control.');
	});

	it('says the control state cannot be read after three failed polls, until one works', async () => {
		infoStatus = 429;
		await connect();
		expect(text()).toBe('Connected. Checking who has control…');
		await tick(1500);
		expect(text()).toBe('Connected. Checking who has control…');
		await tick(1500);
		expect(text()).toBe('Connected. Cannot read control state.');

		infoStatus = 200;
		await tick(1500);
		expect(text()).toBe('You have control. 1 other viewer connected.');

		infoStatus = 503;
		await tick(1500 * 3);
		expect(text()).toBe('Connected. Cannot read control state.');
	});

	it('turns input off while it cannot read who has control, until a poll says', async () => {
		await connect();
		expect(rfb().viewOnly).toBe(false);
		infoStatus = 503;
		await tick(1500 * 3);
		expect(rfb().viewOnly).toBe(true);
		expect(btn('cad').disabled).toBe(true);

		infoStatus = 200;
		await tick(1500);
		expect(rfb().viewOnly).toBe(false);
	});

	it("keeps the screen while the same user's session refreshes", async () => {
		await connect();
		$auth.set({ ...$auth.get(), tone: 'loading' });
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		expect(rfb().disconnect).not.toHaveBeenCalled();
		expect(panel().hidden).toBe(false);
	});

	it('ignores an ask whose requester has left', async () => {
		info = { driver: 'me', pending: 'gone' };
		await connect();
		expect(text()).toBe('You have control. 1 other viewer connected.');
		expect(btn('keep').hidden).toBe(true);

		info = { driver: 'other', pending: 'gone' };
		await tick(1500);
		expect(text()).toBe('Watching. Someone else has control.');
	});

	it('lets the driver refuse an ask', async () => {
		info = { driver: 'me', pending: 'other' };
		await connect();
		expect(btn('keep').hidden).toBe(false);
		info = { driver: 'me' };
		btn('keep').click();
		await tick();
		expect(controls()).toEqual([{ action: 'deny', viewer_id: me() }]);
		expect(btn('keep').hidden).toBe(true);
	});

	it('just watching turns input off here without giving up control', async () => {
		await connect();
		expect(btn('drive').textContent).toBe('Just watch');
		btn('drive').click();
		await tick(2000);
		expect(rfb().viewOnly).toBe(true);
		btn('drive').click();
		await tick();
		expect(rfb().viewOnly).toBe(false);
		expect(controls()).toEqual([]);
	});

	it('a failed take keeps an earlier choice to just watch', async () => {
		await connect();
		btn('drive').click();
		await tick();
		info = { driver: 'other' };
		await tick(1500);
		controlOk = false;
		btn('drive').focus();
		btn('drive').click();
		await tick();
		expect(text()).toBe('Could not ask for control. Watching. Someone else has control.');

		info = { driver: 'me' };
		await tick(1500);
		expect(rfb().viewOnly).toBe(true);
		expect(rfb().focus).not.toHaveBeenCalled();
		expect(btn('drive').textContent).toBe('Take control');
	});

	it('lets held keys go before it stops sending input', async () => {
		await connect();
		btn('drive').click();
		await tick();
		expect(rfb().ungrabs).toEqual([false]);
		expect(rfb().viewOnly).toBe(true);
	});

	it('a take that fails after control came keeps a later choice to just watch', async () => {
		info = { driver: 'other' };
		await connect();
		let release!: () => void;
		controlGate = new Promise((r) => (release = r));
		controlOk = false;
		btn('drive').click();
		await tick();
		info = { driver: 'me' };
		await tick(1500);
		expect(rfb().viewOnly).toBe(false);
		btn('drive').click();
		await tick();
		release();
		await tick();
		await tick(1500);
		expect(rfb().viewOnly).toBe(true);
		expect(btn('drive').textContent).toBe('Take control');
	});

	it('an ask taken over by someone else no longer takes the keyboard', async () => {
		info = { driver: 'other' };
		await connect();
		btn('drive').click();
		await tick();
		info = { driver: 'other', pending: 'me' };
		await tick(1500);
		info = { driver: 'other', pending: 'other' };
		await tick(1500);
		expect(text()).toBe('Control was refused. Watching. Someone else has control.');

		btn('drive').focus();
		info = { driver: 'me' };
		await tick(1500);
		expect(rfb().focus).not.toHaveBeenCalled();
	});

	it('a second take while the first is on its way keeps the choice to just watch', async () => {
		await connect();
		btn('drive').click();
		await tick();
		info = { driver: 'other' };
		await tick(1500);
		let release!: () => void;
		controlGate = new Promise((r) => (release = r));
		controlOk = false;
		btn('drive').click();
		btn('drive').click();
		await tick();
		release();
		await tick();
		expect(controls()).toHaveLength(1);

		info = { driver: 'me' };
		await tick(1500);
		expect(rfb().viewOnly).toBe(true);
	});

	it('an ask refused before any poll saw it no longer takes the keyboard', async () => {
		info = { driver: 'other' };
		await connect();
		btn('drive').click();
		await tick();
		await tick(1500);
		expect(text()).toBe('Control was refused. Watching. Someone else has control.');

		btn('drive').focus();
		info = { driver: 'me' };
		await tick(1500);
		expect(rfb().focus).not.toHaveBeenCalled();
	});

	it('just watching lets a held mouse button go', async () => {
		await connect();
		rfb()._mouseButtonMask = 1;
		btn('drive').click();
		await tick();
		expect(rfb().mice).toEqual([[5, 7, 0, false]]);
		expect(rfb().viewOnly).toBe(true);
	});

	it('tells a viewer who may watch this machine but not drive it', async () => {
		info = { driver: null };
		controlStatus = 403;
		await connect();
		btn('drive').click();
		await tick();
		expect(text()).toBe('You may only watch this machine. Nobody has control.');
		expect(rfb().viewOnly).toBe(true);
		await tick(1500);
		expect(text()).toBe('You may only watch this machine. Nobody has control.');
		expect(btn('drive').hidden).toBe(false);
	});

	it("shows the server's reason when a refused ask means watching is not allowed either", async () => {
		info = { driver: null };
		controlStatus = 403;
		await connect();
		infoStatus = 403;
		btn('drive').click();
		await tick();
		expect(text()).toMatch(/^Could not ask for control: Too many requests\. Watching\./);
	});

	it('does not call a viewer watch-only when it cannot tell whether they may watch', async () => {
		info = { driver: null };
		controlStatus = 403;
		await connect();
		const { fetch } = globalThis;
		vi.stubGlobal('fetch', async (url: string, init?: RequestInit) => {
			if (url.includes('vnc-info')) throw new TypeError('offline');
			return fetch(url, init);
		});
		btn('drive').click();
		await tick();
		expect(text()).toMatch(/^Could not ask for control: Not allowed on this machine\. Watching\./);
	});

	describe('granted control since joining', () => {
		// The proxy holds a connection to what it could do when it joined.
		const granted = async () => {
			info = { driver: 'other' };
			controlStatus = 403;
			await connect();
			btn('drive').click();
			await tick();
			expect(text()).toMatch(/^You may only watch/);
			const id = me();
			controlStatus = 200;
			controlOk = false;
			btn('drive').click();
			await tick();
			expect(FakeSocket.all).toHaveLength(2);
			expect(me()).not.toBe(id);
			expect(rfbs[0].disconnect).toHaveBeenCalledOnce();
		};
		const joined = async () => {
			rfb().dispatchEvent(new CustomEvent('connect'));
			await tick();
		};

		it('asks again on a new connection by itself', async () => {
			await granted();
			controlOk = true;
			info = { driver: 'other', pending: 'me' };
			await joined();
			// The ask is already pending here, so none is sent twice.
			expect(text()).toMatch(/^Asked for control/);

			info = { driver: 'me' };
			await tick(1500);
			expect(rfb().viewOnly).toBe(false);
			expect(rfb().focus).toHaveBeenCalledOnce();
		});

		it('sends that ask when someone else drives', async () => {
			await granted();
			controlOk = true;
			info = { driver: 'other' };
			await joined();
			expect(controls().at(-1)).toEqual({ action: 'take', viewer_id: me() });
			expect(controls()).toHaveLength(3);
		});

		it('does not reconnect again when that ask is refused too', async () => {
			await granted();
			info = { driver: 'other' };
			await joined();
			await tick(3000);
			expect(FakeSocket.all).toHaveLength(2);
			expect(text()).toMatch(/^Could not ask for control\./);
		});
	});

	it('says when a refusal fails, until the ask is settled', async () => {
		info = { driver: 'me', pending: 'other' };
		await connect();
		controlOk = false;
		btn('keep').click();
		await tick();
		expect(controls()).toEqual([{ action: 'deny', viewer_id: me() }]);
		const failed =
			'Could not refuse: control may still pass to them. Someone else is asking for control and gets it in a few seconds.';
		expect(text()).toBe(failed);
		expect(btn('keep').hidden).toBe(false);
		await tick(1500);
		expect(text()).toBe(failed);

		info = { driver: 'other' };
		await tick(1500);
		expect(text()).toBe('Watching. Someone else has control.');
	});

	it('does not warn of a refusal that failed after control had passed', async () => {
		info = { driver: 'me', pending: 'other' };
		await connect();
		let release!: () => void;
		controlGate = new Promise((r) => (release = r));
		controlOk = false;
		btn('keep').click();
		await tick();
		info = { driver: 'other' };
		await tick(1500);
		release();
		await tick();
		expect(text()).toBe('Watching. Someone else has control.');
	});

	it('says when an ask could not be sent, until control changes', async () => {
		info = { driver: 'other' };
		await connect();
		controlOk = false;
		btn('drive').click();
		await tick();
		const failed = 'Could not ask for control. Watching. Someone else has control.';
		expect(text()).toBe(failed);
		await tick(1500);
		expect(text()).toBe(failed);

		info = { driver: null };
		await tick(1500);
		expect(text()).toBe('Watching. Nobody has control.');
	});

	it('does not warn of an ask that failed after control had passed to it', async () => {
		info = { driver: 'other' };
		await connect();
		let release!: () => void;
		controlGate = new Promise((r) => (release = r));
		controlOk = false;
		btn('drive').click();
		await tick();
		info = { driver: 'me' };
		await tick(1500);
		release();
		await tick();
		expect(text()).toBe('You have control. 1 other viewer connected.');
	});

	it('a take that fails while someone else asks still keeps the choice to just watch', async () => {
		await connect();
		btn('drive').click();
		await tick();
		info = { driver: 'other' };
		await tick(1500);
		let release!: () => void;
		controlGate = new Promise((r) => (release = r));
		controlOk = false;
		btn('drive').click();
		await tick();
		info = { driver: 'other', pending: 'other' };
		await tick(1500);
		release();
		await tick();

		info = { driver: 'me' };
		await tick(1500);
		expect(rfb().viewOnly).toBe(true);
		expect(btn('drive').textContent).toBe('Take control');
	});

	it('says an ask failed even when someone else began asking meanwhile', async () => {
		info = { driver: 'other' };
		await connect();
		let release!: () => void;
		controlGate = new Promise((r) => (release = r));
		controlOk = false;
		btn('drive').click();
		await tick();
		info = { driver: 'other', pending: 'other' };
		await tick(1500);
		release();
		await tick();
		expect(text()).toBe('Could not ask for control. Watching. Someone else has control.');
	});

	it('a refused ask puts back an earlier choice to just watch', async () => {
		await connect();
		btn('drive').click();
		await tick();
		info = { driver: 'other' };
		await tick(1500);
		btn('drive').click();
		await tick();
		info = { driver: 'other', pending: 'me' };
		await tick(1500);
		info = { driver: 'other' };
		await tick(1500);
		expect(text()).toBe('Control was refused. Watching. Someone else has control.');

		info = { driver: 'me' };
		await tick(1500);
		expect(rfb().viewOnly).toBe(true);
	});

	it('a viewer promoted while asking can just watch at once', async () => {
		info = { driver: 'other', pending: 'me' };
		await connect();
		info = { driver: 'me', pending: 'me' };
		await tick(1500);
		expect(rfb().viewOnly).toBe(false);
		expect(btn('drive').textContent).toBe('Just watch');
		expect(btn('keep').hidden).toBe(true);
		expect(text()).toBe('You have control. 1 other viewer connected.');
		btn('drive').click();
		await tick();
		expect(rfb().viewOnly).toBe(true);
		expect(controls()).toEqual([]);
	});

	it('gaining control leaves the keyboard on a panel button', async () => {
		info = { driver: null };
		await connect();
		btn('close').focus();
		info = { driver: 'me' };
		await tick(1500);
		expect(rfb().viewOnly).toBe(false);
		expect(rfb().focus).not.toHaveBeenCalled();
		expect(document.activeElement).toBe(btn('close'));
	});

	it('takes the keyboard on gaining control asked for here, unless it moved to another button', async () => {
		info = { driver: 'other' };
		await connect();
		info = { driver: 'other', pending: 'me' };
		btn('drive').focus();
		btn('drive').click();
		await tick();
		info = { driver: 'me' };
		await tick(1500);
		expect(rfb().focus).toHaveBeenCalledOnce();

		info = { driver: 'other' };
		await tick(1500);
		info = { driver: 'other', pending: 'me' };
		btn('drive').click();
		await tick();
		btn('close').focus();
		info = { driver: 'me' };
		await tick(1500);
		expect(rfb().focus).toHaveBeenCalledOnce();
	});

	it('sends Ctrl+Alt+Del', async () => {
		await connect();
		btn('cad').click();
		expect(rfb().sendCtrlAltDel).toHaveBeenCalledOnce();
	});

	describe('Ctrl+Alt+Shift+Q', () => {
		const leave = () =>
			rfb().canvas.dispatchEvent(
				new KeyboardEvent('keydown', {
					code: 'KeyQ',
					ctrlKey: true,
					altKey: true,
					shiftKey: true,
					bubbles: true,
				}),
			);

		it('leaves the screen with no key held down', async () => {
			await connect();
			const down = vi.fn();
			rfb().canvas.addEventListener('keydown', down);
			rfb().canvas.focus();
			leave();
			expect(document.activeElement).toBe(btn('drive'));
			expect(down).not.toHaveBeenCalled();
			expect(rfb().ungrabs).toEqual([false]);
			expect(rfb().grabs).toBe(1);
		});

		it('has nothing to let go while only watching', async () => {
			info = { driver: 'other' };
			await connect();
			rfb().canvas.focus();
			leave();
			expect(rfb().ungrabs).toEqual([]);
		});

		it('lets held keys go whenever focus leaves the screen', async () => {
			await connect();
			rfb().canvas.focus();
			panel().focus();
			expect(rfb().ungrabs).toEqual([false]);
			expect(rfb().grabs).toBe(1);
		});

		it('goes to a button that shows while it is not known who has control', async () => {
			await open();
			expect(btn('drive').hidden).toBe(true);
			leave();
			expect(document.activeElement).toBe(btn('close'));
		});
	});
});
