// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { attachInput, LONG_PRESS_MS } from './vibeshineInput';

if (typeof globalThis.PointerEvent === 'undefined') {
	class PointerEventPolyfill extends MouseEvent {
		pointerId: number;
		pointerType: string;
		constructor(type: string, init: PointerEventInit = {}) {
			super(type, init);
			this.pointerId = init.pointerId ?? 0;
			this.pointerType = init.pointerType ?? 'mouse';
		}
	}
	vi.stubGlobal('PointerEvent', PointerEventPolyfill);
}

type Sent = string | ArrayBuffer;
type Move = { type: number; seq: number; x: number; y: number };
type Json = Record<string, unknown>;

const NONE = { alt: false, ctrl: false, shift: false, meta: false };

function decode(data: Sent): Move | Json {
	if (typeof data === 'string') return JSON.parse(data) as Json;
	const v = new DataView(data);
	expect(v.byteLength).toBe(7);
	return {
		type: v.getUint8(0),
		seq: v.getUint16(1, true),
		x: v.getUint16(3, true),
		y: v.getUint16(5, true),
	};
}

const u16 = (f: number) => Math.round(f * 65535);
const move = (seq: number, x: number, y: number) => ({
	type: 1,
	seq,
	x: u16(x),
	y: u16(y),
});

let frames: Map<number, FrameRequestCallback>;
let nextFrame: number;
function runFrame() {
	const due = [...frames.values()];
	frames.clear();
	for (const cb of due) cb(0);
}

let stage: HTMLDivElement;
let video: HTMLVideoElement;
let outside: HTMLButtonElement;
let sent: Sent[];
let detach: (() => void) | null;
let fullscreen: Element | null;

function messages(): (Move | Json)[] {
	return sent.map(decode).map((m) => {
		if ('ts' in m) {
			expect(typeof m.ts).toBe('number');
			const { ts: _ts, ...rest } = m;
			return rest;
		}
		return m;
	});
}
function take() {
	const out = messages();
	sent.length = 0;
	return out;
}

function pointer(
	type: string,
	init: PointerEventInit & { pointerType?: string },
): PointerEvent {
	const e = new PointerEvent(type, {
		bubbles: true,
		cancelable: true,
		pointerId: 1,
		pointerType: 'mouse',
		...init,
	});
	stage.dispatchEvent(e);
	return e;
}
const touch = (type: string, id: number, clientX: number, clientY: number) =>
	pointer(type, { pointerType: 'touch', pointerId: id, clientX, clientY });

function key(type: 'keydown' | 'keyup', code: string, k: string, extra = {}) {
	const e = new KeyboardEvent(type, {
		bubbles: true,
		cancelable: true,
		code,
		key: k,
		...extra,
	});
	document.body.dispatchEvent(e);
	return e;
}

beforeEach(() => {
	frames = new Map();
	nextFrame = 1;
	vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
		const id = nextFrame++;
		frames.set(id, cb);
		return id;
	});
	vi.stubGlobal('cancelAnimationFrame', (id: number) => {
		frames.delete(id);
	});

	fullscreen = null;
	Object.defineProperty(document, 'fullscreenElement', {
		configurable: true,
		get: () => fullscreen,
	});

	stage = document.createElement('div');
	stage.tabIndex = 0;
	video = document.createElement('video');
	stage.appendChild(video);
	outside = document.createElement('button');
	document.body.append(stage, outside);

	// A 1600x900 video in a 1000x1000 box: letterboxed, picture 1000x562.5 from top 218.75.
	vi.spyOn(video, 'getBoundingClientRect').mockReturnValue({
		left: 0,
		top: 0,
		width: 1000,
		height: 1000,
		right: 1000,
		bottom: 1000,
		x: 0,
		y: 0,
		toJSON: () => ({}),
	} as DOMRect);
	Object.defineProperty(video, 'videoWidth', { value: 1600 });
	Object.defineProperty(video, 'videoHeight', { value: 900 });

	sent = [];
	detach = attachInput(stage, video, (d) => sent.push(d));
});

afterEach(() => {
	detach?.();
	detach = null;
	document.body.innerHTML = '';
	vi.useRealTimers();
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
	delete (document as { fullscreenElement?: unknown }).fullscreenElement;
});

const TOP = 218.75;
const PIC_H = 562.5;

