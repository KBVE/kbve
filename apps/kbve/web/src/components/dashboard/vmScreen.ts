import type RFB from '@novnc/novnc';
import { $auth } from '@kbve/droid/state/auth';
import type { VncSession } from '@kbve/proto/vm-schema';
import { finder, setText } from './binder';
import { sessionToken } from './sessionFetch';
import { reasonOf, ticketed, vmService as vs } from './vmService';

const POLL_MS = 1500;
const MISSES_SHOWN = 3;

export interface Screen {
	name: string;
	/** The signed-in user who opened it; anyone else closes it. */
	owner: string;
	/** Fresh for each connection, so a dead one's id is never taken for it. */
	id: string;
	phase: 'connecting' | 'live' | 'ended';
	why: string;
	note: string;
	info: VncSession | null;
	/** The server lets this viewer's input through. */
	driving: boolean;
	/** This viewer chose only to watch, whatever the server allows. */
	handsOff: boolean;
	/** Control was asked for here, so gaining it may take the keyboard. */
	wantsKeys: boolean;
	/** At the last ask, the server let this viewer watch the machine but not drive it. */
	barred: boolean;
	/** A take is on its way to the server. */
	taking: boolean;
	/** The server took an ask that no poll has settled yet. */
	awaiting: boolean;
	/** The choice to just watch from before the last ask, for a refusal to put back. */
	watchedBefore: boolean;
	rfb?: RFB;
	ws?: WebSocket;
	polls: number;
	/** Polls in a row that could not read the control state. */
	misses: number;
	timer?: number;
}

const asking = (s: Screen) => s.info?.pending?.requester_viewer_id === s.id;

interface NoVncInput {
	_keyboard?: { ungrab(): void; grab(): void };
	_mouseButtonMask?: number;
	_mousePos?: { x?: number; y?: number };
	_sendMouse?(x: number, y: number, mask: number): void;
}

/** Lets go of every key noVNC holds down, and with `mouse` its buttons; must run while input still passes. */
function letGo(rfb: RFB, opts: { regrab: boolean; mouse: boolean }) {
	const n = rfb as unknown as NoVncInput;
	n._keyboard?.ungrab();
	if (opts.regrab) n._keyboard?.grab();
	if (!opts.mouse || !n._mouseButtonMask) return;
	n._mouseButtonMask = 0;
	n._sendMouse?.(n._mousePos?.x ?? 0, n._mousePos?.y ?? 0, 0);
}

const hasInput = (s: Screen) => s.phase === 'live' && s.driving && !s.handsOff;

export async function screenUrl(token: string, name: string, id: string): Promise<URL> {
	const path = `/dashboard/vm/vnc/${encodeURIComponent(name)}`;
	const url = new URL(await ticketed(token, path), location.href);
	url.protocol = url.protocol.replace('http', 'ws');
	url.searchParams.set('viewer_id', id);
	return url;
}

export function endText(reason: string, wasLive: boolean): string {
	if (reason) return reason;
	return wasLive
		? 'The connection to the screen was lost.'
		: 'The screen could not be opened: the server refused it or did not answer.';
}

/** Who has control and who is asking: a note lasts until this changes. */
const standing = (s: Screen) =>
	`${s.info?.controller_viewer_id ?? ''}:${s.info?.pending?.requester_viewer_id ?? ''}`;

function controlText(s: Screen, info: VncSession): string {
	if (asking(s)) return 'Asked for control. You get it in a few seconds unless it is refused.';
	if (s.driving && info.pending)
		return 'Someone else is asking for control and gets it in a few seconds.';
	if (!s.driving)
		return `${s.barred ? 'You may only watch this machine.' : 'Watching.'} ${info.has_primary ? 'Someone else' : 'Nobody'} has control.`;
	const others = info.viewers - 1;
	const crowd = others > 0 ? ` ${others} other ${others === 1 ? 'viewer' : 'viewers'} connected.` : '';
	return `${s.handsOff ? 'Watching. Your keys and mouse are off.' : 'You have control.'}${crowd}`;
}

