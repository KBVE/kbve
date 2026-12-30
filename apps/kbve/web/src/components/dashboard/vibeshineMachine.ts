import { atom } from 'nanostores';
import { listen, scheduler, setRows, setText } from './binder';
import { esc } from './html';
import { ApiError, explain } from './vibeshineRefusal';
import {
	$hostStatus,
	$leaveRequest,
	$sessionStatus,
	endAllSessions,
	fetchHostStatus,
	fetchMachineCaps,
	fetchSessionStatus,
	hostApi,
} from './vibeshineService';

/** `/api/host/stats`; a percent or temperature the host cannot read is -1. */
export interface HostStats {
	cpu_percent?: number;
	cpu_temp_c?: number;
	gpu_percent?: number;
	gpu_temp_c?: number;
	gpu_encoder_percent?: number;
	ram_used_bytes?: number;
	ram_total_bytes?: number;
}

export interface HostInfo {
	cpu_model?: string;
	gpu_model?: string;
}

/** `/api/display/terminate_virtual`. */
export interface MonitorReply {
	status?: boolean;
	virtual_displays_removed?: boolean;
	physical_display_recovered?: boolean;
	topology_restored?: boolean;
	error?: string;
}

export interface Notice {
	text: string;
	bad: boolean;
}

/** MachineCap POWER, the bit the proxy asks of a write to the host. */
export const CAP_POWER = 64;

export type MachineAction = 'monitor' | 'restart';

export const $hostStats = atom<HostStats | null>(null);
export const $hostInfo = atom<HostInfo | null>(null);
export const $machineNotice = atom<Notice | null>(null);

export const STATS_POLL_MS = 5000;
export const CONFIRM_MS = 6000;
export const RESTART_POLL_MS = 3000;
export const RESTART_TIMEOUT_MS = 90_000;

const known = (v: unknown): v is number =>
	typeof v === 'number' && Number.isFinite(v) && v >= 0;

const load = (percent: unknown, temp: unknown): string | null => {
	const parts = [
		...(known(percent) ? [`${Math.round(percent)}%`] : []),
		...(known(temp) && temp > 0 ? [`${Math.round(temp)}°C`] : []),
	];
	return parts.length ? parts.join(' · ') : null;
};

const gib = (bytes: number) => (bytes / 1024 ** 3).toFixed(1);

/** Label, reading and the model behind it, for each reading the host has. */
export function statRows(
	stats: HostStats | null,
	info: HostInfo | null,
): [label: string, value: string, model: string][] {
	if (!stats) return [];
	const used = stats.ram_used_bytes;
	const total = stats.ram_total_bytes;
	const rows: [string, string | null, string][] = [
		['CPU', load(stats.cpu_percent, stats.cpu_temp_c), info?.cpu_model ?? ''],
		['GPU', load(stats.gpu_percent, stats.gpu_temp_c), info?.gpu_model ?? ''],
		['Encoder', load(stats.gpu_encoder_percent, null), ''],
		[
			'Memory',
			known(used) && known(total) && total > 0
				? `${gib(used)} / ${gib(total)} GB`
				: null,
			'',
		],
	];
	return rows.filter((r): r is [string, string, string] => r[1] !== null);
}

export function statsHtml(
	stats: HostStats | null,
	info: HostInfo | null,
): string {
	return statRows(stats, info)
		.map(
			([label, value, model]) =>
				`<div${model ? ` title="${esc(model)}"` : ''}><dt>${label}</dt><dd>${esc(value)}</dd></div>`,
		)
		.join('');
}

