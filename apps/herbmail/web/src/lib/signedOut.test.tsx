import { act, cleanup, render, waitFor } from '@testing-library/react';
import { getContainerRenderer } from '@astrojs/react/container-renderer';
import { experimental_AstroContainer as AstroContainer } from 'astro/container';
import { loadRenderers } from 'astro:container';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { $auth, AuthPresets } from '@kbve/droid';
import { announceSessionEnded } from '@kbve/droid/session-ended';
import Inbox from '@kbve/astro/mail/ui/Inbox.astro';
import ReactInbox from '../components/mail/ReactInbox';
import { takeNotice } from './signedOut';

const here = vi.hoisted(() => ({ stored: async (): Promise<string | null> => 'ann' }));
const nobody = async () => null;
const bob = async () => 'bob';
const unreadable = async () => Promise.reject(new Error('unreadable'));
vi.mock('./supa', () => ({
	initSupa: async () => {},
	authBridge: {
		getSession: async () => ({ access_token: 't' }),
		storedUserId: () => here.stored(),
	},
}));

const at = new Date().toISOString();
const thread = { thread_id: 't1', subject: 'Secret plan', participants: ['bob@example.com'], last_activity: at, last_snippet: 'psst', last_direction: 'in', message_count: 1 };
const letter = { id: 'm1', message_id: '<m1>', direction: 'in', from_addr: 'bob@example.com', to_addr: 'ann@herbmail.com', received_at: at, body: { text: 'psst', attachments: [] } };
const answer = (url: string) =>
	url.includes('/thread') && url.includes('t1')
		? { ...thread, messages: [letter] }
		: url.includes('/thread')
			? { threads: [thread] }
			: { address: 'ann@herbmail.com', username: 'ann', inbound: 1, outbound: 0, retention_days: 90 };

const page = await (
	await AstroContainer.create({ renderers: await loadRenderers([getContainerRenderer()]) })
).renderToString(Inbox);

const set = (tone: 'auth' | 'anon', id = 'ann') =>
	$auth.set({ ...$auth.get(), tone, id: tone === 'auth' ? id : '', flags: tone === 'auth' ? AuthPresets.USER : AuthPresets.GUEST });
const tone = (tone: 'auth' | 'anon') => act(async () => set(tone));
const turn = (type: string, persisted: boolean) => act(async () => void dispatchEvent(Object.assign(new Event(type), { persisted })));
const app = () => document.querySelector<HTMLElement>('.hm-app')!;
const box = () => document.querySelector<HTMLTextAreaElement>('[data-draft]')!;
const click = (selector: string) => act(async () => document.querySelector<HTMLElement>(selector)!.click());
const write = (text: string) =>
	act(async () => {
		box().value = text;
		box().dispatchEvent(new Event('input', { bubbles: true }));
	});

let replace: ReturnType<typeof vi.fn>;
let reload: ReturnType<typeof vi.fn>;
let posted: string[];

beforeEach(async () => {
	here.stored = async () => 'ann';
	posted = [];
	replace = vi.fn();
	reload = vi.fn();
	vi.stubGlobal('location', Object.assign(new URL('https://herbmail.com/inbox/#t1'), { replace, reload }));
	vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
	vi.stubGlobal('fetch', async (url: string | URL, init?: RequestInit) => {
		if (init?.method === 'POST') posted.push(String(url));
		return new Response(JSON.stringify(answer(String(url))), { headers: { 'content-type': 'application/json' } });
	});
	vi.spyOn(history, 'replaceState').mockImplementation(() => {});
	Element.prototype.scrollIntoView = () => {};
	localStorage.setItem('hm-profile', '{"address":"ann@herbmail.com"}');
	document.body.innerHTML = `<div class="hm-app">${page.replace('data-detail="none">', 'data-detail="none"><div id="at"></div>')}</div>`;
	render(<ReactInbox />, { container: document.querySelector<HTMLElement>('#at')! });
	await tone('auth');
	await waitFor(() => expect(app().textContent).toContain('Secret plan'));
	await waitFor(() => expect(document.querySelector('.hm-turn')).not.toBeNull());
});

afterEach(() => {
	cleanup();
	$auth.set({ ...$auth.get(), tone: 'loading' });
	vi.useRealTimers();
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
	localStorage.clear();
	sessionStorage.clear();
});

const left = async () => {
	await waitFor(() => expect(replace).toHaveBeenCalledWith('/login/?next=%2Finbox%2F'));
	expect(app().childElementCount).toBe(0);
	expect(localStorage.getItem('hm-profile')).toBeNull();
};

it('takes loaded mail off the screen and leaves', async () => {
	here.stored = nobody;
	await tone('anon');
	await left();
	expect(takeNotice()).toBe('You were signed out.');
	expect(takeNotice()).toBeNull();
});

