// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./vibeshineService', async () => {
	const { atom } = await import('nanostores');
	return {
		$apps: atom(null),
		$appsStatus: atom('idle'),
		$controlError: atom(null),
		$hostStatus: atom(null),
		$playerState: atom('idle'),
		$selectedApp: atom(null),
		$sessionStatus: atom(null),
		appNumericId: (a: { id?: unknown }) =>
			Number.isFinite(Number(a.id)) ? Number(a.id) : null,
		closeApp: vi.fn().mockResolvedValue(undefined),
		endAllSessions: vi.fn().mockResolvedValue(undefined),
		fetchApps: vi.fn().mockResolvedValue(undefined),
		fetchSessionStatus: vi.fn().mockResolvedValue(undefined),
		fetchHostStatus: vi.fn().mockResolvedValue(null),
		requestPlay: vi.fn(),
	};
});

import * as svc from './vibeshineService';
import {
	ACTION_TIMEOUT_MS,
	appsHtml,
	bindVibeshineHost,
	endLabel,
	hostBadge,
	sessionLabel,
	STOP_ARMED_MS,
	stopWarning,
} from './vibeshineHost';

const s = svc as unknown as Record<string, any>;
const tick = () => new Promise((r) => setTimeout(r, 0));

describe('hostBadge', () => {
	it('reports the tunnel latency, or ? when the host omits it', () => {
		expect(hostBadge({ reachable: true, latency_ms: 12 })).toEqual({
			up: true,
			text: 'tunnel up · 12 ms',
		});
		expect(hostBadge({ reachable: true }).text).toBe('tunnel up · ? ms');
	});

	it('is down for no status and for an unreachable host', () => {
		expect(hostBadge(null)).toEqual({ up: false, text: 'host unreachable' });
		expect(hostBadge({ reachable: false }).up).toBe(false);
	});
});

describe('sessionLabel', () => {
	it('is empty for an idle host, whose reply still says status: true', () => {
		expect(
			sessionLabel({ status: true, activeSessions: 0, appRunning: false }),
		).toBeNull();
		expect(sessionLabel(null)).toBeNull();
	});

	it('names the app and counts the viewers', () => {
		expect(
			sessionLabel({
				appRunning: true,
				appName: 'Desktop',
				activeSessions: 2,
			}),
		).toBe('Desktop running · 2 connected');
		expect(sessionLabel({ appRunning: true, appName: '' })).toBe(
			'App running',
		);
	});
});

describe('stopWarning', () => {
	it('says who loses the app', () => {
		expect(
			stopWarning({
				appRunning: true,
				appName: 'Desktop',
				activeSessions: 3,
			}),
		).toBe(
			'This closes Desktop for everyone (3 connected). Unsaved work may be lost.',
		);
		expect(stopWarning(null)).toContain('the running app for everyone.');
	});
});

describe('endLabel', () => {
	it('counts who would be cut off, and says when it is working', () => {
		expect(endLabel({ activeSessions: 1 }, false, false)).toBe('Disconnect everyone');
		expect(endLabel({ activeSessions: 3 }, false, false)).toBe('Disconnect everyone (3)');
		expect(endLabel({ activeSessions: 3 }, false, true)).toBe('Disconnect all 3');
		expect(endLabel({ activeSessions: 3 }, true, true)).toBe('Disconnecting…');
	});
});

describe('appsHtml', () => {
	it('escapes server-supplied names', () => {
		const html = appsHtml([{ id: 1, name: '<img onerror=x>' }], 'ok', null);
		expect(html).not.toContain('<img');
		expect(html).toContain('&lt;img onerror=x&gt;');
	});

	it('marks the selected app and disables rows with no numeric id', () => {
		const apps = [
			{ id: 1, uuid: 'a', name: 'One' },
			{ id: 'x', uuid: 'b', name: 'Two' },
		];
		const html = appsHtml(apps, 'ok', apps[0]);
		expect(html).toContain('One</span>'.replace('One', 'One ✓'));
		const live = appsHtml(apps, 'ok', apps[0], {
			reachable: true,
			status: null,
			pending: null,
			armed: false,
		});
		expect(live).toMatch(/data-vh-act="1" data-vh-kind="start" disabled/);
		expect(live).not.toMatch(/data-vh-act="0"[^>]* disabled/);
	});

	it('says what is happening when there is no list', () => {
		expect(appsHtml(null, 'loading', null)).toContain('Loading apps');
		expect(appsHtml(null, 'error', null)).toContain('Failed to load apps.');
		expect(appsHtml([], 'ok', null)).toContain('No apps registered');
		expect(appsHtml(null, 'idle', null)).toBe('');
	});
});

