import { afterEach, describe, expect, it, vi } from 'vitest';
import {
	RUMBLE_MS,
	SUPPORTED_BUTTONS,
	type ActuatorLike,
	deadzone,
	gamepadDisconnectMessage,
	gamepadStateMessage,
	handleHostMessage,
	padKind,
	parseHostMessage,
	readPad,
	rumbleEffect,
	rumbleScale,
	sameState,
	stopHostFeedback,
	type PadLike,
} from './vibeshineGamepad';

function pad(
	pressed: number[] = [],
	axes: number[] = [0, 0, 0, 0],
	values: Record<number, number> = {},
): PadLike {
	return {
		index: 0,
		id: 'Xbox Wireless Controller (STANDARD GAMEPAD Vendor: 045e)',
		mapping: 'standard',
		axes,
		buttons: Array.from({ length: 17 }, (_, i) => ({
			pressed: pressed.includes(i),
			value: values[i] ?? (pressed.includes(i) ? 1 : 0),
		})),
	};
}

describe('readPad buttons', () => {
	it('maps standard buttons to Moonlight flags', () => {
		const cases: [number, number][] = [
			[0, 0x1000],
			[1, 0x2000],
			[2, 0x4000],
			[3, 0x8000],
			[4, 0x0100],
			[5, 0x0200],
			[8, 0x0020],
			[9, 0x0010],
			[10, 0x0040],
			[11, 0x0080],
			[12, 0x0001],
			[13, 0x0002],
			[14, 0x0004],
			[15, 0x0008],
			[16, 0x0400],
		];
		for (const [i, flag] of cases)
			expect(readPad(pad([i])).buttons).toBe(flag);
	});

	it('combines held buttons and leaves triggers out of the mask', () => {
		expect(readPad(pad([0, 3, 12, 6, 7])).buttons).toBe(
			0x1000 | 0x8000 | 0x0001,
		);
	});

	it('advertises every mapped button', () => {
		expect(SUPPORTED_BUTTONS).toBe(0xf7ff);
	});
});

describe('readPad sticks and triggers', () => {
	it('scales sticks to int16 with y flipped to up-positive', () => {
		const s = readPad(pad([], [1, -1, -1, 1]));
		expect(s).toMatchObject({
			lsX: 32767,
			lsY: 32767,
			rsX: -32767,
			rsY: -32767,
		});
	});

	it('scales triggers to 0..255', () => {
		const s = readPad(pad([], undefined, { 6: 1, 7: 0.5 }));
		expect(s.lt).toBe(255);
		expect(s.rt).toBe(128);
	});

	it('treats a pressed digital trigger as full', () => {
		const p = pad([6], undefined, { 6: 0 });
		expect(readPad(p).lt).toBe(255);
	});

	it('zeroes drift inside the deadzone and rescales past it', () => {
		expect(readPad(pad([], [0.05, -0.07, 0.02, 0])).lsX).toBe(0);
		expect(deadzone(0.08)).toBe(0);
		expect(deadzone(-0.54)).toBeCloseTo(-0.5, 5);
		expect(deadzone(1.2)).toBe(1);
		expect(deadzone(Number.NaN)).toBe(0);
	});
});

describe('sameState', () => {
	it('detects changes and ignores noise inside the deadzone', () => {
		const a = readPad(pad());
		expect(sameState(undefined, a)).toBe(false);
		expect(sameState(a, readPad(pad([], [0.03, 0.03, 0, 0])))).toBe(true);
		expect(sameState(a, readPad(pad([0])))).toBe(false);
		expect(sameState(a, readPad(pad([], [0.5, 0, 0, 0])))).toBe(false);
		expect(sameState(a, readPad(pad([], undefined, { 7: 0.2 })))).toBe(
			false,
		);
	});
});

