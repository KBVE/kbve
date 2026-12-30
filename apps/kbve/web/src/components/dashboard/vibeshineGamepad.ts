/** Gamepads to the host over the `input` data channel as Moonlight-shaped JSON. */

import type { InputSend } from './vibeshineInput';

export interface PadLike {
	index: number;
	id: string;
	mapping: string;
	axes: readonly number[];
	buttons: readonly { pressed: boolean; value: number }[];
}

export interface PadState {
	buttons: number;
	lt: number;
	rt: number;
	lsX: number;
	lsY: number;
	rsX: number;
	rsY: number;
}

export type PadKind = 'xbox' | 'playstation' | 'nintendo' | 'unknown';

const MAX_PADS = 16;
const DEADZONE = 0.08;
const HEARTBEAT_MS = 500;
const CAP_ANALOG_TRIGGERS = 0x01;

/** Standard-mapping button index to Moonlight button flag. */
const BUTTON_FLAGS: readonly number[] = [
	0x1000, // A
	0x2000, // B
	0x4000, // X
	0x8000, // Y
	0x0100, // LB
	0x0200, // RB
	0, // LT, sent as an analog trigger
	0, // RT
	0x0020, // back
	0x0010, // start
	0x0040, // left stick
	0x0080, // right stick
	0x0001, // dpad up
	0x0002, // dpad down
	0x0004, // dpad left
	0x0008, // dpad right
	0x0400, // home
];

export const SUPPORTED_BUTTONS = BUTTON_FLAGS.reduce((m, f) => m | f, 0);

export function deadzone(v: number, zone = DEADZONE): number {
	if (!Number.isFinite(v)) return 0;
	const a = Math.abs(v);
	if (a <= zone) return 0;
	return Math.sign(v) * Math.min(1, (a - zone) / (1 - zone));
}

const toStick = (v: number) => Math.round(deadzone(v) * 32767);
const toTrigger = (v: number) =>
	Math.round(Math.min(1, Math.max(0, Number.isFinite(v) ? v : 0)) * 255);

export function padKind(id: string): PadKind {
	const s = id.toLowerCase();
	if (/xbox|xinput|045e/.test(s)) return 'xbox';
	if (/playstation|dualshock|dualsense|054c/.test(s)) return 'playstation';
	if (/nintendo|switch|joy-con|057e/.test(s)) return 'nintendo';
	return 'unknown';
}

export function readPad(pad: PadLike): PadState {
	let buttons = 0;
	pad.buttons.forEach((b, i) => {
		const flag = BUTTON_FLAGS[i];
		if (flag && (b.pressed || b.value > 0.5)) buttons |= flag;
	});
	const axis = (i: number) => pad.axes[i] ?? 0;
	const trigger = (i: number) => {
		const b = pad.buttons[i];
		return b ? toTrigger(b.value || (b.pressed ? 1 : 0)) : 0;
	};
	// DOM sticks are +y down; Moonlight's are +y up.
	return {
		buttons,
		lt: trigger(6),
		rt: trigger(7),
		lsX: toStick(axis(0)),
		lsY: toStick(-axis(1)),
		rsX: toStick(axis(2)),
		rsY: toStick(-axis(3)),
	};
}

export function sameState(a: PadState | undefined, b: PadState): boolean {
	return (
		!!a &&
		a.buttons === b.buttons &&
		a.lt === b.lt &&
		a.rt === b.rt &&
		a.lsX === b.lsX &&
		a.lsY === b.lsY &&
		a.rsX === b.rsX &&
		a.rsY === b.rsY
	);
}

function identity(pad: PadLike) {
	return {
		gamepadType: padKind(pad.id),
		capabilities: CAP_ANALOG_TRIGGERS,
		supportedButtons: SUPPORTED_BUTTONS,
	};
}

export function gamepadConnectMessage(pad: PadLike): Record<string, unknown> {
	return { type: 'gamepad_connect', id: pad.index, ...identity(pad) };
}

