// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('./vibeshineService', async () => {
	const { atom } = await import('nanostores');
	return {
		$hostStatus: atom(null),
		$leaveRequest: atom(0),
		$sessionStatus: atom(null),
		endAllSessions: vi.fn(),
		fetchHostStatus: vi.fn(),
		fetchMachineCaps: vi.fn(),
		fetchSessionStatus: vi.fn(),
		hostApi: vi.fn(),
	};
});

import * as svc from './vibeshineService';
import { ApiError } from './vibeshineRefusal';
import {
	$hostInfo,
	$hostStats,
	$machineNotice,
	actionWarning,
	bindVibeshineMachine,
	CAP_POWER,
	CONFIRM_MS,
	giveMonitorBack,
	monitorNotice,
	restartHost,
	RESTART_POLL_MS,
	RESTART_TIMEOUT_MS,
	STATS_MISSES,
	STATS_POLL_MS,
	statRows,
	statsHtml,
} from './vibeshineMachine';

const s = svc as unknown as Record<string, any>;
const flush = () => vi.advanceTimersByTimeAsync(0);
const GB = 1024 ** 3;

beforeEach(() => {
	vi.useFakeTimers();
	vi.resetAllMocks();
	s['endAllSessions'].mockResolvedValue(undefined);
	s['fetchSessionStatus'].mockResolvedValue(undefined);
	s['fetchMachineCaps'].mockResolvedValue(CAP_POWER);
	s['fetchHostStatus'].mockResolvedValue({ reachable: true });
	s['hostApi'].mockResolvedValue({ status: true });
	s['$hostStatus'].set(null);
	s['$sessionStatus'].set(null);
	s['$leaveRequest'].set(0);
	$hostStats.set(null);
	$hostInfo.set(null);
	$machineNotice.set(null);
});
afterEach(() => vi.useRealTimers());

describe('statRows', () => {
	it('shows each reading, and leaves out what the host reports as -1', () => {
		expect(
			statRows(
				{
					cpu_percent: 12.4,
					cpu_temp_c: -1,
					gpu_percent: 40,
					gpu_temp_c: 61,
					gpu_encoder_percent: -1,
					ram_used_bytes: 14 * GB,
					ram_total_bytes: 28 * GB,
				},
				{ cpu_model: 'Ryzen' },
			),
		).toEqual([
			['CPU', '12%', 'Ryzen'],
			['GPU', '40% · 61°C', ''],
			['Memory', '14.0 / 28.0 GB', ''],
		]);
		expect(statRows(null, null)).toEqual([]);
	});

	it('escapes the model name', () => {
		expect(
			statsHtml({ cpu_percent: 1 }, { cpu_model: '"><img>' }),
		).not.toContain('<img>');
	});
});

describe('monitorNotice', () => {
	it('says the monitor is back only when the host says so', () => {
		expect(
			monitorNotice({ status: true, physical_display_recovered: true }),
		).toEqual({ text: 'The monitor is back.', bad: false });
		expect(monitorNotice({ status: true }).text).toContain('should follow');
		expect(
			monitorNotice({ status: true, physical_display_recovered: false })
				.bad,
		).toBe(true);
		expect(
			monitorNotice({ status: true, virtual_displays_removed: false })
				.bad,
		).toBe(true);
		expect(monitorNotice({ status: false, error: 'busy' }).text).toBe(
			'busy',
		);
	});
});

describe('giveMonitorBack', () => {
	it('ends open streams before the virtual display goes', async () => {
		s['$sessionStatus'].set({ activeSessions: 2 });
		await giveMonitorBack();
		expect(s['endAllSessions'].mock.invocationCallOrder[0]).toBeLessThan(
			s['hostApi'].mock.invocationCallOrder[0],
		);
		expect(s['hostApi']).toHaveBeenCalledWith(
			'/api/display/terminate_virtual',
			{ method: 'POST', body: {} },
		);
	});

	it('ends nothing on an idle host, and says why it was refused', async () => {
		s['hostApi'].mockRejectedValue(new ApiError(403, 'no'));
		await giveMonitorBack();
		expect(s['endAllSessions']).not.toHaveBeenCalled();
		expect($machineNotice.get()).toMatchObject({ bad: true });
		expect($machineNotice.get()?.text).toContain('not allowed');
	});
});

describe('restartHost', () => {
	it('leaves the stream alone when refused', async () => {
		for (const status of [403, 503]) {
			s['hostApi'].mockRejectedValue(new ApiError(status, 'no'));
			await restartHost();
			expect($machineNotice.get()?.bad).toBe(true);
		}
		expect(s['$leaveRequest'].get()).toBe(0);
		expect(s['fetchHostStatus']).not.toHaveBeenCalled();
	});

	it('is done once the host has gone and answers again', async () => {
		s['hostApi'].mockRejectedValue(new ApiError(502, 'gone'));
		s['fetchHostStatus'].mockResolvedValueOnce({ reachable: false });
		const run = restartHost();
		await flush();
		expect(s['$leaveRequest'].get()).toBe(1);
		expect($machineNotice.get()?.text).toContain('restarting');
		await vi.advanceTimersByTimeAsync(2 * RESTART_POLL_MS);
		await run;
		expect($machineNotice.get()?.text).toBe('Vibeshine is back.');
	});

	it('does not claim a restart the host neither accepted nor showed', async () => {
		s['hostApi'].mockRejectedValue(new ApiError(504, 'slow'));
		const run = restartHost();
		await vi.advanceTimersByTimeAsync(5 * RESTART_POLL_MS);
		await run;
		expect($machineNotice.get()?.text).toContain('did not confirm');
	});

	it('gives up on a host that stays down', async () => {
		s['fetchHostStatus'].mockResolvedValue({ reachable: false });
		const run = restartHost();
		await vi.advanceTimersByTimeAsync(RESTART_TIMEOUT_MS);
		await run;
		expect($machineNotice.get()?.text).toContain('not come back');
	});
});

