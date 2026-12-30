// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
	attachGamepads,
	handleHostMessage,
	SUPPORTED_BUTTONS,
} from './vibeshineGamepad';

interface FakePad {
	index: number;
	id: string;
	mapping: string;
	connected: boolean;
	axes: number[];
	buttons: { pressed: boolean; value: number }[];
	vibrationActuator?: {
		playEffect: ReturnType<typeof vi.fn>;
		reset: ReturnType<typeof vi.fn>;
	};
}

const XBOX = 'Xbox Wireless Controller (STANDARD GAMEPAD Vendor: 045e)';

function fakePad(index: number, over: Partial<FakePad> = {}): FakePad {
	return {
		index,
		id: XBOX,
		mapping: 'standard',
		connected: true,
		axes: [0, 0, 0, 0],
		buttons: Array.from({ length: 17 }, () => ({
			pressed: false,
			value: 0,
		})),
		...over,
	};
}

let pads: (FakePad | null)[];
let now: number;
let frames: Map<number, FrameRequestCallback>;
let nextFrame: number;
let sent: unknown[];
let detach: (() => void) | null;

function frame(advanceMs = 16) {
	now += advanceMs;
	const due = [...frames.values()];
	frames.clear();
	for (const cb of due) cb(now);
}
function take(): Record<string, unknown>[] {
	const out = sent.map((d) => {
		expect(typeof d).toBe('string');
		const m = JSON.parse(d as string) as Record<string, unknown>;
		expect(typeof m.ts).toBe('number');
		const { ts: _ts, ...rest } = m;
		return rest;
	});
	sent.length = 0;
	return out;
}

const identity = {
	gamepadType: 'xbox',
	capabilities: 1,
	supportedButtons: SUPPORTED_BUTTONS,
};
const idle = { buttons: 0, lt: 0, rt: 0, lsX: 0, lsY: 0, rsX: 0, rsY: 0 };

beforeEach(() => {
	pads = [];
	now = 1000;
	frames = new Map();
	nextFrame = 1;
	sent = [];
	vi.spyOn(performance, 'now').mockImplementation(() => now);
	vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
		const id = nextFrame++;
		frames.set(id, cb);
		return id;
	});
	vi.stubGlobal('cancelAnimationFrame', (id: number) => {
		frames.delete(id);
	});
	Object.defineProperty(navigator, 'getGamepads', {
		configurable: true,
		value: () => pads,
	});
	detach = null;
});

afterEach(() => {
	detach?.();
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
	delete (navigator as { getGamepads?: unknown }).getGamepads;
});

const start = () => {
	detach = attachGamepads((d) => sent.push(d));
};