it('leaves on the announcement alone', async () => {
	here.stored = nobody;
	await act(async () => announceSessionEnded('s1'));
	await left();
});

it('removes a reply being written, and says so', async () => {
	await click('[data-action=reply]');
	await write('Dear Bob');
	expect(sessionStorage.getItem('hm-draft:t1')).toBe('Dear Bob');
	here.stored = nobody;
	await tone('anon');
	await left();
	expect(Object.keys(sessionStorage)).toEqual(['hm-left']);
	expect(takeNotice()).toContain('the reply you were writing was removed');
});

it('does not send a reply that was still waiting, nor ask before it leaves', async () => {
	await click('[data-action=reply]');
	await write('Dear Bob');
	vi.useFakeTimers();
	await click('[data-send]');
	expect(box().readOnly).toBe(true);
	here.stored = nobody;
	await tone('anon');
	await act(() => vi.advanceTimersByTimeAsync(20_000));
	expect(posted).toEqual([]);
	expect(replace).toHaveBeenCalledOnce();
	const unload = new Event('beforeunload', { cancelable: true });
	dispatchEvent(unload);
	expect(unload.defaultPrevented).toBe(false);
});

it('checks a page the back button brings back before it shows it', async () => {
	await turn('pagehide', true);
	expect(app().style.display).toBe('none');
	await turn('pageshow', true);
	expect(app().style.display).toBe('');
	expect(replace).not.toHaveBeenCalled();
	await turn('pagehide', true);
	here.stored = nobody;
	await turn('pageshow', true);
	await left();
});

it('throws nobody out while the session is still stored', async () => {
	await click('[data-action=reply]');
	await write('Dear Bob');
	await tone('anon');
	await act(async () => announceSessionEnded('older'));
	expect(replace).not.toHaveBeenCalled();
	expect(sessionStorage.getItem('hm-draft:t1')).toBe('Dear Bob');
	await tone('auth');
	await waitFor(() => expect(app().textContent).toContain('Secret plan'));
});

it('takes a store it cannot read for no sign-out', async () => {
	await click('[data-action=reply]');
	await write('Dear Bob');
	here.stored = unreadable;
	await act(async () => announceSessionEnded('s1'));
	await turn('pagehide', true);
	await turn('pageshow', true);
	await tone('anon');
	await act(async () => {});
	expect(app().style.display).toBe('');
	expect(replace).not.toHaveBeenCalled();
	expect(sessionStorage.getItem('hm-draft:t1')).toBe('Dear Bob');
});

it("leaves when the back button finds somebody else's session", async () => {
	await turn('pagehide', true);
	here.stored = bob;
	await turn('pageshow', true);
	await left();
});

it('leaves when a sleeping tab hears of the sign-out and the next sign-in at once', async () => {
	here.stored = bob;
	await act(async () => {
		set('anon');
		set('auth', 'bob');
	});
	await left();
});

it('keeps the reply when the same person has signed in again', async () => {
	await click('[data-action=reply]');
	await write('Dear Bob');
	await act(async () => {
		announceSessionEnded('s1');
		set('anon');
		set('auth');
	});
	await turn('pagehide', true);
	await turn('pageshow', true);
	expect(replace).not.toHaveBeenCalled();
	expect(app().style.display).toBe('');
	expect(sessionStorage.getItem('hm-draft:t1')).toBe('Dear Bob');
});

it('reloads a page brought back when the store never answers', async () => {
	vi.useFakeTimers();
	here.stored = () => new Promise(() => {});
	await turn('pagehide', true);
	await turn('pageshow', true);
	await act(() => vi.advanceTimersByTimeAsync(5_000));
	expect(app().style.display).toBe('none');
	expect(reload).toHaveBeenCalledOnce();
});

const wake = () => act(async () => void document.dispatchEvent(new Event('visibilitychange')));

it("leaves when it is seen again and somebody else's session is stored", async () => {
	here.stored = bob;
	await wake();
	await left();
});

it('stays when it is seen again with its own session, or an unreadable store', async () => {
	await click('[data-action=reply]');
	await write('Dear Bob');
	await wake();
	here.stored = unreadable;
	await wake();
	expect(replace).not.toHaveBeenCalled();
	expect(box().value).toBe('Dear Bob');
	expect(sessionStorage.getItem('hm-draft:t1')).toBe('Dear Bob');
});

it('checks a page put aside while signed out for the moment', async () => {
	await click('[data-action=reply]');
	await write('Dear Bob');
	await tone('anon');
	expect(replace).not.toHaveBeenCalled();
	await turn('pagehide', true);
	here.stored = nobody;
	await turn('pageshow', true);
	await left();
	expect(takeNotice()).toContain('was removed');
});