describe('attachInput mouse', () => {
	it('coalesces moves to one per frame and counts seq up', () => {
		pointer('pointermove', { clientX: 100, clientY: TOP });
		pointer('pointermove', { clientX: 250, clientY: TOP + PIC_H / 2 });
		expect(sent).toHaveLength(0);
		expect(frames.size).toBe(1);
		runFrame();
		expect(take()).toEqual([move(0, 0.25, 0.5)]);

		pointer('pointermove', { clientX: 500, clientY: TOP + PIC_H });
		runFrame();
		pointer('pointermove', { clientX: 1000, clientY: 0 });
		runFrame();
		expect(take()).toEqual([move(1, 0.5, 1), move(2, 1, 0)]);
	});

	it('sends no move for a frame with nothing queued', () => {
		runFrame();
		expect(sent).toHaveLength(0);
	});

	it('sends down/up at the letterboxed point and flushes a pending move first', () => {
		pointer('pointermove', { clientX: 10, clientY: TOP });
		pointer('pointerdown', {
			clientX: 750,
			clientY: TOP + PIC_H / 4,
			button: 0,
			shiftKey: true,
		});
		expect(frames.size).toBe(0);
		expect(document.activeElement).toBe(stage);
		pointer('pointerup', {
			clientX: 750,
			clientY: TOP + PIC_H / 4,
			button: 2,
		});
		expect(take()).toEqual([
			move(0, 0.01, 0),
			{
				type: 'mouse_down',
				button: 0,
				x: 0.75,
				y: 0.25,
				modifiers: { ...NONE, shift: true },
			},
			{
				type: 'mouse_up',
				button: 2,
				x: 0.75,
				y: 0.25,
				modifiers: NONE,
			},
		]);
		runFrame();
		expect(sent).toHaveLength(0);
	});

	it('clamps a press on the letterbox bar to the picture edge', () => {
		pointer('pointerdown', { clientX: 500, clientY: 50 });
		expect(take()[0]).toMatchObject({ x: 0.5, y: 0 });
	});

	it('scales pixel wheel deltas to steps and passes line deltas through', () => {
		const px = new WheelEvent('wheel', {
			bubbles: true,
			cancelable: true,
			deltaX: 60,
			deltaY: -240,
			deltaMode: WheelEvent.DOM_DELTA_PIXEL,
			clientX: 500,
			clientY: TOP + PIC_H / 2,
			ctrlKey: true,
		});
		stage.dispatchEvent(px);
		expect(px.defaultPrevented).toBe(true);
		stage.dispatchEvent(
			new WheelEvent('wheel', {
				bubbles: true,
				cancelable: true,
				deltaY: 3,
				deltaMode: WheelEvent.DOM_DELTA_LINE,
				clientX: 0,
				clientY: TOP,
			}),
		);
		expect(take()).toEqual([
			{
				type: 'wheel',
				dx: 0.5,
				dy: -2,
				x: 0.5,
				y: 0.5,
				modifiers: { ...NONE, ctrl: true },
			},
			{ type: 'wheel', dx: 0, dy: 3, x: 0, y: 0, modifiers: NONE },
		]);
	});

	it('leaves a press on a button over the picture to the button', () => {
		const button = document.createElement('button');
		stage.appendChild(button);
		for (const type of ['pointermove', 'pointerdown', 'pointerup'])
			button.dispatchEvent(
				new PointerEvent(type, {
					bubbles: true,
					clientX: 500,
					clientY: 500,
				}),
			);
		runFrame();
		expect(sent).toHaveLength(0);
	});

	it('releases a press begun on the picture when it ends over a button', () => {
		const button = document.createElement('button');
		stage.appendChild(button);
		pointer('pointerdown', { clientX: 500, clientY: TOP + PIC_H / 2 });
		const at = { bubbles: true, clientX: 1000, clientY: TOP };
		button.dispatchEvent(new PointerEvent('pointermove', at));
		runFrame();
		button.dispatchEvent(new PointerEvent('pointerup', at));
		expect(take()).toEqual([
			{ type: 'mouse_down', button: 0, x: 0.5, y: 0.5, modifiers: NONE },
			move(0, 1, 0),
			{ type: 'mouse_up', button: 0, x: 1, y: 0, modifiers: NONE },
		]);
	});

	it('prevents the context menu', () => {
		const e = new MouseEvent('contextmenu', {
			bubbles: true,
			cancelable: true,
		});
		stage.dispatchEvent(e);
		expect(e.defaultPrevented).toBe(true);
		expect(sent).toHaveLength(0);
	});
});

