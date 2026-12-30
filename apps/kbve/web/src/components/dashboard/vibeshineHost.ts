import { listen, scheduler, setRows, setText } from './binder';
import {
	$apps,
	$appsStatus,
	$controlError,
	$hostStatus,
	$playerState,
	$selectedApp,
	$sessionStatus,
	appNumericId,
	closeApp,
	endAllSessions,
	fetchApps,
	fetchHostStatus,
	fetchSessionStatus,
	requestPlay,
	type HostStatus,
	type SessionStatus,
	type VibeshineApp,
} from './vibeshineService';
import { esc } from './html';

export function hostBadge(status: HostStatus | null): {
	up: boolean;
	text: string;
} {
	return status?.reachable
		? { up: true, text: `tunnel up · ${status.latency_ms ?? '?'} ms` }
		: { up: false, text: 'host unreachable' };
}

const runningApp = (status: SessionStatus | null): string | null =>
	status?.appRunning ? status.appName || 'App' : null;

/** What the host is running and for how many, or null when it is idle. */
export function sessionLabel(status: SessionStatus | null): string | null {
	const n = status?.activeSessions ?? 0;
	const app = runningApp(status);
	const parts = [
		...(app ? [`${app} running`] : []),
		...(n > 0 ? [`${n} connected`] : []),
	];
	return parts.length ? parts.join(' · ') : null;
}

export function stopWarning(status: SessionStatus | null): string {
	const n = status?.activeSessions ?? 0;
	const app = runningApp(status) ?? 'the running app';
	return `This closes ${app} for everyone${n > 1 ? ` (${n} connected)` : ''}. Unsaved work may be lost.`;
}

export const STOP_ARMED_MS = 6000;

/** Ending every session is what gives the host its monitor back. */
export function endLabel(
	status: SessionStatus | null,
	ending: boolean,
	armed: boolean,
): string {
	if (ending) return 'Disconnecting…';
	const n = status?.activeSessions ?? 0;
	if (armed) return `Disconnect all ${n}`;
	return n > 1 ? `Disconnect everyone (${n})` : 'Disconnect everyone';
}

// uuid wins over id so two apps sharing a numeric id still select apart.
const appKey = (app: VibeshineApp) => String(app.uuid ?? app.id);

/** An app button pressed and not yet settled; every app button waits on it. */
export type AppAction = { index: number; kind: 'start' | 'stop' } | null;

export interface AppsView {
	reachable: boolean;
	status: SessionStatus | null;
	pending: AppAction;
	armed: boolean;
}

/** Whether a stop needs a second press: only when it would cut off someone else too. */
export const stopNeedsConfirm = (status: SessionStatus | null): boolean =>
	(status?.activeSessions ?? 0) > 1;

/** An action not settled by then frees the buttons anyway. */
export const ACTION_TIMEOUT_MS = 60_000;

const CONNECTING: readonly string[] = [
	'checking',
	'signaling',
	'connecting',
	'reconnecting',
];

function appButton(app: VibeshineApp, i: number, view: AppsView): string {
	const running = runningApp(view.status);
	const isRunning = running !== null && running === app.name;
	const mine = view.pending?.index === i;
	const label = mine
		? view.pending?.kind === 'start'
			? 'Starting…'
			: 'Stopping…'
		: isRunning
			? view.armed
				? 'Close for everyone'
				: 'Stop'
			: 'Start';
	const disabled =
		!view.reachable ||
		view.pending !== null ||
		appNumericId(app) === null ||
		(!isRunning && running !== null);
	const kind = isRunning ? 'stop' : 'start';
	return (
		`<button type="button" data-vh-act="${i}" data-vh-kind="${kind}"` +
		`${isRunning ? ' class="vibeshine-host__stop"' : ''}${disabled ? ' disabled' : ''}` +
		`${mine ? ' aria-busy="true"' : ''}>${label}</button>`
	);
}

export function appsHtml(
	apps: VibeshineApp[] | null,
	status: 'idle' | 'loading' | 'ok' | 'error',
	selected: VibeshineApp | null,
	view: AppsView = {
		reachable: false,
		status: null,
		pending: null,
		armed: false,
	},
): string {
	const notes: string[] = [];
	if (status === 'loading') notes.push('<p>Loading apps…</p>');
	if (status === 'error') notes.push('<p>Failed to load apps.</p>');
	if (status === 'ok' && !apps?.length)
		notes.push('<p>No apps registered on the host.</p>');

	const running = runningApp(view.status);
	const rows = (apps ?? []).map((app, i) => {
		const isSelected = selected != null && appKey(selected) === appKey(app);
		const isRunning = running !== null && running === app.name;
		const name = esc(String(app.name ?? `app ${i}`));
		// The index, not the id, goes in the DOM: the click handler resolves it
		// against the live atom, so no server string is read back out of markup.
		return (
			`<div class="vibeshine-host__app${isRunning ? ' vibeshine-host__app--running' : ''}">` +
			`<span>${name}${isSelected ? ' ✓' : ''}` +
			`${isRunning ? ' <small class="vibeshine-host__live">● running</small>' : ''}</span>` +
			`${appButton(app, i, view)}</div>`
		);
	});
	return notes.join('') + rows.join('');
}