describe('messages', () => {
	it('builds the host gamepad_state shape', () => {
		const msg = gamepadStateMessage(
			2,
			pad([0], [0, 1, 0, 0], { 6: 1 }),
			0b101,
		);
		expect(msg).toEqual({
			type: 'gamepad_state',
			id: 2,
			activeMask: 0b101,
			gamepadType: 'xbox',
			capabilities: 0x01,
			supportedButtons: SUPPORTED_BUTTONS,
			buttons: 0x1000,
			lt: 255,
			rt: 0,
			lsX: 0,
			lsY: -32767,
			rsX: 0,
			rsY: 0,
		});
	});

	it('defaults activeMask to the pad itself', () => {
		expect(gamepadStateMessage(3, pad()).activeMask).toBe(0b1000);
	});

	it('builds gamepad_disconnect', () => {
		expect(gamepadDisconnectMessage(1, 0b1)).toEqual({
			type: 'gamepad_disconnect',
			id: 1,
			activeMask: 1,
		});
	});

	it('names the pad family from its id', () => {
		expect(padKind('DualSense Wireless Controller (Vendor: 054c)')).toBe(
			'playstation',
		);
		expect(padKind('Pro Controller (Vendor: 057e)')).toBe('nintendo');
		expect(padKind('Generic USB Joystick')).toBe('unknown');
	});
});

const feedback = (fields: Record<string, unknown>) =>
	JSON.stringify({ type: 'gamepad_feedback', id: 0, ...fields });

describe('parseHostMessage', () => {
	it('reads rumble as 0..1 magnitudes', () => {
		expect(
			parseHostMessage(
				feedback({
					id: 1,
					event: 'rumble',
					lowfreq: 65535,
					highfreq: 32768,
				}),
			),
		).toEqual({ event: 'rumble', id: 1, low: 1, high: 32768 / 65535 });
	});

	it('reads trigger rumble and motion requests', () => {
		expect(
			parseHostMessage(
				feedback({ event: 'rumble_triggers', left: 0, right: 65535 }),
			),
		).toEqual({ event: 'rumble_triggers', id: 0, left: 0, right: 1 });
		expect(
			parseHostMessage(
				feedback({
					event: 'motion_event_state',
					motionType: 2,
					reportRate: 100,
				}),
			),
		).toEqual({
			event: 'motion_event_state',
			id: 0,
			motionType: 2,
			reportRate: 100,
		});
	});

	it('decodes binary frames', () => {
		const buf = new TextEncoder().encode(
			feedback({ event: 'rumble', lowfreq: 0, highfreq: 0 }),
		).buffer as ArrayBuffer;
		expect(parseHostMessage(buf)).toMatchObject({
			event: 'rumble',
			low: 0,
		});
	});

	it('rejects anything else', () => {
		expect(parseHostMessage('not json')).toBeNull();
		expect(parseHostMessage('null')).toBeNull();
		expect(parseHostMessage('{"type":"latency"}')).toBeNull();
		expect(parseHostMessage(feedback({ event: 'led' }))).toBeNull();
		expect(
			parseHostMessage(feedback({ id: 16, event: 'rumble' })),
		).toBeNull();
		expect(
			parseHostMessage(feedback({ id: -1, event: 'rumble' })),
		).toBeNull();
	});
});

describe('rumble scaling', () => {
	it('clamps uint16 to 0..1', () => {
		expect(rumbleScale(0)).toBe(0);
		expect(rumbleScale(65535)).toBe(1);
		expect(rumbleScale(70000)).toBe(1);
		expect(rumbleScale(-5)).toBe(0);
		expect(rumbleScale('x')).toBe(0);
		expect(rumbleScale(undefined)).toBe(0);
	});

	it('picks dual-rumble, trigger-rumble or stop', () => {
		const still = { low: 0, high: 0, left: 0, right: 0 };
		expect(rumbleEffect(still, true)).toBeNull();
		expect(rumbleEffect({ ...still, low: 0.5 }, true)).toEqual({
			type: 'dual-rumble',
			params: {
				duration: RUMBLE_MS,
				strongMagnitude: 0.5,
				weakMagnitude: 0,
			},
		});
		expect(rumbleEffect({ ...still, high: 0.2, right: 1 }, true)).toEqual({
			type: 'trigger-rumble',
			params: {
				duration: RUMBLE_MS,
				strongMagnitude: 0,
				weakMagnitude: 0.2,
				leftTrigger: 0,
				rightTrigger: 1,
			},
		});
		expect(rumbleEffect({ ...still, right: 1 }, false)).toBeNull();
	});
});