/** What the host says became of its screen. */
export function monitorNotice(r: MonitorReply): Notice {
	if (r.status !== true || r.virtual_displays_removed === false)
		return {
			text:
				r.error ||
				'The virtual display could not be removed. Restart Vibeshine, then try again.',
			bad: true,
		};
	if (r.physical_display_recovered === false)
		return {
			text: 'The virtual display is gone, but the monitor did not come back. Restart Vibeshine.',
			bad: true,
		};
	if (r.physical_display_recovered === true || r.topology_restored === true)
		return { text: 'The monitor is back.', bad: false };
	return {
		text: 'The virtual display is gone; the monitor should follow in a few seconds.',
		bad: false,
	};
}

/** 502 and 504 are what a host going down looks like from here; any other answer means nothing happened. */
const refused = (e: unknown): boolean =>
	e instanceof ApiError && e.status !== 502 && e.status !== 504;

/** One missed read keeps the last readings, so the buttons below do not move under the pointer. */
export const STATS_MISSES = 3;

let statsOff = false;
let misses = 0;

export async function fetchHostStats(): Promise<void> {
	if (statsOff) return;
	try {
		if (!$hostInfo.get())
			$hostInfo.set(await hostApi<HostInfo>('/api/host/info'));
		$hostStats.set(await hostApi<HostStats>('/api/host/stats'));
		misses = 0;
	} catch (e) {
		// Not offered to this viewer or token: asking every few seconds would not change that.
		if (e instanceof ApiError && e.status < 500) statsOff = true;
		if (statsOff || ++misses >= STATS_MISSES) $hostStats.set(null);
	}
}

/** Open streams make the host keep its virtual display, so they are ended first. */
export async function giveMonitorBack(): Promise<void> {
	$machineNotice.set(null);
	try {
		if (($sessionStatus.get()?.activeSessions ?? 0) > 0)
			await endAllSessions();
		$machineNotice.set(
			monitorNotice(
				await hostApi<MonitorReply>('/api/display/terminate_virtual', {
					method: 'POST',
					body: {},
				}),
			),
		);
	} catch (e) {
		$machineNotice.set({ text: explain(e), bad: true });
	}
	await fetchSessionStatus();
}

const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Restarts the streaming service, not Windows, and waits to see it answer again. */
export async function restartHost(): Promise<void> {
	$machineNotice.set(null);
	let accepted = true;
	try {
		await hostApi('/api/restart', { method: 'POST', body: {} });
	} catch (e) {
		if (refused(e)) {
			$machineNotice.set({ text: explain(e), bad: true });
			return;
		}
		accepted = false;
	}
	$leaveRequest.set($leaveRequest.get() + 1);
	$machineNotice.set({ text: 'Vibeshine is restarting…', bad: false });
	let wentDown = false;
	for (let waited = 0; waited < RESTART_TIMEOUT_MS; ) {
		await pause(RESTART_POLL_MS);
		waited += RESTART_POLL_MS;
		const up =
			(await fetchHostStatus().catch(() => null))?.reachable === true;
		if (!up) wentDown = true;
		// A quick restart can fall between two polls, so an accepted one is not waited on for ever.
		else if (wentDown || waited >= RESTART_POLL_MS * 5) {
			$machineNotice.set(
				wentDown || accepted
					? { text: 'Vibeshine is back.', bad: false }
					: {
							text: 'The host did not confirm the restart. Try again.',
							bad: true,
						},
			);
			await fetchSessionStatus();
			return;
		}
	}
	$machineNotice.set({
		text: 'Vibeshine has not come back yet. Check the machine itself.',
		bad: true,
	});
}

const LABELS: Record<MachineAction, [idle: string, armed: string, busy: string]> =
	{
		monitor: ['Give monitor back', 'Yes, give it back', 'Giving back…'],
		restart: ['Restart Vibeshine', 'Yes, restart', 'Restarting…'],
	};

/** `viewers` is null when the host did not say who is connected. */
export function actionWarning(
	kind: MachineAction,
	viewers: number | null,
): string {
	const who =
		viewers === null
			? ' Any open stream will end.'
			: viewers > 0
				? ` ${viewers} open stream${viewers > 1 ? 's' : ''} will end.`
				: '';
	return kind === 'monitor'
		? `This removes the virtual display and turns the machine's own monitor back on.${who}`
		: `This restarts the streaming service, not Windows. The running app may close.${who}`;
}