export function screenText(s: Screen): string {
	if (s.phase === 'ended') return s.why;
	if (s.phase === 'connecting') return 'Connecting…';
	if (s.misses >= MISSES_SHOWN) return 'Connected. Cannot read control state.';
	if (!s.info) return 'Connected. Checking who has control…';
	const text = controlText(s, s.info);
	return s.note ? `${s.note} ${text}` : text;
}

export function bindScreen(
	root: HTMLElement,
	token: () => Promise<string | null> = sessionToken,
): () => void {
	const panel = root.querySelector<HTMLElement>('[data-vm-screen]');
	const stage = root.querySelector<HTMLElement>('[data-vm-screen-stage]');
	if (!panel || !stage) return () => {};
	const $ = finder(panel);
	const button = (what: string) => $<HTMLButtonElement>(`[data-vm-screen-do="${what}"]`)!;

	let screen: Screen | null = null;

	const paint = () => {
		panel.hidden = !screen;
		const s = screen;
		if (!s) return;
		const live = s.phase === 'live';
		setText($('[data-vm-screen-title]'), s.name);
		setText($('[data-vm-screen-text]'), screenText(s));
		button('retry').hidden = s.phase !== 'ended';
		button('keep').hidden = !(live && s.driving && s.info?.pending);
		button('drive').hidden = !live || !s.info;
		setText(
			button('drive'),
			hasInput(s) ? 'Just watch' : asking(s) ? 'Asking…' : 'Take control',
		);
		button('cad').disabled = !hasInput(s);
		button('full').hidden = !document.fullscreenEnabled;
		setText(
			button('full'),
			document.fullscreenElement === panel ? 'Exit fullscreen' : 'Fullscreen',
		);
	};

	const applyInput = (s: Screen) => {
		const viewOnly = !hasInput(s);
		if (!s.rfb || s.rfb.viewOnly === viewOnly) return;
		// noVNC's viewOnly setter lets held keys go only after it has started dropping input.
		if (viewOnly) letGo(s.rfb, { regrab: false, mouse: true });
		s.rfb.viewOnly = viewOnly;
		if (viewOnly || !s.wantsKeys) return;
		s.wantsKeys = false;
		const at = document.activeElement;
		if (at === panel || at === button('drive') || stage.contains(at))
			s.rfb.focus({ preventScroll: true });
	};

	// The proxy drops a watcher's frame requests, so on gaining control none is
	// outstanding and the picture would stand still. Control can also leave and
	// return between polls, so a driver asks again on every poll, incrementally.
	const askForFrame = (s: Screen, incremental: boolean) => {
		const canvas = stage.querySelector('canvas');
		if (!canvas || s.ws?.readyState !== WebSocket.OPEN) return;
		const msg = new DataView(new ArrayBuffer(10));
		msg.setUint8(0, 3);
		msg.setUint8(1, incremental ? 1 : 0);
		msg.setUint16(6, canvas.width);
		msg.setUint16(8, canvas.height);
		s.ws.send(msg.buffer);
	};

	const poll = async (s: Screen) => {
		window.clearTimeout(s.timer);
		const turn = ++s.polls;
		const info = await vs.getVNCSessionInfo(s.name);
		if (screen !== s || s.phase !== 'live' || s.polls !== turn) return;
		s.timer = window.setTimeout(() => void poll(s), POLL_MS);
		if (!info) {
			if (++s.misses === MISSES_SHOWN) {
				// Control may have moved unseen, so input waits for a poll that can say.
				s.driving = false;
				applyInput(s);
				paint();
			}
			return;
		}
		s.misses = 0;
		const asked = asking(s) || s.awaiting;
		const drove = s.driving;
		const stood = standing(s);
		s.info = info;
		s.driving = info.controller_viewer_id === s.id;
		// The proxy keeps an ask past its requester leaving, and past its promotion.
		const by = info.pending?.requester_viewer_id;
		if (
			by !== undefined &&
			(!info.viewers_list.some((v) => v.viewer_id === by) || (s.driving && by === s.id))
		)
			s.info = { ...info, pending: null };
		if (s.driving) s.barred = false;
		if (s.driving || asking(s)) s.awaiting = false;
		if (standing(s) !== stood) s.note = '';
		if (!s.driving && asked && !asking(s)) {
			s.awaiting = false;
			s.note = 'Control was refused.';
			s.handsOff = s.watchedBefore;
			s.wantsKeys = false;
		}
		if (s.driving) askForFrame(s, drove);
		applyInput(s);
		paint();
	};

	const end = (s: Screen, why: string) => {
		if (screen !== s || s.phase === 'ended') return;
		window.clearTimeout(s.timer);
		s.phase = 'ended';
		s.why = why;
		s.rfb = undefined;
		if (stage.contains(document.activeElement)) panel.focus();
		paint();
	};

	// A browser hides why a socket was refused, so the same check is asked over HTTP.
	const explain = async (s: Screen, t: string) => {
		const why = await vs.vncRefusal(t, s.name);
		if (!why || screen !== s) return;
		s.why = `The screen could not be opened: ${why}.`;
		paint();
	};

	const drop = () => {
		const s = screen;
		screen = null;
		if (!s) return;
		window.clearTimeout(s.timer);
		s.rfb?.disconnect();
	};

	/** `ask`: control was asked for, so ask again on the new connection. */
	const open = async (name: string, ask = false) => {
		drop();
		const s: Screen = (screen = {
			name,
			owner: $auth.get().id,
			id: crypto.randomUUID(),
			phase: 'connecting',
			why: '',
			note: '',
			info: null,
			driving: false,
			handsOff: false,
			wantsKeys: ask,
			barred: false,
			taking: false,
			awaiting: false,
			watchedBefore: false,
			polls: 0,
			misses: 0,
		});
		const gone = () => screen !== s;
		paint();
		panel.focus();
		try {
			const { default: Client } = await import('@novnc/novnc');
			if (gone()) return;
			const t = await token();
			if (gone()) return;
			if (!t) throw new Error('your session could not be read');
			const url = await screenUrl(t, name, s.id);
			if (gone()) return;

			const ws = (s.ws = new WebSocket(url));
			// noVNC's own disconnect event leaves out the server's reason.
			ws.addEventListener('close', (e) => {
				const refused = s.phase === 'connecting' && !e.reason;
				end(s, endText(e.reason, s.phase === 'live'));
				if (refused) void explain(s, t);
			});
			const rfb = (s.rfb = new Client(stage, ws));
			rfb.viewOnly = true;
			rfb.scaleViewport = true;
			rfb.addEventListener('connect', () => {
				if (gone()) return;
				s.phase = 'live';
				paint();
				void poll(s).then(() => {
					if (ask && !gone() && s.info && !s.driving) void drive(s);
				});
				// A watcher is sent the handshake and the picture as one message, and
				// noVNC stops reading after the handshake until another one comes.
				setTimeout(() =>
					ws.dispatchEvent(new MessageEvent('message', { data: new ArrayBuffer(0) })),
				);
			});
			rfb.addEventListener('securityfailure', (e) =>
				end(s, endText((e as CustomEvent).detail?.reason ?? '', false)),
			);
			rfb.addEventListener('credentialsrequired', () => {
				end(s, 'The screen asks for a password, which this page cannot give.');
				rfb.disconnect();
			});
			rfb.addEventListener('disconnect', () => end(s, endText('', s.phase === 'live')));
		} catch (e) {
			s.ws?.close();
			end(s, `Could not open the screen: ${reasonOf(e)}.`);
		}
	};

	const close = () => {
		const name = screen?.name;
		drop();
		if (document.fullscreenElement === panel) void document.exitFullscreen().catch(() => {});
		paint();
		if (!name) return;
		Array.from(root.querySelectorAll<HTMLElement>('[data-vm-action="open"]'))
			.find((b) => b.dataset['vmName'] === name)
			?.focus();
	};

	const drive = async (s: Screen) => {
		if (asking(s) || (s.taking && !s.driving)) return;
		s.note = '';
		const watched = s.handsOff;
		if (!s.driving) s.watchedBefore = watched;
		s.handsOff = hasInput(s);
		s.wantsKeys = !s.handsOff;
		applyInput(s);
		paint();
		if (s.handsOff || s.driving) return;
		s.taking = true;
		const { ok, status, why } = await vs.vncControl(s.name, 'take', s.id);
		let refusal: string | null = why;
		if (status === 403) {
			// A 403 can also mean watching is no longer allowed.
			const t = await token();
			refusal = (t ? await vs.vncRefusal(t, s.name) : null) ?? why;
		}
		s.taking = false;
		if (screen !== s || s.phase !== 'live') return;
		if (!ok && !s.driving) {
			// The proxy fixes what a connection may do when it joins, so control
			// granted since then needs a new one.
			if (s.barred && status === 200) return void open(s.name, true);
			if (status === 403) s.barred = !refusal;
			if (status !== 403 || refusal)
				s.note = `Could not ask for control${refusal ? `: ${refusal}` : ''}.`;
			s.handsOff = watched;
			s.wantsKeys = false;
			applyInput(s);
		}
		if (ok) s.barred = false;
		if (ok && !s.driving) s.awaiting = true;
		paint();
		void poll(s);
	};

	const keep = async (s: Screen) => {
		panel.focus();
		s.note = '';
		const stood = standing(s);
		const ok = (await vs.vncControl(s.name, 'deny', s.id)).ok;
		if (screen !== s || s.phase !== 'live') return;
		if (!ok && standing(s) === stood) s.note = 'Could not refuse: control may still pass to them.';
		paint();
		void poll(s);
	};

	const fullscreen = () =>
		void (
			document.fullscreenElement === panel
				? document.exitFullscreen()
				: panel.requestFullscreen()
		).catch(() => {});

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const card = t.closest<HTMLButtonElement>('[data-vm-action="open"]');
		if (card) {
			if (!card.disabled) void open(card.dataset['vmName']!);
			return;
		}
		const what = t.closest<HTMLElement>('[data-vm-screen-do]')?.dataset['vmScreenDo'];
		if (!what || !screen) return;
		if (what === 'close') close();
		else if (what === 'retry') void open(screen.name);
		else if (what === 'drive') void drive(screen);
		else if (what === 'keep') void keep(screen);
		else if (what === 'full') fullscreen();
		else if (what === 'cad') {
			screen.rfb?.sendCtrlAltDel();
			screen.rfb?.focus({ preventScroll: true });
		}
	};

	// noVNC swallows every key, Tab included, so this is the keyboard's way out.
	const onStageKey = (e: KeyboardEvent) => {
		if (!(e.ctrlKey && e.altKey && e.shiftKey && e.code === 'KeyQ')) return;
		e.preventDefault();
		e.stopPropagation();
		(button('drive').hidden ? button('close') : button('drive')).focus();
	};

	// noVNC hears key-ups only on its canvas, so focus leaving it would leave keys held.
	const onStageBlur = (e: FocusEvent) => {
		if (stage.contains(e.relatedTarget as Node | null)) return;
		if (screen?.rfb && !screen.rfb.viewOnly) letGo(screen.rfb, { regrab: true, mouse: false });
	};

	root.addEventListener('click', onClick);
	stage.addEventListener('keydown', onStageKey, true);
	stage.addEventListener('focusout', onStageBlur);
	document.addEventListener('fullscreenchange', paint);
	const offAuth = vs.$authState.listen((a) => {
		if (a === 'unauthenticated' || a === 'forbidden') close();
	});
	const offUser = $auth.listen(({ tone, id }) => {
		if (screen && tone !== 'loading' && (tone !== 'auth' || id !== screen.owner)) close();
	});
	paint();

	return () => {
		root.removeEventListener('click', onClick);
		stage.removeEventListener('keydown', onStageKey, true);
		stage.removeEventListener('focusout', onStageBlur);
		document.removeEventListener('fullscreenchange', paint);
		offAuth();
		offUser();
		drop();
		paint();
	};
}