/** Carries the connect fields too: the channel is unreliable and the host treats a state from an unknown pad as its arrival. */
export function gamepadStateMessage(
	id: number,
	pad: PadLike,
	activeMask = 1 << id,
): Record<string, unknown> {
	return {
		type: 'gamepad_state',
		id,
		activeMask,
		...identity(pad),
		...readPad(pad),
	};
}

export function gamepadDisconnectMessage(
	id: number,
	activeMask: number,
): Record<string, unknown> {
	return { type: 'gamepad_disconnect', id, activeMask };
}

/** Starts sending every standard-mapped pad and returns the function that stops it. */
export function attachGamepads(send: InputSend): () => void {
	if (typeof navigator === 'undefined' || !navigator.getGamepads)
		return () => {};

	const known = new Map<number, { state?: PadState; sentAt: number }>();
	let raf = 0;

	const json = (msg: Record<string, unknown>) =>
		send(JSON.stringify({ ...msg, ts: performance.now() }));
	const mask = () => {
		let m = 0;
		for (const id of known.keys()) m |= 1 << id;
		return m;
	};
	const drop = (id: number) => {
		if (!known.delete(id)) return;
		json(gamepadDisconnectMessage(id, mask()));
	};

	const poll = () => {
		raf = requestAnimationFrame(poll);
		const now = performance.now();
		const seen = new Set<number>();
		for (const pad of navigator.getGamepads()) {
			if (!pad || !pad.connected || pad.index >= MAX_PADS) continue;
			if (pad.mapping !== 'standard') continue;
			seen.add(pad.index);
			let entry = known.get(pad.index);
			if (!entry) {
				entry = { sentAt: 0 };
				known.set(pad.index, entry);
				json(gamepadConnectMessage(pad));
			}
			const state = readPad(pad);
			if (
				sameState(entry.state, state) &&
				now - entry.sentAt < HEARTBEAT_MS
			)
				continue;
			entry.state = state;
			entry.sentAt = now;
			json(gamepadStateMessage(pad.index, pad, mask()));
		}
		for (const id of [...known.keys()]) if (!seen.has(id)) drop(id);
	};
	const onDisconnected = (e: GamepadEvent) => drop(e.gamepad.index);
	const onConnected = () => {
		if (!raf) raf = requestAnimationFrame(poll);
	};

	window.addEventListener('gamepadconnected', onConnected);
	window.addEventListener('gamepaddisconnected', onDisconnected);
	raf = requestAnimationFrame(poll);

	return () => {
		if (raf) cancelAnimationFrame(raf);
		raf = 0;
		window.removeEventListener('gamepadconnected', onConnected);
		window.removeEventListener('gamepaddisconnected', onDisconnected);
		for (const id of [...known.keys()]) drop(id);
		stopHostFeedback();
	};
}

export type HostFeedback =
	| { event: 'rumble'; id: number; low: number; high: number }
	| { event: 'rumble_triggers'; id: number; left: number; right: number }
	| {
			event: 'motion_event_state';
			id: number;
			motionType: number;
			reportRate: number;
	  };

export interface Rumble {
	low: number;
	high: number;
	left: number;
	right: number;
}

export interface ActuatorLike {
	effects?: readonly string[];
	playEffect(type: string, params: Record<string, number>): Promise<unknown>;
	reset(): Promise<unknown>;
}

/** Host rumble magnitudes are uint16. */
export function rumbleScale(v: unknown): number {
	const n = typeof v === 'number' ? v : Number(v);
	if (!Number.isFinite(n) || n <= 0) return 0;
	return Math.min(1, n / 65535);
}

const finiteInt = (v: unknown) => {
	const n = typeof v === 'number' ? v : Number(v);
	return Number.isFinite(n) ? Math.trunc(n) : NaN;
};