export function bindVibeshineMachine(root: HTMLElement): () => void {
	const q = <T extends HTMLElement>(sel: string) =>
		root.querySelector<T>(sel);
	const stats = q('[data-vx-stats]');
	const note = q('[data-vx-note]');
	const actions = q('[data-vx-actions]');
	const buttons = Array.from(
		root.querySelectorAll<HTMLButtonElement>('[data-vx-do]'),
	);
	let armed: MachineAction | null = null;
	let armedTimer: ReturnType<typeof setTimeout> | null = null;
	let busy: MachineAction | null = null;

	const disarm = () => {
		if (armedTimer) clearTimeout(armedTimer);
		armedTimer = null;
		armed = null;
	};
	const paint = () => {
		const up = $hostStatus.get()?.reachable === true;
		if (stats) {
			const html = up ? statsHtml($hostStats.get(), $hostInfo.get()) : '';
			stats.hidden = !html;
			setRows(stats, html);
		}
		for (const b of buttons) {
			const kind = b.dataset['vxDo'] as MachineAction;
			const [idle, sure, working] = LABELS[kind];
			setText(b, busy === kind ? working : armed === kind ? sure : idle);
			b.disabled = !up || busy !== null;
			if (busy === kind) b.setAttribute('aria-busy', 'true');
			else b.removeAttribute('aria-busy');
		}
		const notice = $machineNotice.get();
		const text = armed
			? actionWarning(armed, $sessionStatus.get()?.activeSessions ?? null)
			: (notice?.text ?? '');
		if (note) {
			note.hidden = !text;
			note.toggleAttribute('data-bad', !armed && notice?.bad === true);
			setText(note, text);
		}
	};
	const onClick = (e: MouseEvent) => {
		const btn = (e.target as Element).closest<HTMLButtonElement>(
			'[data-vx-do]',
		);
		// The second half of a double-click must not answer the question the first half raised.
		if (!btn || btn.disabled || busy || e.detail > 1) return;
		const kind = btn.dataset['vxDo'] as MachineAction;
		if (armed !== kind) {
			disarm();
			armed = kind;
			armedTimer = setTimeout(() => {
				disarm();
				paint();
			}, CONFIRM_MS);
			paint();
			void fetchSessionStatus();
			return;
		}
		disarm();
		busy = kind;
		paint();
		void (kind === 'monitor' ? giveMonitorBack() : restartHost()).finally(
			() => {
				busy = null;
				paint();
			},
		);
	};

	const poll = () => {
		if (
			!document.hidden &&
			!busy &&
			$hostStatus.get()?.reachable === true &&
			!root.closest('.vibeshine-machine--collapsed')
		)
			void fetchHostStats();
	};
	const timer = setInterval(poll, STATS_POLL_MS);
	let capsAsked = false;
	const offerActions = async () => {
		if (!actions || capsAsked) return;
		capsAsked = true;
		const caps = await fetchMachineCaps(root.dataset['vibeshineOps'] ?? '');
		// An unread list hides nothing: the proxy still refuses whoever may not.
		actions.hidden = caps !== null && (caps & CAP_POWER) === 0;
	};
	let wasUp = false;
	const unlisten = listen(
		[$hostStatus, $hostStats, $hostInfo, $machineNotice, $sessionStatus],
		scheduler(() => {
			const up = $hostStatus.get()?.reachable === true;
			if (up && !wasUp) {
				poll();
				void offerActions();
			}
			wasUp = up;
			paint();
		}),
	);
	root.addEventListener('click', onClick);
	poll();
	paint();

	return () => {
		disarm();
		clearInterval(timer);
		unlisten();
		root.removeEventListener('click', onClick);
	};
}
