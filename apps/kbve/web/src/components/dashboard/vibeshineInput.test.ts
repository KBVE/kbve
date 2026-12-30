import { describe, expect, it } from 'vitest';
import {
	centroid,
	contentPoint,
	encodeMouseMove,
	keyboardLock,
	LONG_PRESS_MS,
	panWheel,
	sendsKeys,
	TOUCH_DRAG_PX,
	touchPhase,
} from './vibeshineInput';

describe('vibeshine input', () => {
	it('encodes a move as type, seq, x, y little-endian', () => {
		const v = new DataView(encodeMouseMove(0x1234, 1, 0.5));
		expect(v.byteLength).toBe(7);
		expect(v.getUint8(0)).toBe(1);
		expect(v.getUint16(1, true)).toBe(0x1234);
		expect(v.getUint16(3, true)).toBe(65535);
		expect(v.getUint16(5, true)).toBe(32768);
	});

	it('wraps the sequence and clamps the point', () => {
		const v = new DataView(encodeMouseMove(0x10001, -2, 3));
		expect(v.getUint16(1, true)).toBe(1);
		expect(v.getUint16(3, true)).toBe(0);
		expect(v.getUint16(5, true)).toBe(65535);
	});

	it('leaves out the letterbox bars', () => {
		const rect = { left: 0, top: 0, width: 1000, height: 1000 };
		expect(contentPoint(500, 218.75, rect, 1920, 1080)).toEqual({
			x: 0.5,
			y: 0,
		});
		expect(contentPoint(1000, 781.25, rect, 1920, 1080)).toEqual({
			x: 1,
			y: 1,
		});
		expect(contentPoint(250, 500, { ...rect, width: 500 }, 0, 0)).toEqual({
			x: 0.5,
			y: 0.5,
		});
	});

	it('sends keys while the stage holds focus or is fullscreen', () => {
		const child = {} as Element;
		const other = {} as Element;
		const stage = {
			contains: (n: Node | null) =>
				n === (child as unknown) || n === (stage as unknown),
		} as unknown as Element;
		expect(sendsKeys(stage, stage, null)).toBe(true);
		expect(sendsKeys(stage, child, null)).toBe(true);
		expect(sendsKeys(stage, other, null)).toBe(false);
		expect(sendsKeys(stage, null, null)).toBe(false);
		expect(sendsKeys(stage, other, stage)).toBe(true);
		expect(sendsKeys(stage, other, other)).toBe(false);
	});

	it('finds the keyboard lock only where both calls exist', () => {
		const kb = { lock: async () => {}, unlock: () => {} };
		expect(keyboardLock({ keyboard: kb })).toBe(kb);
		expect(keyboardLock({})).toBeNull();
		expect(keyboardLock({ keyboard: { lock: kb.lock } })).toBeNull();
	});

	it('keeps a short still touch pending, so lifting it taps', () => {
		const start = { x: 100, y: 100, t: 1000 };
		expect(touchPhase(start, { x: 103, y: 104, t: 1150 })).toBe('pending');
		expect(
			touchPhase(start, { x: 100, y: 100, t: 1000 + LONG_PRESS_MS - 1 }),
		).toBe('pending');
	});

	it('turns a touch moved past the threshold into a drag', () => {
		const start = { x: 100, y: 100, t: 1000 };
		expect(
			touchPhase(start, { x: 100 + TOUCH_DRAG_PX, y: 100, t: 1050 }),
		).toBe('drag');
		expect(touchPhase(start, { x: 92, y: 93, t: 1050 })).toBe('drag');
	});

	it('turns a held still touch into a long press', () => {
		const start = { x: 100, y: 100, t: 1000 };
		expect(
			touchPhase(start, { x: 102, y: 101, t: 1000 + LONG_PRESS_MS }),
		).toBe('long');
		expect(
			touchPhase(start, { x: 130, y: 100, t: 1000 + LONG_PRESS_MS }),
		).toBe('drag');
	});

	it('takes the mean of the touch points', () => {
		expect(
			centroid([
				{ x: 0, y: 10 },
				{ x: 20, y: 30 },
			]),
		).toEqual({ x: 10, y: 20 });
		expect(centroid([])).toBeNull();
	});

	it('scrolls against the fingers in wheel steps', () => {
		expect(panWheel(0, -120)).toEqual({ dx: 0, dy: 1 });
		expect(panWheel(60, 0)).toEqual({ dx: -0.5, dy: 0 });
		expect(Object.is(panWheel(0, 0).dx, 0)).toBe(true);
	});
});