describe('attachGamepads', () => {
	it('does nothing where the browser has no gamepad API', () => {
		delete (navigator as { getGamepads?: unknown }).getGamepads;
		start();
		expect(frames.size).toBe(0);
		detach?.();
		detach = null;
		expect(sent).toHaveLength(0);
	});

	it('connects a pad on the first poll and sends its state', () => {
		pads = [fakePad(0)];
		start();
		expect(sent).toHaveLength(0);
		frame();
		expect(take()).toEqual([
			{ type: 'gamepad_connect', id: 0, ...identity },
			{
				type: 'gamepad_state',
				id: 0,
				activeMask: 1,
				...identity,
				...idle,
			},
		]);
		expect(frames.size).toBe(1);
	});

	it('sends state only when it changes, until the heartbeat is due', () => {
		const p = fakePad(0);
		pads = [p];
		start();
		frame();
		take();
		frame(100);
		frame(100);
		expect(sent).toHaveLength(0);

		p.buttons[0] = { pressed: true, value: 1 };
		p.axes[1] = -1;
		frame(16);
		expect(take()).toEqual([
			{
				type: 'gamepad_state',
				id: 0,
				activeMask: 1,
				...identity,
				...idle,
				buttons: 0x1000,
				lsY: 32767,
			},
		]);

		p.axes[0] = 0.05;
		frame(16);
		expect(sent).toHaveLength(0);
	});

	it('repeats an unchanged state as a heartbeat after 500 ms', () => {
		pads = [fakePad(0)];
		start();
		frame();
		take();
		frame(499);
		expect(sent).toHaveLength(0);
		frame(1);
		expect(take()).toMatchObject([{ type: 'gamepad_state', id: 0 }]);
		frame(499);
		expect(sent).toHaveLength(0);
		frame(1);
		expect(take()).toHaveLength(1);
	});

	it('carries every known pad in activeMask', () => {
		pads = [fakePad(0), null, fakePad(2)];
		start();
		frame();
		expect(take()).toEqual([
			{ type: 'gamepad_connect', id: 0, ...identity },
			{
				type: 'gamepad_state',
				id: 0,
				activeMask: 1,
				...identity,
				...idle,
			},
			{ type: 'gamepad_connect', id: 2, ...identity },
			{
				type: 'gamepad_state',
				id: 2,
				activeMask: 0b101,
				...identity,
				...idle,
			},
		]);
	});

	it('disconnects a pad that disappears from the list', () => {
		pads = [fakePad(0), fakePad(1)];
		start();
		frame();
		take();
		pads = [fakePad(0)];
		frame();
		expect(take()).toEqual([
			{ type: 'gamepad_disconnect', id: 1, activeMask: 1 },
		]);
		frame();
		expect(sent).toHaveLength(0);
	});

	it('disconnects a pad reported as not connected', () => {
		const p = fakePad(0);
		pads = [p];
		start();
		frame();
		take();
		p.connected = false;
		frame();
		expect(take()).toEqual([
			{ type: 'gamepad_disconnect', id: 0, activeMask: 0 },
		]);
	});

	it('disconnects on gamepaddisconnected, once', () => {
		pads = [fakePad(0)];
		start();
		frame();
		take();
		const e = new Event('gamepaddisconnected');
		Object.assign(e, { gamepad: { index: 0 } });
		window.dispatchEvent(e);
		expect(take()).toEqual([
			{ type: 'gamepad_disconnect', id: 0, activeMask: 0 },
		]);
		pads = [];
		frame();
		expect(sent).toHaveLength(0);
	});

	it('reconnects a pad that comes back', () => {
		pads = [fakePad(0)];
		start();
		frame();
		pads = [];
		frame();
		take();
		pads = [fakePad(0)];
		frame();
		expect(take().map((m) => m.type)).toEqual([
			'gamepad_connect',
			'gamepad_state',
		]);
	});

	it('ignores non-standard mappings and indexes past 15', () => {
		pads = [fakePad(0, { mapping: '' })];
		pads[16] = fakePad(16);
		start();
		frame();
		frame(600);
		expect(sent).toHaveLength(0);
	});

	it('disconnects every pad and stops polling on detach', () => {
		pads = [fakePad(0), fakePad(3)];
		start();
		frame();
		take();
		detach?.();
		detach = null;
		expect(take()).toEqual([
			{ type: 'gamepad_disconnect', id: 0, activeMask: 0b1000 },
			{ type: 'gamepad_disconnect', id: 3, activeMask: 0 },
		]);
		expect(frames.size).toBe(0);
		frame(1000);
		const e = new Event('gamepaddisconnected');
		Object.assign(e, { gamepad: { index: 3 } });
		window.dispatchEvent(e);
		window.dispatchEvent(new Event('gamepadconnected'));
		expect(frames.size).toBe(0);
		expect(sent).toHaveLength(0);
	});

	it('stops a held host rumble on detach', () => {
		const actuator = {
			effects: ['dual-rumble'],
			playEffect: vi.fn().mockResolvedValue('complete'),
			reset: vi.fn().mockResolvedValue('complete'),
		};
		pads = [fakePad(0, { vibrationActuator: actuator })];
		start();
		frame();
		handleHostMessage(
			JSON.stringify({
				type: 'gamepad_feedback',
				event: 'rumble',
				id: 0,
				lowfreq: 65535,
				highfreq: 0,
			}),
		);
		expect(actuator.playEffect).toHaveBeenCalledTimes(1);
		expect(actuator.reset).not.toHaveBeenCalled();
		detach?.();
		detach = null;
		expect(actuator.reset).toHaveBeenCalledTimes(1);
	});
});