describe('attachInput keyboard', () => {
	it('sends keys while the stage has focus', () => {
		stage.focus();
		const down = key('keydown', 'KeyW', 'w', {
			repeat: true,
			altKey: true,
		});
		const up = key('keyup', 'KeyW', 'w');
		expect(down.defaultPrevented).toBe(true);
		expect(up.defaultPrevented).toBe(true);
		expect(take()).toEqual([
			{
				type: 'key_down',
				key: 'w',
				code: 'KeyW',
				repeat: true,
				modifiers: { ...NONE, alt: true },
			},
			{
				type: 'key_up',
				key: 'w',
				code: 'KeyW',
				repeat: false,
				modifiers: NONE,
			},
		]);
	});

	it('sends keys while something inside the stage has focus', () => {
		const inner = document.createElement('button');
		stage.appendChild(inner);
		inner.focus();
		key('keydown', 'Space', ' ');
		expect(take()).toHaveLength(1);
	});

	it('leaves keys alone while focus is elsewhere', () => {
		outside.focus();
		const e = key('keydown', 'KeyA', 'a');
		key('keyup', 'KeyA', 'a');
		expect(e.defaultPrevented).toBe(false);
		expect(sent).toHaveLength(0);
	});

	it('sends keys while the stage is fullscreen, whatever has focus', () => {
		outside.focus();
		fullscreen = stage;
		key('keydown', 'KeyA', 'a');
		expect(take()).toMatchObject([{ type: 'key_down', code: 'KeyA' }]);
	});

	it('ignores fullscreen of another element', () => {
		outside.focus();
		fullscreen = outside;
		key('keydown', 'KeyA', 'a');
		expect(sent).toHaveLength(0);
	});

	it('releases held keys when the stage loses focus', () => {
		stage.focus();
		key('keydown', 'KeyW', 'w');
		key('keydown', 'ShiftLeft', 'Shift', { shiftKey: true });
		key('keydown', 'KeyD', 'd');
		key('keyup', 'KeyD', 'd');
		take();
		outside.focus();
		expect(take()).toEqual([
			{
				type: 'key_up',
				key: 'w',
				code: 'KeyW',
				repeat: false,
				modifiers: NONE,
			},
			{
				type: 'key_up',
				key: 'Shift',
				code: 'ShiftLeft',
				repeat: false,
				modifiers: NONE,
			},
		]);
		key('keyup', 'KeyW', 'w');
		expect(sent).toHaveLength(0);
	});

	it('keeps held keys when fullscreen keeps it live through a blur', () => {
		fullscreen = stage;
		stage.focus();
		key('keydown', 'KeyW', 'w');
		take();
		outside.focus();
		expect(sent).toHaveLength(0);
	});

	it('releases held keys when fullscreen ends with focus elsewhere', () => {
		outside.focus();
		fullscreen = stage;
		key('keydown', 'KeyW', 'w');
		take();
		fullscreen = null;
		document.dispatchEvent(new Event('fullscreenchange'));
		expect(take()).toMatchObject([{ type: 'key_up', code: 'KeyW' }]);
	});

	it('releases held keys on detach', () => {
		stage.focus();
		key('keydown', 'KeyQ', 'q');
		take();
		detach?.();
		detach = null;
		expect(take()).toMatchObject([
			{ type: 'key_up', code: 'KeyQ', key: 'q', modifiers: NONE },
		]);
	});

	// Bug: blur does not bubble, so focus leaving from a descendant of the stage never reaches
	// the stage's blur listener and held keys stay down on the host. focusout would.
	it('releases held keys when focus leaves from inside the stage', () => {
		const inner = document.createElement('button');
		stage.appendChild(inner);
		inner.focus();
		key('keydown', 'KeyW', 'w');
		take();
		outside.focus();
		expect(take()).toMatchObject([{ type: 'key_up', code: 'KeyW' }]);
	});
});