describe('bindVibeshineMachine', () => {
	let root: HTMLElement;
	let off: () => void;
	const btn = (k: string) =>
		root.querySelector<HTMLButtonElement>(`[data-vx-do="${k}"]`)!;
	const note = () => root.querySelector<HTMLElement>('[data-vx-note]')!;
	const posts = () =>
		s['hostApi'].mock.calls.filter((c: unknown[]) => c[1]).length;
	const reads = () => s['hostApi'].mock.calls.length - posts();

	beforeEach(() => {
		document.body.innerHTML = `<div class="m"><section data-vibeshine-ops="box">
			<dl data-vx-stats hidden></dl>
			<div data-vx-actions hidden><button data-vx-do="monitor" disabled></button>
			<button data-vx-do="restart" disabled></button></div>
			<p data-vx-note hidden></p></section></div>`;
		root = document.querySelector('section')!;
		off = bindVibeshineMachine(root);
	});
	afterEach(() => off());

	it('offers nothing and asks nothing of an unreachable host', async () => {
		await vi.advanceTimersByTimeAsync(STATS_POLL_MS * 2);
		expect(btn('restart').disabled).toBe(true);
		expect(s['hostApi']).not.toHaveBeenCalled();
	});

	it('offers the buttons only to who may use them, or when that cannot be told', async () => {
		const row = () => root.querySelector<HTMLElement>('[data-vx-actions]')!;
		for (const [caps, hidden] of [
			[31, true],
			[0, true],
			[255, false],
			[null, false],
		] as const) {
			off();
			row().hidden = true;
			s['$hostStatus'].set(null);
			s['fetchMachineCaps'].mockResolvedValue(caps);
			off = bindVibeshineMachine(root);
			s['$hostStatus'].set({ reachable: true });
			await flush();
			expect(row().hidden, `caps ${caps}`).toBe(hidden);
		}
		expect(s['fetchMachineCaps']).toHaveBeenLastCalledWith('box');
	});

	it('warns of whoever connected since the page last looked', async () => {
		s['$hostStatus'].set({ reachable: true });
		s['$sessionStatus'].set({ activeSessions: 0 });
		s['fetchSessionStatus'].mockImplementation(async () =>
			s['$sessionStatus'].set({ activeSessions: 2 }),
		);
		await flush();
		btn('restart').click();
		await flush();
		expect(note().textContent).toContain('2 open streams will end');
		expect(actionWarning('restart', null)).toContain('Any open stream');
		expect(actionWarning('restart', 0)).not.toContain('stream will end');
	});

	it('acts on the second press only, and once', async () => {
		s['$hostStatus'].set({ reachable: true });
		s['$sessionStatus'].set({ activeSessions: 1 });
		await flush();
		btn('monitor').click();
		expect(posts()).toBe(0);
		expect(note().textContent).toContain('1 open stream will end');
		btn('monitor').dispatchEvent(
			new MouseEvent('click', { bubbles: true, detail: 2 }),
		);
		expect(s['endAllSessions']).not.toHaveBeenCalled();
		btn('monitor').click();
		expect(btn('monitor').textContent).toBe('Giving back…');
		expect(btn('restart').disabled).toBe(true);
		btn('monitor').click();
		await flush();
		expect(posts()).toBe(1);
		expect(btn('monitor').disabled).toBe(false);
	});

	it('forgets an unanswered question, and one button does not answer the other', async () => {
		s['$hostStatus'].set({ reachable: true });
		await flush();
		btn('monitor').click();
		btn('restart').click();
		expect(posts()).toBe(0);
		expect(btn('monitor').textContent).toBe('Give monitor back');
		expect(btn('restart').textContent).toBe('Yes, restart');
		await vi.advanceTimersByTimeAsync(CONFIRM_MS);
		expect(btn('restart').textContent).toBe('Restart Vibeshine');
		expect(note().hidden).toBe(true);
	});

	it('polls stats only while the panel is open', async () => {
		s['hostApi'].mockResolvedValue({ cpu_percent: 7 });
		s['$hostStatus'].set({ reachable: true });
		await flush();
		expect(root.querySelector('dl')!.textContent).toContain('7%');
		const seen = reads();
		root.parentElement!.className = 'vibeshine-machine--collapsed';
		await vi.advanceTimersByTimeAsync(STATS_POLL_MS * 3);
		expect(reads()).toBe(seen);
	});

	it('keeps the last readings through a missed read, not a dead host', async () => {
		s['hostApi'].mockResolvedValue({ cpu_percent: 7 });
		s['$hostStatus'].set({ reachable: true });
		await flush();
		s['hostApi'].mockRejectedValue(new ApiError(504, 'slow'));
		await vi.advanceTimersByTimeAsync(STATS_POLL_MS * (STATS_MISSES - 1));
		expect(root.querySelector('dl')!.hidden).toBe(false);
		await vi.advanceTimersByTimeAsync(STATS_POLL_MS);
		expect(root.querySelector('dl')!.hidden).toBe(true);
	});

	// Last: a refusal stops the polling for the life of the page.
	it('stops asking for stats it is not offered, and keeps the buttons', async () => {
		s['hostApi'].mockRejectedValue(new ApiError(403, 'no'));
		s['$hostStatus'].set({ reachable: true });
		await vi.advanceTimersByTimeAsync(STATS_POLL_MS * 4);
		expect(reads()).toBe(1);
		expect(root.querySelector('dl')!.hidden).toBe(true);
		expect(btn('restart').disabled).toBe(false);
	});
});