// The panel frame is HTML from AstroVibeshinePlayer; this fills the badge and the
// app list, and routes each app's start or stop and the refresh.
export function bindVibeshineHost(root: HTMLElement): () => void {
	const q = <T extends HTMLElement>(sel: string) =>
		root.querySelector<T>(sel);
	const badge = q('[data-vh-badge]');
	const error = q('[data-vh-error]');
	const list = q('[data-vh-apps]');
	const refresh = q<HTMLButtonElement>('[data-vh-refresh]');
	const end = q<HTMLButtonElement>('[data-vh-end]');
	let ending = false;
	let endArmed: ReturnType<typeof setTimeout> | null = null;
	const session = q('[data-vh-session]');
	const note = q('[data-vh-stop-note]');
	let armed: ReturnType<typeof setTimeout> | null = null;
	let pending: AppAction = null;
	let pendingTimer: ReturnType<typeof setTimeout> | null = null;
	let setOff = false;

	const paint = () => {
		const host = hostBadge($hostStatus.get());
		if (badge) {
			badge.textContent = host.text;
			badge.className = `vibeshine-host__badge vibeshine-host__badge--${host.up ? 'up' : 'down'}`;
		}
		const err = $controlError.get();
		if (error) {
			error.hidden = !err;
			if (error.textContent !== (err ?? '')) error.textContent = err ?? '';
		}
		const status = $sessionStatus.get();
		if (!status?.appRunning) disarm();
		if (list)
			setRows(
				list,
				appsHtml($apps.get(), $appsStatus.get(), $selectedApp.get(), {
					reachable: host.up,
					status,
					pending,
					armed: armed !== null,
				}),
			);
		if (note) {
			note.hidden = !armed;
			setText(note, armed ? stopWarning(status) : '');
		}
		const viewers = status?.activeSessions ?? 0;
		if (!viewers) disarmEnd();
		if (end) {
			end.disabled = !host.up || ending || viewers === 0;
			setText(end, endLabel(status, ending, endArmed !== null));
		}
		const label = sessionLabel(status);
		if (session) {
			session.hidden = !label;
			setText(session, label ?? '');
		}
	};
	const disarm = () => {
		if (armed) clearTimeout(armed);
		armed = null;
	};
	const settle = () => {
		if (pendingTimer) clearTimeout(pendingTimer);
		pendingTimer = null;
		pending = null;
		paint();
	};
	const begin = (action: NonNullable<AppAction>) => {
		pending = action;
		setOff = false;
		pendingTimer = setTimeout(settle, ACTION_TIMEOUT_MS);
		// Painted now, not on the scheduler, so the button is already disabled for a fast second press.
		paint();
	};

	const disarmEnd = () => {
		if (endArmed) clearTimeout(endArmed);
		endArmed = null;
	};
	const onEnd = (e: MouseEvent) => {
		if (!end || end.disabled || ending || e.detail > 1) return;
		if (stopNeedsConfirm($sessionStatus.get()) && !endArmed) {
			endArmed = setTimeout(() => {
				disarmEnd();
				paint();
			}, STOP_ARMED_MS);
			paint();
			return;
		}
		disarmEnd();
		ending = true;
		paint();
		void endAllSessions().finally(() => {
			ending = false;
			paint();
		});
	};

	const reload = () => {
		void fetchApps();
		void fetchSessionStatus();
	};
	const onAct = (e: MouseEvent) => {
		const btn = (e.target as Element).closest<HTMLButtonElement>(
			'[data-vh-act]',
		);
		// The second half of a double-click is not a second decision.
		if (!btn || btn.disabled || pending || e.detail > 1) return;
		const index = Number(btn.dataset['vhAct']);
		const app = $apps.get()?.[index];
		if (!app) return;
		if (btn.dataset['vhKind'] === 'start') {
			$selectedApp.set(app);
			begin({ index, kind: 'start' });
			requestPlay();
			return;
		}
		if (stopNeedsConfirm($sessionStatus.get()) && !armed) {
			armed = setTimeout(() => {
				disarm();
				paint();
			}, STOP_ARMED_MS);
			paint();
			return;
		}
		disarm();
		begin({ index, kind: 'stop' });
		void closeApp().finally(settle);
	};

	list?.addEventListener('click', onAct);
	refresh?.addEventListener('click', reload);
	end?.addEventListener('click', onEnd);

	const unlisten = listen(
		[
			$hostStatus,
			$controlError,
			$apps,
			$appsStatus,
			$selectedApp,
			$sessionStatus,
		],
		scheduler(paint),
	);
	// A start settles once the player, having set off, lands anywhere but on its way;
	// the idle of a stream it first leaves is not a landing.
	const unlistenPlayer = $playerState.listen((state) => {
		if (pending?.kind !== 'start') return;
		if (CONNECTING.includes(state)) setOff = true;
		else if (setOff || state !== 'idle') settle();
	});
	paint();
	void fetchHostStatus()
		.then((status) => {
			if (status?.reachable) reload();
		})
		.catch(() => null);

	return () => {
		disarm();
		if (pendingTimer) clearTimeout(pendingTimer);
		list?.removeEventListener('click', onAct);
		refresh?.removeEventListener('click', reload);
		end?.removeEventListener('click', onEnd);
		disarmEnd();
		unlisten();
		unlistenPlayer();
	};
}