describe('attachInput touch', () => {
	it('turns a tap into a move and a left click at the lift point', () => {
		vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
		const down = touch('pointerdown', 7, 500, TOP + PIC_H / 2);
		expect(down.defaultPrevented).toBe(true);
		expect(document.activeElement).toBe(stage);
		touch('pointermove', 7, 503, TOP + PIC_H / 2);
		expect(sent).toHaveLength(0);
		touch('pointerup', 7, 505, TOP + PIC_H / 2);
		expect(take()).toEqual([
			move(0, 0.505, 0.5),
			{
				type: 'mouse_down',
				button: 0,
				x: 0.505,
				y: 0.5,
				modifiers: NONE,
			},
			{ type: 'mouse_up', button: 0, x: 0.505, y: 0.5, modifiers: NONE },
		]);
		vi.advanceTimersByTime(LONG_PRESS_MS * 2);
		expect(sent).toHaveLength(0);
	});

	it('turns a drag into press at the start, framed moves, release at the end', () => {
		touch('pointerdown', 3, 100, TOP);
		touch('pointermove', 3, 120, TOP);
		expect(take()).toEqual([
			move(0, 0.1, 0),
			{ type: 'mouse_down', button: 0, x: 0.1, y: 0, modifiers: NONE },
		]);
		expect(frames.size).toBe(1);
		touch('pointermove', 3, 200, TOP);
		runFrame();
		expect(take()).toEqual([move(1, 0.2, 0)]);
		touch('pointermove', 3, 300, TOP);
		touch('pointerup', 3, 400, TOP);
		expect(take()).toEqual([
			move(2, 0.4, 0),
			{ type: 'mouse_up', button: 0, x: 0.4, y: 0, modifiers: NONE },
		]);
		runFrame();
		expect(sent).toHaveLength(0);
	});

	it('turns a held touch into a right click and nothing on lift', () => {
		vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
		touch('pointerdown', 1, 250, TOP + PIC_H);
		vi.advanceTimersByTime(LONG_PRESS_MS - 1);
		expect(sent).toHaveLength(0);
		vi.advanceTimersByTime(1);
		expect(take()).toEqual([
			move(0, 0.25, 1),
			{ type: 'mouse_down', button: 2, x: 0.25, y: 1, modifiers: NONE },
			{ type: 'mouse_up', button: 2, x: 0.25, y: 1, modifiers: NONE },
		]);
		touch('pointermove', 1, 600, TOP);
		touch('pointerup', 1, 600, TOP);
		runFrame();
		expect(sent).toHaveLength(0);
	});

	it('turns two fingers into wheel steps against the pan, with no click', () => {
		vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
		touch('pointerdown', 1, 400, 500);
		touch('pointerdown', 2, 600, 500);
		touch('pointermove', 1, 400, 380);
		touch('pointermove', 2, 600, 380);
		expect(take()).toEqual([
			{
				type: 'wheel',
				dx: 0,
				dy: 0.5,
				x: 0.5,
				y: (440 - TOP) / PIC_H,
				modifiers: NONE,
			},
			{
				type: 'wheel',
				dx: 0,
				dy: 0.5,
				x: 0.5,
				y: (380 - TOP) / PIC_H,
				modifiers: NONE,
			},
		]);
		touch('pointerup', 1, 400, 380);
		touch('pointermove', 2, 600, 200);
		touch('pointerup', 2, 600, 200);
		vi.advanceTimersByTime(LONG_PRESS_MS * 2);
		runFrame();
		expect(sent).toHaveLength(0);
	});

	it('releases a drag when a second finger lands', () => {
		touch('pointerdown', 1, 100, TOP);
		touch('pointermove', 1, 200, TOP);
		take();
		touch('pointerdown', 2, 500, TOP);
		expect(take()).toEqual([
			move(1, 0.2, 0),
			{ type: 'mouse_up', button: 0, x: 0.2, y: 0, modifiers: NONE },
		]);
	});

	it('sends nothing for a cancelled tap', () => {
		vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
		touch('pointerdown', 5, 500, 500);
		touch('pointercancel', 5, 500, 500);
		vi.advanceTimersByTime(LONG_PRESS_MS * 2);
		expect(sent).toHaveLength(0);
	});

	it('releases a cancelled drag at the last move point', () => {
		touch('pointerdown', 5, 100, TOP);
		touch('pointermove', 5, 300, TOP);
		take();
		touch('pointercancel', 5, 900, TOP);
		expect(take()).toEqual([
			move(1, 0.3, 0),
			{ type: 'mouse_up', button: 0, x: 0.3, y: 0, modifiers: NONE },
		]);
	});

	it('ignores pointercancel from a mouse', () => {
		pointer('pointercancel', { clientX: 1, clientY: 1 });
		expect(sent).toHaveLength(0);
	});

	it('releases a drag in progress on detach', () => {
		touch('pointerdown', 1, 100, TOP);
		touch('pointermove', 1, 200, TOP);
		touch('pointermove', 1, 300, TOP);
		take();
		detach?.();
		detach = null;
		expect(take()).toEqual([
			move(1, 0.3, 0),
			{ type: 'mouse_up', button: 0, x: 0.3, y: 0, modifiers: NONE },
		]);
		expect(frames.size).toBe(0);
	});
});

describe('attachInput detach', () => {
	it('sends nothing after detach', () => {
		vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
		stage.focus();
		touch('pointerdown', 9, 500, 500);
		pointer('pointermove', { clientX: 5, clientY: 5 });
		detach?.();
		detach = null;
		expect(frames.size).toBe(0);
		expect(sent).toHaveLength(0);

		vi.advanceTimersByTime(LONG_PRESS_MS * 2);
		pointer('pointermove', { clientX: 5, clientY: 5 });
		pointer('pointerdown', { clientX: 5, clientY: 5 });
		pointer('pointerup', { clientX: 5, clientY: 5 });
		const wheel = new WheelEvent('wheel', { cancelable: true, deltaY: 1 });
		stage.dispatchEvent(wheel);
		const menu = new MouseEvent('contextmenu', { cancelable: true });
		stage.dispatchEvent(menu);
		key('keydown', 'KeyA', 'a');
		fullscreen = stage;
		key('keydown', 'KeyB', 'b');
		document.dispatchEvent(new Event('fullscreenchange'));
		outside.focus();
		runFrame();
		expect(sent).toHaveLength(0);
		expect(wheel.defaultPrevented).toBe(false);
		expect(menu.defaultPrevented).toBe(false);
	});
});