describe('handleHostMessage', () => {
	function stubPad(effects?: string[]) {
		const actuator = {
			effects,
			playEffect: vi.fn(() => Promise.resolve('complete')),
			reset: vi.fn(() => Promise.resolve('complete')),
		} satisfies ActuatorLike;
		const pads = [{ index: 0, vibrationActuator: actuator }];
		vi.stubGlobal('navigator', { getGamepads: () => pads });
		return actuator;
	}

	afterEach(() => {
		stopHostFeedback();
		vi.useRealTimers();
		vi.unstubAllGlobals();
	});

	it('plays rumble on the matching pad and stops it on zero', () => {
		const a = stubPad();
		handleHostMessage(
			feedback({ event: 'rumble', lowfreq: 65535, highfreq: 0 }),
		);
		expect(a.playEffect).toHaveBeenCalledWith('dual-rumble', {
			duration: RUMBLE_MS,
			strongMagnitude: 1,
			weakMagnitude: 0,
		});
		handleHostMessage(
			feedback({ event: 'rumble', lowfreq: 0, highfreq: 0 }),
		);
		expect(a.reset).toHaveBeenCalledOnce();
	});

	it('replays a held rumble before the browser lets it lapse', () => {
		vi.useFakeTimers();
		const a = stubPad();
		handleHostMessage(
			feedback({ event: 'rumble', lowfreq: 100, highfreq: 100 }),
		);
		vi.advanceTimersByTime(RUMBLE_MS * 2);
		expect(a.playEffect.mock.calls.length).toBeGreaterThanOrEqual(3);
		handleHostMessage(
			feedback({ event: 'rumble', lowfreq: 0, highfreq: 0 }),
		);
		const calls = a.playEffect.mock.calls.length;
		vi.advanceTimersByTime(RUMBLE_MS * 2);
		expect(a.playEffect.mock.calls.length).toBe(calls);
	});

	it('uses trigger-rumble only where the pad offers it', () => {
		const a = stubPad(['dual-rumble', 'trigger-rumble']);
		handleHostMessage(
			feedback({ event: 'rumble_triggers', left: 65535, right: 0 }),
		);
		expect(a.playEffect).toHaveBeenCalledWith(
			'trigger-rumble',
			expect.objectContaining({ leftTrigger: 1, rightTrigger: 0 }),
		);
		const b = stubPad(['dual-rumble']);
		handleHostMessage(
			feedback({ event: 'rumble_triggers', left: 65535, right: 0 }),
		);
		expect(b.playEffect).not.toHaveBeenCalled();
	});

	it('ignores motion requests, missing pads and pads without haptics', () => {
		const a = stubPad();
		handleHostMessage(
			feedback({
				event: 'motion_event_state',
				motionType: 2,
				reportRate: 100,
			}),
		);
		handleHostMessage(feedback({ id: 3, event: 'rumble', lowfreq: 65535 }));
		expect(a.playEffect).not.toHaveBeenCalled();
		vi.stubGlobal('navigator', { getGamepads: () => [{ index: 0 }] });
		expect(() =>
			handleHostMessage(feedback({ event: 'rumble', lowfreq: 65535 })),
		).not.toThrow();
		vi.stubGlobal('navigator', {});
		expect(() =>
			handleHostMessage(feedback({ event: 'rumble', lowfreq: 65535 })),
		).not.toThrow();
	});
});