describe('bindVibeshineHost', () => {
	let root: HTMLElement;
	let off: () => void;

	beforeEach(() => {
		off?.();
		document.body.innerHTML = `<div data-vibeshine-host>
			<span data-vh-badge></span><p data-vh-error hidden></p>
			<div data-vh-apps></div>
			<button data-vh-refresh></button>
			<button data-vh-end disabled></button>
			<span data-vh-session hidden></span>
			<p data-vh-stop-note hidden></p></div>`;
		root = document.body.firstElementChild as HTMLElement;
		s['$apps'].set(null);
		s['$appsStatus'].set('idle');
		s['$controlError'].set(null);
		s['$hostStatus'].set(null);
		s['$selectedApp'].set(null);
		s['$sessionStatus'].set(null);
		s['$playerState'].set('idle');
		vi.clearAllMocks();
		s['fetchHostStatus'].mockResolvedValue(null);
		off = bindVibeshineHost(root);
	});

	const q = (sel: string) => root.querySelector<HTMLElement>(sel)!;

	it('paints the down state first and does not load apps for an unreachable host', async () => {
		await tick();
		expect(q('[data-vh-badge]').textContent).toBe('host unreachable');
		expect(s['fetchApps']).not.toHaveBeenCalled();
	});

	it('loads apps and session once the host answers reachable', async () => {
		off();
		s['fetchHostStatus'].mockResolvedValue({ reachable: true });
		off = bindVibeshineHost(root);
		await tick();
		expect(s['fetchApps']).toHaveBeenCalledTimes(1);
		expect(s['fetchSessionStatus']).toHaveBeenCalledTimes(1);
	});

	it('follows the stores', async () => {
		s['$hostStatus'].set({ reachable: true, latency_ms: 5 });
		s['$sessionStatus'].set({ activeSessions: 1 });
		s['$controlError'].set('boom');
		await tick();
		expect(q('[data-vh-badge]').className).toContain('--up');
		expect(q('[data-vh-session]').hidden).toBe(false);
		expect(q('[data-vh-session]').textContent).toBe('1 connected');
		expect(q('[data-vh-error]').hidden).toBe(false);
		expect(q('[data-vh-error]').textContent).toBe('boom');
	});

	const APPS = [
		{ id: 1, name: 'Desktop' },
		{ id: 2, name: 'WoW Forever' },
		{ id: 'x', name: 'Broken' },
	];
	const ready = async (status: object | null = null) => {
		s['$hostStatus'].set({ reachable: true });
		s['$apps'].set(APPS);
		s['$appsStatus'].set('ok');
		s['$sessionStatus'].set(status);
		await tick();
	};
	const act = (i: number) => q(`[data-vh-act="${i}"]`) as HTMLButtonElement;

	it('starts an app at once and locks every button until the player lands', async () => {
		await ready();
		act(1).click();
		expect(s['$selectedApp'].get()).toBe(APPS[1]);
		expect(s['requestPlay']).toHaveBeenCalledTimes(1);
		expect(act(1).textContent).toBe('Starting…');
		expect(act(0).disabled).toBe(true);
		act(1).click();
		act(0).click();
		expect(s['requestPlay']).toHaveBeenCalledTimes(1);

		s['$playerState'].set('signaling');
		expect(act(1).disabled).toBe(true);
		s['$playerState'].set('streaming');
		expect(act(1).disabled).toBe(false);
	});

	it('ignores the second half of a double-click and rows with no numeric id', async () => {
		await ready();
		act(1).dispatchEvent(
			new MouseEvent('click', { bubbles: true, detail: 2 }),
		);
		expect(s['requestPlay']).not.toHaveBeenCalled();
		expect(act(2).disabled).toBe(true);
	});

	it('frees the buttons if a start never lands', async () => {
		await ready();
		vi.useFakeTimers();
		act(0).click();
		expect(act(0).disabled).toBe(true);
		vi.advanceTimersByTime(ACTION_TIMEOUT_MS);
		vi.useRealTimers();
		expect(act(0).disabled).toBe(false);
	});

	it('shows Stop on the running app and Start nowhere else', async () => {
		await ready({
			appRunning: true,
			appName: 'WoW Forever',
			activeSessions: 1,
		});
		expect(act(1).textContent).toBe('Stop');
		expect(act(1).dataset['vhKind']).toBe('stop');
		expect(q('[data-vh-apps]').textContent).toContain('running');
		expect(act(0).disabled).toBe(true);
	});

	it('stops at once for a lone viewer, locked until the close returns', async () => {
		let done!: () => void;
		s['closeApp'].mockReturnValue(new Promise<void>((r) => (done = r)));
		await ready({
			appRunning: true,
			appName: 'WoW Forever',
			activeSessions: 1,
		});
		act(1).click();
		expect(s['closeApp']).toHaveBeenCalledTimes(1);
		expect(act(1).textContent).toBe('Stopping…');
		act(1).click();
		expect(s['closeApp']).toHaveBeenCalledTimes(1);
		done();
		await tick();
		expect(act(1).disabled).toBe(false);
	});

	it('asks a second press before cutting off other viewers', async () => {
		await ready({
			appRunning: true,
			appName: 'WoW Forever',
			activeSessions: 2,
		});
		act(1).click();
		expect(s['closeApp']).not.toHaveBeenCalled();
		expect(act(1).textContent).toBe('Close for everyone');
		expect(q('[data-vh-stop-note]').hidden).toBe(false);
		expect(q('[data-vh-stop-note]').textContent).toContain('2 connected');
		act(1).click();
		expect(s['closeApp']).toHaveBeenCalledTimes(1);
		expect(q('[data-vh-stop-note]').hidden).toBe(true);
	});

	it('lets an unconfirmed stop lapse', async () => {
		await ready({
			appRunning: true,
			appName: 'WoW Forever',
			activeSessions: 2,
		});
		vi.useFakeTimers();
		act(1).click();
		vi.advanceTimersByTime(STOP_ARMED_MS);
		vi.useRealTimers();
		expect(q('[data-vh-stop-note]').hidden).toBe(true);
		expect(act(1).textContent).toBe('Stop');
	});

	it('routes refresh', () => {
		q('[data-vh-refresh]').click();
		expect(s['fetchApps']).toHaveBeenCalledTimes(1);
		expect(s['fetchSessionStatus']).toHaveBeenCalledTimes(1);
	});

	const end = () => q('[data-vh-end]') as HTMLButtonElement;

	it('has no one to disconnect on an idle or unreachable host', async () => {
		await tick();
		expect(end().disabled).toBe(true);
		s['$hostStatus'].set({ reachable: true });
		s['$sessionStatus'].set({ activeSessions: 0 });
		await tick();
		expect(end().disabled).toBe(true);
	});

	it('ends a lone session at once, locked until it returns', async () => {
		let done!: () => void;
		s['endAllSessions'].mockReturnValue(new Promise<void>((r) => (done = r)));
		s['$hostStatus'].set({ reachable: true });
		s['$sessionStatus'].set({ activeSessions: 1 });
		await tick();
		end().click();
		expect(s['endAllSessions']).toHaveBeenCalledTimes(1);
		expect(end().disabled).toBe(true);
		expect(end().textContent).toBe('Disconnecting…');
		end().click();
		expect(s['endAllSessions']).toHaveBeenCalledTimes(1);
		done();
		await tick();
		expect(end().disabled).toBe(false);
	});

	it('asks a second press before disconnecting other viewers', async () => {
		s['$hostStatus'].set({ reachable: true });
		s['$sessionStatus'].set({ activeSessions: 2 });
		await tick();
		end().click();
		expect(s['endAllSessions']).not.toHaveBeenCalled();
		expect(end().textContent).toBe('Disconnect all 2');
		end().dispatchEvent(new MouseEvent('click', { detail: 2 }));
		expect(s['endAllSessions']).not.toHaveBeenCalled();
		end().click();
		expect(s['endAllSessions']).toHaveBeenCalledTimes(1);
	});
});