export function parseHostMessage(
	data: string | ArrayBuffer,
): HostFeedback | null {
	let text: string;
	try {
		text = typeof data === 'string' ? data : new TextDecoder().decode(data);
	} catch {
		return null;
	}
	let msg: unknown;
	try {
		msg = JSON.parse(text);
	} catch {
		return null;
	}
	if (!msg || typeof msg !== 'object') return null;
	const m = msg as Record<string, unknown>;
	if (m.type !== 'gamepad_feedback') return null;
	const id = finiteInt(m.id);
	if (!(id >= 0 && id < MAX_PADS)) return null;
	switch (m.event) {
		case 'rumble':
			return {
				event: 'rumble',
				id,
				low: rumbleScale(m.lowfreq),
				high: rumbleScale(m.highfreq),
			};
		case 'rumble_triggers':
			return {
				event: 'rumble_triggers',
				id,
				left: rumbleScale(m.left),
				right: rumbleScale(m.right),
			};
		case 'motion_event_state':
			return {
				event: 'motion_event_state',
				id,
				motionType: finiteInt(m.motionType),
				reportRate: finiteInt(m.reportRate),
			};
		default:
			return null;
	}
}

// Chrome caps a haptic effect at 5s; a held rumble is replayed before it lapses.
export const RUMBLE_MS = 5000;
const RUMBLE_REFRESH_MS = 4000;

/** The one effect that renders a pad's rumble, or null when it should stop. */
export function rumbleEffect(
	r: Rumble,
	triggers: boolean,
): { type: string; params: Record<string, number> } | null {
	const body = { strongMagnitude: r.low, weakMagnitude: r.high };
	if (triggers && (r.left > 0 || r.right > 0))
		return {
			type: 'trigger-rumble',
			params: {
				duration: RUMBLE_MS,
				...body,
				leftTrigger: r.left,
				rightTrigger: r.right,
			},
		};
	if (r.low > 0 || r.high > 0)
		return {
			type: 'dual-rumble',
			params: { duration: RUMBLE_MS, ...body },
		};
	return null;
}

function actuatorOf(pad: unknown): ActuatorLike | null {
	const a = (pad as { vibrationActuator?: ActuatorLike | null } | null)
		?.vibrationActuator;
	return a && typeof a.playEffect === 'function' ? a : null;
}

type HeldRumble = Rumble & { timer?: ReturnType<typeof setTimeout> };
const rumbles = new Map<number, HeldRumble>();

function padAt(id: number): unknown {
	if (typeof navigator === 'undefined' || !navigator.getGamepads) return null;
	try {
		return navigator.getGamepads()[id] ?? null;
	} catch {
		return null;
	}
}

function playRumble(id: number): void {
	const r = rumbles.get(id);
	if (!r) return;
	if (r.timer) clearTimeout(r.timer);
	r.timer = undefined;
	const actuator = actuatorOf(padAt(id));
	if (!actuator) {
		rumbles.delete(id);
		return;
	}
	const triggers = !!actuator.effects?.includes('trigger-rumble');
	const effect = rumbleEffect(r, triggers);
	const swallow = () => {};
	try {
		if (!effect) {
			rumbles.delete(id);
			if (typeof actuator.reset === 'function')
				actuator.reset().catch(swallow);
			return;
		}
		actuator.playEffect(effect.type, effect.params).catch(swallow);
	} catch {
		rumbles.delete(id);
		return;
	}
	r.timer = setTimeout(() => playRumble(id), RUMBLE_REFRESH_MS);
}

/** Applies one host message from the `input` channel; motion requests are ignored as browsers expose no gamepad IMU. */
export function handleHostMessage(data: string | ArrayBuffer): void {
	const msg = parseHostMessage(data);
	if (!msg || msg.event === 'motion_event_state') return;
	const r = rumbles.get(msg.id) ?? { low: 0, high: 0, left: 0, right: 0 };
	if (msg.event === 'rumble') {
		r.low = msg.low;
		r.high = msg.high;
	} else {
		r.left = msg.left;
		r.right = msg.right;
	}
	rumbles.set(msg.id, r);
	playRumble(msg.id);
}

/** Stops every rumble this module started. */
export function stopHostFeedback(): void {
	for (const [id, r] of rumbles) {
		r.low = r.high = r.left = r.right = 0;
		playRumble(id);
	}
}
